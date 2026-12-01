#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod commands;
#[cfg(windows)]
mod early_picker;
mod media;
mod output;
mod pdf;
mod startup;
use commands::Desktop;
use std::path::{Path, PathBuf};
use tauri::{Emitter, Manager};

#[cfg(windows)]
use early_picker::EarlyPicker;
#[cfg(not(windows))]
type EarlyPicker = ();

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let launch = pdf::arguments(std::env::args_os().skip(1).collect())?;
    let auto_pdf = launch.output.is_some();
    let quick_pick = !auto_pdf && launch.input.is_none();
    if auto_pdf {
        pdf::start_timing();
    }
    let pdf_state = pdf::PdfState::new(launch.output, launch.original)?;
    #[cfg(windows)]
    if tauri::webview_version().is_err() {
        if !auto_pdf {
            show_startup_error(windows::core::w!(
                "Microsoft Edge WebView2 Runtime을 찾지 못했습니다.\r\n\r\n현재 Windows 계정에서 사용할 수 있도록 설치한 뒤 leafcanvas를 다시 실행해 주세요."
            ));
        }
        return Err("Microsoft Edge WebView2 Runtime을 찾지 못했습니다.".into());
    }
    let profile = std::env::var_os("WEBVIEW2_USER_DATA_FOLDER")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from);
    if profile.as_deref().is_some_and(invalid_profile_folder) {
        #[cfg(windows)]
        if !auto_pdf {
            show_startup_error(windows::core::w!(
                "WebView2 프로필 폴더를 열 수 없습니다.\r\n\r\n폴더 위치와 접근 권한을 확인한 뒤 leafcanvas를 다시 실행해 주세요."
            ));
        }
        return Err("WebView2 프로필 폴더를 열 수 없습니다.".into());
    }
    let service = lc_wasm::native::NativeService::start()?;
    let startup = startup::Startup::watch(auto_pdf);
    let state = Desktop::new(service, launch.input, startup.clone());
    let context = tauri::generate_context!();
    let (app, early_picker) = match build(state, pdf_state, context, auto_pdf, profile, quick_pick)
    {
        Ok(result) => result,
        Err(error) => {
            let show_failure = startup.report_failure();
            #[cfg(windows)]
            if !auto_pdf && show_failure {
                show_startup_error(windows::core::w!(
                    "leafcanvas 창을 열지 못했습니다.\r\n\r\n앱을 다시 실행해 주세요."
                ));
            }
            return Err(error);
        }
    };
    let code = app.run_return(move |_, _| {
        let _keep_picker_alive = &early_picker;
    });
    // Automatic PDF export succeeds only when the PDF was saved; every other
    // ending (open failure, print failure, watchdog) exits 1.
    if auto_pdf {
        std::process::exit(
            if pdf::AUTO_SUCCESS.load(std::sync::atomic::Ordering::Acquire) {
                0
            } else {
                pdf::failure_exit()
            },
        );
    }
    std::process::exit(code);
}

fn invalid_profile_folder(path: &Path) -> bool {
    match std::fs::metadata(path) {
        Ok(metadata) => !metadata.is_dir(),
        // WebView2 creates a profile directory when it is first used.
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    }
}

fn queue_open(
    manager: &impl Manager<tauri::Wry>,
    value: Result<PathBuf, String>,
    position: Option<tauri::PhysicalPosition<f64>>,
) {
    let state = manager.state::<Desktop>();
    if let Ok(mut pending) = state.pending.lock() {
        *pending = Some(value.map(|path| commands::PendingFile { path, position }));
        drop(pending);
        let _ = manager.app_handle().emit("lc-path-ready", ());
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn show_startup_error(message: windows::core::PCWSTR) {
    use windows::{
        Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
        core::w,
    };

    // Both strings are static UTF-16 and remain valid during the modal call.
    unsafe {
        MessageBoxW(
            None,
            message,
            w!("leafcanvas 시작 오류"),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn build(
    state: Desktop,
    pdf_state: pdf::PdfState,
    mut context: tauri::Context,
    auto_pdf: bool,
    profile: Option<PathBuf>,
    _quick_pick: bool,
) -> Result<(tauri::App, Option<EarlyPicker>), Box<dyn std::error::Error>> {
    let protocol = state.service.clone();
    let mut windows = Vec::new();
    for window in &mut context.config_mut().app.windows {
        if auto_pdf {
            window.visible = false;
            window.focus = false;
            window.skip_taskbar = true;
        }
        if window.create {
            windows.push(window.clone());
            window.create = false;
        }
    }
    let app = tauri::Builder::default()
        .manage(state)
        .manage(pdf_state)
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            if auto_pdf {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(120));
                    pdf::record_failure(48);
                    handle.exit(1);
                });
            }
            Ok(())
        })
        .register_asynchronous_uri_scheme_protocol(
            "lcmedia",
            move |_context, request, responder| {
                let service = protocol.clone();
                std::thread::spawn(move || {
                    media::with_slot(|| responder.respond(media::respond(&service, request)))
                });
            },
        )
        // The main webview fills its window. Wry reports its native drops as window events.
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop {
                paths, position, ..
            }) = event
                && let Some(path) = paths.first()
            {
                queue_open(window, Ok(path.clone()), Some(*position));
            }
        })
        .on_webview_event(|webview, event| {
            if let tauri::WebviewEvent::DragDrop(tauri::DragDropEvent::Drop {
                paths, position, ..
            }) = event
                && let Some(path) = paths.first()
            {
                queue_open(webview, Ok(path.clone()), Some(*position));
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::desktop_pick_file,
            commands::desktop_take_path,
            commands::desktop_take_image,
            commands::desktop_close_window,
            commands::desktop_open,
            commands::desktop_query,
            commands::desktop_media_range,
            commands::desktop_enable_keynote_move,
            commands::desktop_enable_keynote_resize,
            commands::desktop_enable_keynote_placement,
            commands::desktop_enable_layout_text,
            commands::desktop_layout_text,
            commands::desktop_replay,
            commands::desktop_save,
            commands::desktop_close,
            commands::desktop_open_link,
            pdf::desktop_pick_pdf,
            pdf::desktop_cancel_pdf,
            pdf::desktop_print_pdf,
            pdf::desktop_auto_pdf,
            pdf::desktop_finish_pdf
        ])
        .build(context)?;
    // Create through the owned runtime before its event loop starts. Wry can
    // then return startup errors instead of leaving a dispatched window blank.
    #[allow(unused_mut)]
    let mut early_picker = None;
    for config in windows {
        #[cfg(windows)]
        if _quick_pick && config.label == "main" {
            early_picker = build_early_window(&app, &config, profile.clone())?;
            continue;
        }
        let builder = tauri::WebviewWindowBuilder::from_config(&app, &config)?;
        let builder = match &profile {
            Some(path) => builder.data_directory(path.clone()),
            None => builder,
        };
        builder.build()?;
    }
    Ok((app, early_picker))
}

#[cfg(windows)]
fn restore_startup_focus(handle: &tauri::AppHandle, label: &str) {
    if !early_picker::owns_foreground() {
        return;
    }
    if let Some(window) = handle.get_window(label)
        && let Ok(parent) = window.hwnd()
        && let Some(button) = EarlyPicker::visible_button(parent)
    {
        EarlyPicker::focus(button);
        return;
    }
    if let Some(window) = handle.get_webview_window(label)
        && let Some(view) = handle.get_webview(label)
    {
        let _ = window.set_focus();
        let _ = view.set_focus();
    }
}

#[cfg(windows)]
fn handoff_early_window(view: tauri::Webview) {
    use std::sync::atomic::Ordering;
    use tauri::{PhysicalPosition, Rect};

    let window = view.window();
    let Ok(parent) = window.hwnd() else { return };
    let Some(button) = EarlyPicker::visible_button(parent) else {
        return;
    };
    let Ok(size) = window.inner_size() else {
        return;
    };
    let origin = PhysicalPosition::new(0, 0);
    if view
        .set_bounds(Rect {
            position: origin.into(),
            size: size.into(),
        })
        .is_ok()
        && view
            .bounds()
            .is_ok_and(|bounds| bounds.position == origin.into() && bounds.size == size.into())
        && view.set_auto_resize(true).is_ok()
    {
        EarlyPicker::retire(button);
        if !view.state::<Desktop>().picking.load(Ordering::Acquire) {
            restore_startup_focus(view.app_handle(), view.label());
        }
    }
}

#[cfg(windows)]
fn build_early_window(
    app: &tauri::App,
    config: &tauri::utils::config::WindowConfig,
    profile: Option<PathBuf>,
) -> Result<Option<EarlyPicker>, Box<dyn std::error::Error>> {
    use std::sync::Arc;
    use tauri::{PhysicalPosition, PhysicalSize, webview::WebviewBuilder, window::WindowBuilder};

    // Create the window hidden and show it while Wry waits for the WebView2
    // controller, so the browser process is requested sooner.
    let deferred = config.visible;
    let window = WindowBuilder::from_config(app, config)?;
    let window = if deferred {
        window.visible(false)
    } else {
        window
    }
    .build()?;
    let handle = app.handle().clone();
    let label = config.label.clone();
    let picking = app.state::<Desktop>().picking.clone();
    let finish = Arc::new(move |result: Result<Option<PathBuf>, String>| {
        match result {
            Ok(Some(path)) => queue_open(&handle, Ok(path), None),
            Err(error) => queue_open(&handle, Err(error), None),
            Ok(None) => {}
        }
        let ready = handle.clone();
        let label = label.clone();
        let _ = handle.run_on_main_thread(move || restore_startup_focus(&ready, &label));
    });
    let picker = EarlyPicker::attach(window.hwnd()?, picking, finish).ok();
    let strip = if picker.is_some() {
        (44.0 * window.scale_factor()?).round() as u32
    } else {
        0
    };
    let size = window.inner_size()?;
    let builder = WebviewBuilder::from_config(config);
    let builder = if picker.is_some() {
        // Preserve the native strip's height during startup. The webview fills
        // the current client area and starts autoresizing at handoff.
        builder.focused(false)
    } else {
        builder.auto_resize()
    };
    let builder = match profile {
        Some(path) => builder.data_directory(path),
        None => builder,
    };
    if deferred {
        early_picker::show_soon(window.hwnd()?);
    }
    let created = window.add_child(
        builder,
        PhysicalPosition::new(0, strip as i32),
        PhysicalSize::new(size.width, size.height.saturating_sub(strip)),
    );
    if deferred {
        // Record the visible state in the windowing layer. This also shows the
        // window when the queued request was not handled, including on failure.
        window.show()?;
    }
    let view = created?;
    // Child creation is dispatched by Wry. Confirm it registered a controller
    // before returning. The web UI's path request hands off the native controls.
    view.bounds()?;
    Ok(picker)
}
fn main() {
    if run().is_err() {
        eprintln!("leafcanvas를 시작하지 못했습니다.");
        pdf::record_failure(49);
        std::process::exit(pdf::failure_exit());
    }
}
