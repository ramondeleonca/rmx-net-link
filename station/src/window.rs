//! The Station's own window. It shows the same Panel as a phone.

use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

/// Runs until the DJ quits. Closing the window only hides it, so that a wrong click during a set
/// does not end the sound.
pub fn run(port: u16) {
    stay_awake();
    let app = tauri::Builder::default()
        .setup(move |app| {
            let page = format!("http://127.0.0.1:{port}").parse()?;
            WebviewWindowBuilder::new(app, "panel", WebviewUrl::External(page))
                .title("rmx-net-link")
                .inner_size(1200.0, 580.0)
                .min_inner_size(640.0, 320.0)
                .background_color(tauri::window::Color(14, 15, 17, 255))
                // The Panel stays the only page in here.
                .on_navigation(move |url| url.host_str() == Some("127.0.0.1") && url.port_or_known_default() == Some(port))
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
