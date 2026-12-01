use std::{
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
        mpsc::{self, RecvTimeoutError, SyncSender},
    },
    time::Duration,
};

const WAITING: u8 = 0;
const READY: u8 = 1;
const STOPPING: u8 = 2;
const PROMPTING: u8 = 3;

#[derive(Clone)]
pub(crate) struct Startup {
    state: Arc<AtomicU8>,
    signal: SyncSender<()>,
}

impl Startup {
    pub(crate) fn watch(auto_pdf: bool) -> Self {
        let state = Arc::new(AtomicU8::new(WAITING));
        let (signal, wait) = mpsc::sync_channel(1);
        let watched = state.clone();
        let _ = std::thread::Builder::new()
            .name("lc-startup".into())
            .spawn(move || {
                if auto_pdf {
                    if wait.recv_timeout(Duration::from_secs(120)) == Err(RecvTimeoutError::Timeout)
                        && stop_if(&watched, WAITING)
                    {
                        crate::pdf::record_failure(48);
                        std::process::exit(crate::pdf::failure_exit());
                    }
                    return;
                }
                #[cfg(windows)]
                if watch_interactive(&watched, &wait, Duration::from_secs(30), ask_to_close) {
                    std::process::exit(1);
                }
            });
        Self { state, signal }
    }

    pub(crate) fn ready(&self) -> bool {
        self.settle() != STOPPING
    }

    pub(crate) fn report_failure(&self) -> bool {
        !matches!(self.settle(), PROMPTING | STOPPING)
    }

    fn settle(&self) -> u8 {
        match self
            .state
            .try_update(Ordering::AcqRel, Ordering::Acquire, |state| {
                matches!(state, WAITING | PROMPTING).then_some(READY)
            }) {
            Ok(state) => {
                let _ = self.signal.try_send(());
                state
            }
            Err(state) => state,
        }
    }
}

fn stop_if(state: &AtomicU8, expected: u8) -> bool {
    state
        .compare_exchange(expected, STOPPING, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}

#[cfg(windows)]
fn watch_interactive(
    state: &AtomicU8,
    wait: &mpsc::Receiver<()>,
    delay: Duration,
    mut ask_to_close: impl FnMut(&AtomicU8) -> bool,
) -> bool {
    while wait.recv_timeout(delay) == Err(RecvTimeoutError::Timeout) {
        if state
            .compare_exchange(WAITING, PROMPTING, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            break;
        }
        if ask_to_close(state) {
            return stop_if(state, PROMPTING);
        }
        if state
            .compare_exchange(PROMPTING, WAITING, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            break;
        }
    }
    false
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn ask_to_close(state: &AtomicU8) -> bool {
    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM, S_OK, WPARAM},
            UI::{
                Controls::{
                    TASKDIALOG_NOTIFICATIONS, TASKDIALOGCONFIG, TASKDIALOGCONFIG_0,
                    TD_WARNING_ICON, TDCBF_NO_BUTTON, TDCBF_YES_BUTTON, TDF_CALLBACK_TIMER,
                    TDM_CLICK_BUTTON, TDN_CREATED, TDN_TIMER, TaskDialogIndirect,
                },
                WindowsAndMessaging::{IDNO, IDYES, PostMessageW, SetForegroundWindow},
            },
        },
        core::{HRESULT, w},
    };

    unsafe extern "system" fn update(
        window: HWND,
        event: TASKDIALOG_NOTIFICATIONS,
        _: WPARAM,
        _: LPARAM,
        data: isize,
    ) -> HRESULT {
        if matches!(event, TDN_CREATED | TDN_TIMER) {
            // The caller's state outlives the synchronous dialog and its callbacks.
            let state = unsafe { &*(data as *const AtomicU8) };
            if state.load(Ordering::Acquire) != PROMPTING {
                // This handle belongs to the current task dialog callback.
                let _ = unsafe {
                    PostMessageW(
                        Some(window),
                        TDM_CLICK_BUTTON.0 as u32,
                        WPARAM(IDNO.0 as usize),
                        LPARAM(0),
                    )
                };
            } else if event == TDN_CREATED {
                let _ = unsafe { SetForegroundWindow(window) };
            }
        }
        S_OK
    }

    if state.load(Ordering::Acquire) != PROMPTING {
        return false;
    }
    let config = TASKDIALOGCONFIG {
        cbSize: std::mem::size_of::<TASKDIALOGCONFIG>() as u32,
        dwFlags: TDF_CALLBACK_TIMER,
        dwCommonButtons: TDCBF_YES_BUTTON | TDCBF_NO_BUTTON,
        pszWindowTitle: w!("leafcanvas 시작 지연"),
        Anonymous1: TASKDIALOGCONFIG_0 {
            pszMainIcon: TD_WARNING_ICON,
        },
        pszContent: w!(
            "파일 선택 화면이 아직 준비되지 않았습니다.\r\n\r\nleafcanvas를 종료할까요? ‘아니요’를 선택하면 계속 기다립니다. 30초 뒤에도 화면을 열지 못하면 이 안내가 다시 표시됩니다."
        ),
        nDefaultButton: IDNO.0,
        pfCallback: Some(update),
        lpCallbackData: std::ptr::from_ref(state) as isize,
        ..Default::default()
    };
    let mut answer = 0;
    // The configuration, state, and answer remain valid through the modal call.
    unsafe { TaskDialogIndirect(&config, Some(&mut answer), None, None) }.is_ok()
        && answer == IDYES.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_close_confirmation_does_not_stop_a_ready_app() {
        let startup = Startup::watch(false);
        startup.state.store(PROMPTING, Ordering::Release);
        assert!(startup.ready());
        assert!(!stop_if(&startup.state, PROMPTING));
        assert!(startup.ready());
    }

    #[test]
    fn opening_is_refused_once_startup_stop_wins() {
        let startup = Startup::watch(false);
        assert!(stop_if(&startup.state, WAITING));
        assert!(!startup.ready());
    }

    #[test]
    fn an_open_delay_prompt_supersedes_the_failure_dialog() {
        let startup = Startup::watch(false);
        startup.state.store(PROMPTING, Ordering::Release);
        assert!(!startup.report_failure());
        assert!(!stop_if(&startup.state, PROMPTING));
    }

    #[cfg(windows)]
    #[test]
    fn offers_exit_again_after_the_user_keeps_waiting() {
        let state = AtomicU8::new(WAITING);
        let (_signal, wait) = mpsc::sync_channel(1);
        let mut prompts = 0;
        assert!(watch_interactive(&state, &wait, Duration::ZERO, |_| {
            prompts += 1;
            prompts >= 2
        }));
        assert_eq!(prompts, 2);
        assert_eq!(state.load(Ordering::Acquire), STOPPING);
    }

    #[cfg(windows)]
    #[test]
    fn recovery_while_waiting_prevents_another_prompt() {
        let (signal, wait) = mpsc::sync_channel(1);
        let startup = Startup {
            state: Arc::new(AtomicU8::new(WAITING)),
            signal,
        };
        let mut prompts = 0;
        assert!(!watch_interactive(
            &startup.state,
            &wait,
            Duration::ZERO,
            |_| {
                prompts += 1;
                assert!(startup.ready());
                false
            }
        ));
        assert_eq!(prompts, 1);
        assert!(startup.ready());
    }
}
