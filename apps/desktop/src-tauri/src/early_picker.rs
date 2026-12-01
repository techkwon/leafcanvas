#![allow(unsafe_code)]

use std::{
    cell::Cell,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, ERROR_CANCELLED, HWND, LPARAM, LRESULT, WPARAM},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled, SetActiveWindow, SetFocus},
            Shell::{
                Common::COMDLG_FILTERSPEC, DefSubclassProc, FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST,
                FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FileOpenDialog, IFileOpenDialog,
                RemoveWindowSubclass, SIGDN_FILESYSPATH, SetWindowSubclass,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, GetDlgItem, GetForegroundWindow,
                GetWindowThreadProcessId, HMENU, IsWindowVisible, PostMessageW, SW_HIDE, SW_SHOW,
                SetWindowTextW, ShowWindow, ShowWindowAsync, WINDOW_EX_STYLE, WM_APP, WM_CLOSE,
                WM_COMMAND, WM_NCDESTROY, WM_SETFOCUS, WS_CHILD, WS_EX_TOOLWINDOW, WS_POPUP,
                WS_TABSTOP, WS_VISIBLE,
            },
        },
    },
    core::{Error, HRESULT, Result, w},
};

const BUTTON_ID: usize = 1001;
const SUBCLASS_ID: usize = 1;
const RESTORE_NATIVE_FOCUS: u32 = WM_APP + 0x41;

pub(crate) fn owns_foreground() -> bool {
    let mut owner = 0;
    // A null or stale foreground handle leaves the owner unset.
    unsafe {
        let _ = GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut owner));
    }
    owner == std::process::id()
}

/// Delay before a window created hidden is shown. WebView2 needs about 20 ms to
/// create its environment; the controller request that follows starts the
/// browser process, and the UI thread then only pumps messages for it.
const SHOW_DELAY: std::time::Duration = std::time::Duration::from_millis(40);

/// Shows a top-level window that was created hidden, shortly after this call.
///
/// Showing a window costs its UI thread tens of milliseconds. The request is
/// queued from a helper thread so the owner thread handles it while it waits for
/// WebView2 instead of before asking for it. A slower environment only moves
/// that work back in front of the request, which is the previous order.
pub(crate) fn show_soon(window: HWND) {
    fn request(raw: isize) {
        // Queues the request to the owner thread. A destroyed handle is ignored.
        unsafe {
            let _ = ShowWindowAsync(HWND(raw as *mut _), SW_SHOW);
        }
    }
    let raw = window.0 as isize;
    if std::thread::Builder::new()
        .name("lc-early-show".into())
        .spawn(move || {
            std::thread::sleep(SHOW_DELAY);
            request(raw);
        })
        .is_err()
    {
        request(raw);
    }
}

type Selection = std::result::Result<Option<PathBuf>, String>;

/// The hidden owner has no parent, so opening its dialog leaves the WebView host enabled.
/// Its last lease requests destruction on the thread that created the window.
struct DialogOwner(isize);

impl DialogOwner {
    fn create() -> Result<Self> {
        // This top-level tool window is created and dispatched by the UI thread.
        let handle = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("leafcanvas 파일 선택"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )?
        };
        Ok(Self(handle.0 as isize))
    }

    fn hwnd(&self) -> HWND {
        HWND(self.0 as *mut _)
    }
}

impl Drop for DialogOwner {
    fn drop(&mut self) {
        // The worker may release the last lease. WM_CLOSE runs on the owner thread.
        unsafe {
            let _ = PostMessageW(Some(self.hwnd()), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

struct DialogState {
    parent: isize,
    owner: DialogOwner,
    picking: Arc<AtomicBool>,
    picking_early: AtomicBool,
    closed: AtomicBool,
    finish: Arc<dyn Fn(Selection) + Send + Sync + 'static>,
}

impl DialogState {
    fn complete(&self, selection: Selection) {
        if !self.closed.load(Ordering::Acquire) {
            (self.finish)(selection);
        }
        self.picking_early.store(false, Ordering::Release);
        self.picking.store(false, Ordering::Release);
        if !self.closed.load(Ordering::Acquire) {
            // The WebView startup pump dispatches window messages before Tauri runs its event loop.
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.parent as *mut _)),
                    RESTORE_NATIVE_FOCUS,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

struct ButtonState {
    parent: HWND,
    button: HWND,
    attached: Cell<bool>,
    parent_destroyed: Cell<bool>,
    dialog: Arc<DialogState>,
}

pub(crate) struct EarlyPicker(Box<ButtonState>);

impl EarlyPicker {
    pub(crate) fn attach(
        parent: HWND,
        picking: Arc<AtomicBool>,
        finish: Arc<dyn Fn(Selection) + Send + Sync + 'static>,
    ) -> Result<Self> {
        let owner = DialogOwner::create()?;
        // The parent belongs to this UI thread and survives button creation.
        let dpi = unsafe { GetDpiForWindow(parent) };
        let dpi = if dpi == 0 { 96 } else { dpi };
        let px = |dip| (f64::from(dip) * f64::from(dpi) / 96.0).round() as i32;
        let button = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("BUTTON"),
                w!("파일 고르기"),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                px(12),
                px(5),
                px(136),
                px(34),
                Some(parent),
                Some(HMENU(BUTTON_ID as *mut _)),
                None,
                None,
            )?
        };
        let picker = Self(Box::new(ButtonState {
            parent,
            button,
            attached: Cell::new(false),
            parent_destroyed: Cell::new(false),
            dialog: Arc::new(DialogState {
                parent: parent.0 as isize,
                owner,
                picking,
                picking_early: AtomicBool::new(false),
                closed: AtomicBool::new(false),
                finish,
            }),
        }));
        // The Box stays at this address until the owner thread removes its subclass.
        if !unsafe {
            SetWindowSubclass(
                parent,
                Some(Self::window_proc),
                SUBCLASS_ID,
                std::ptr::from_ref(&*picker.0) as usize,
            )
        }
        .as_bool()
        {
            return Err(Error::from_hresult(E_FAIL));
        }
        picker.0.attached.set(true);
        // Give keyboard access to the button when leafcanvas already owns foreground focus.
        unsafe {
            if GetForegroundWindow() == parent {
                let _ = SetFocus(Some(button));
            }
        }
        Ok(picker)
    }

    pub(crate) fn visible_button(parent: HWND) -> Option<HWND> {
        // The startup button is a direct child with an identifier assigned in attach().
        let button = unsafe { GetDlgItem(Some(parent), BUTTON_ID as i32) }.ok()?;
        unsafe { IsWindowVisible(button) }
            .as_bool()
            .then_some(button)
    }

    pub(crate) fn retire(button: HWND) {
        // Hide the control on its owner thread while an open dialog can still complete.
        unsafe {
            let _ = ShowWindow(button, SW_HIDE);
        }
    }

    pub(crate) fn focus(button: HWND) {
        // The caller is on the button's owner thread and owns the foreground.
        unsafe {
            if IsWindowEnabled(button).as_bool() {
                let _ = SetFocus(Some(button));
            }
        }
    }

    fn set_opening(button: HWND, opening: bool) {
        let label = if opening {
            w!("파일 선택 준비 중…")
        } else {
            w!("파일 고르기")
        };
        // Only the owner thread changes the native button, including after a worker returns.
        unsafe {
            let _ = SetWindowTextW(button, label);
            let _ = EnableWindow(button, !opening);
        }
    }

    unsafe extern "system" fn window_proc(
        parent: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        context: usize,
    ) -> LRESULT {
        // SetWindowSubclass supplies the Box owned by EarlyPicker on this UI thread.
        let state = unsafe { &*(context as *const ButtonState) };
        if message == WM_NCDESTROY {
            state.parent_destroyed.set(true);
            state.attached.set(false);
            state.dialog.closed.store(true, Ordering::Release);
            unsafe {
                let _ = RemoveWindowSubclass(parent, Some(Self::window_proc), SUBCLASS_ID);
            }
        } else if message == RESTORE_NATIVE_FOCUS {
            let button = state.button;
            if !state.dialog.picking.load(Ordering::Acquire)
                && unsafe { IsWindowVisible(button) }.as_bool()
            {
                Self::set_opening(button, false);
                // The modal dialog may leave its hidden owner in the foreground.
                // Both windows belong to this thread, and another app keeps its focus.
                unsafe {
                    if GetForegroundWindow() == state.dialog.owner.hwnd() {
                        let _ = SetActiveWindow(parent);
                    }
                    if GetForegroundWindow() == parent && IsWindowVisible(button).as_bool() {
                        Self::focus(button);
                    }
                }
            }
            return LRESULT(0);
        } else if message == WM_SETFOCUS
            && owns_foreground()
            && unsafe { IsWindowVisible(state.button) }.as_bool()
        {
            let button = state.button;
            let result = unsafe { DefSubclassProc(parent, message, wparam, lparam) };
            Self::focus(button);
            return result;
        } else if message == WM_CLOSE && state.dialog.picking_early.load(Ordering::Acquire) {
            return LRESULT(0);
        } else if message == WM_COMMAND
            && wparam.0 == BUTTON_ID
            && lparam.0 == state.button.0 as isize
            && unsafe { IsWindowVisible(state.button) }.as_bool()
        {
            if state
                .dialog
                .picking
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                state.dialog.picking_early.store(true, Ordering::Release);
                Self::set_opening(state.button, true);
                let dialog = state.dialog.clone();
                if std::thread::Builder::new()
                    .name("lc-early-picker".into())
                    .spawn(move || {
                        let selected = pick_file(dialog.owner.hwnd())
                            .map_err(|_| "파일 선택 창을 열지 못했습니다.".to_owned());
                        dialog.complete(selected);
                    })
                    .is_err()
                {
                    state
                        .dialog
                        .complete(Err("파일 선택 창을 열지 못했습니다.".to_owned()));
                }
            }
            return LRESULT(0);
        }
        // Forward all unrelated messages through the registered subclass chain.
        unsafe { DefSubclassProc(parent, message, wparam, lparam) }
    }
}

impl Drop for EarlyPicker {
    fn drop(&mut self) {
        self.0.dialog.closed.store(true, Ordering::Release);
        // Detach while the callback's Box is still alive, on the original UI thread.
        unsafe {
            if self.0.attached.replace(false) {
                let _ = RemoveWindowSubclass(self.0.parent, Some(Self::window_proc), SUBCLASS_ID);
            }
            if !self.0.parent_destroyed.get() {
                let _ = DestroyWindow(self.0.button);
            }
        }
    }
}

fn pick_file(owner: HWND) -> Result<Option<PathBuf>> {
    struct Apartment;

    impl Drop for Apartment {
        fn drop(&mut self) {
            // COM interfaces declared after this guard have been released on the STA worker.
            unsafe { CoUninitialize() }
        }
    }

    // The worker owns the COM apartment and holds a live lease on the modal owner window.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apartment = Apartment;
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetTitle(w!("학습지 열기"))?;
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
            pszName: w!("호환 문서"),
            pszSpec: w!("*.numbers;*.pages;*.key;*.zip"),
        }])?;
        dialog.SetOptions(
            dialog.GetOptions()?
                | FOS_FILEMUSTEXIST
                | FOS_NOCHANGEDIR
                | FOS_FORCEFILESYSTEM
                | FOS_DONTADDTORECENT,
        )?;
        match dialog.Show(Some(owner)) {
            Err(error) if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => Ok(None),
            Err(error) => Err(error),
            Ok(()) => {
                let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
                if name.is_null() {
                    return Err(Error::from_hresult(E_FAIL));
                }
                let path = PathBuf::from(OsString::from_wide(name.as_wide()));
                CoTaskMemFree(Some(name.0.cast()));
                Ok(Some(path))
            }
        }
    }
}
