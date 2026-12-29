//! The Station's own window. It shows the same Panel as a phone.

use tauri::{AppHandle, Manager, RunEvent, webview::PageLoadEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Runs until the DJ quits. Closing the window only hides it, so that a wrong click during a set
/// does not end the sound.
pub fn run(port: u16) {
    stay_awake();
    let app = tauri::Builder::default()
        .setup(move |app| {
            let handle = app.handle().clone();
            let page = format!("http://127.0.0.1:{port}").parse()?;
            WebviewWindowBuilder::new(app, "panel", WebviewUrl::External(page))
                .title("rmx-net-link")
                .inner_size(1200.0, 580.0)
                .min_inner_size(640.0, 320.0)
                .background_color(tauri::window::Color(14, 15, 17, 255))
                // A page that reloads starts with its settings bar closed.
                .on_page_load(|window, page| if page.event() == PageLoadEvent::Finished { grow(window.app_handle(), 0) })
                .initialization_script("window.inStation = true")
                .on_navigation(move |url| {
                    // Not a page: the Panel asks for room for its settings bar.
                    if url.scheme() == "rmx-net-link" {
                        if let Some(by) = url.path().strip_prefix("grow/").and_then(|by| by.parse().ok()) { grow(&handle, by) }
                        return false;
                    }
                    // The Panel stays the only page in here.
                    url.host_str() == Some("127.0.0.1") && url.port_or_known_default() == Some(port)
                })
                .build()?;
            Ok(())
        })
        .on_window_event(|window, event| {
            #[cfg(target_os = "macos")]
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (window, event);
        })
        .build(tauri::generate_context!())
        .expect("the window needs the system's web view");
    app.run(|app, event| {
        // A click on the Dock icon.
        #[cfg(target_os = "macos")]
        if let RunEvent::Reopen { .. } = event
            && let Some(window) = app.get_webview_window("panel")
        {
            let _ = window.show();
            let _ = window.set_focus();
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (app, event);
    });
}

/// Makes the window this much taller than it is without the settings bar. Its top stays in place.
fn grow(app: &AppHandle, by: u32) {
    static GROWN: AtomicU32 = AtomicU32::new(0);
    // No window needs more, and the number comes from the page.
    let by = by.min(400);
    let more = f64::from(by) - f64::from(GROWN.swap(by, Relaxed));
    let Some(window) = app.get_webview_window("panel") else { return };
    if more == 0.0 || window.is_fullscreen().unwrap_or(false) { return }
    // Later, because the page waits for the answer to its request.
    let app = app.clone();
    std::thread::spawn(move || app.run_on_main_thread(move || resize(&window, more)));
}

#[cfg(target_os = "macos")]
fn resize(window: &WebviewWindow, more: f64) {
    use objc2::{msg_send, runtime::AnyObject};
    use objc2_foundation::NSRect;
    let Ok(window) = window.ns_window() else { return };
    let window = window.cast::<AnyObject>();
    // Tauri hands out its own NSWindow, and this runs on the main thread, as AppKit demands.
    unsafe {
        let mut frame: NSRect = msg_send![window, frame];
        frame.size.height += more;
        // macOS counts upwards, from the lower edge.
        frame.origin.y -= more;
        let screen: *mut AnyObject = msg_send![window, screen];
        if more > 0.0 && !screen.is_null() {
            let free: NSRect = msg_send![screen, visibleFrame];
            frame.origin.y = frame.origin.y.max(free.origin.y);
        }
        let _: () = msg_send![window, setFrame: frame, display: true, animate: true];
    }
}

#[cfg(not(target_os = "macos"))]
fn resize(window: &WebviewWindow, more: f64) {
    if let (Ok(size), Ok(scale)) = (window.inner_size(), window.scale_factor()) {
        let _ = window.set_size(tauri::PhysicalSize::new(size.width, (f64::from(size.height) + more * scale) as u32));
    }
}

/// Keeps macOS from slowing the Station down while its window is hidden, or sleeping during a set.
#[cfg(target_os = "macos")]
fn stay_awake() {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, ns_string};
    let options = NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical;
    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(options, ns_string!("Passing the DJ's sound through"));
    // It lasts until the Station quits.
    std::mem::forget(activity);
}

#[cfg(not(target_os = "macos"))]
fn stay_awake() {}

/// Shows why the Station could not start.
pub fn complain(problem: &str) {
    eprintln!("{problem}");
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("osascript")
        .args(["-e", "on run argv", "-e", "display alert \"rmx-net-link could not start\" message (item 1 of argv)", "-e", "end run", problem])
        .status();
}
