//! Files dragged from Explorer onto the Edit window.
//!
//! The page takes the drop itself (it has to: clips come in the same way from the
//! library, and Tauri's own handler would swallow those), but a page never learns
//! where a dropped file is. WebView2 tells the program instead: the page hands the
//! dropped files over with `postMessageWithAdditionalObjects("foxcull-drop n")`,
//! and their paths come back as the event `explorer-drop`, with the same `n`.
//!
//! The message has to be plain text. Tauri listens for messages first and fails on
//! anything else, and WebView2 then doesn't call the next listener, which is this
//! one. (Tauri also looks for a command in the text, finds none, and says "JSON
//! error" in the page's console. That does no harm.)

/// Told to the window that got the drop.
#[cfg(windows)]
#[derive(serde::Serialize, Clone)]
struct Dropped {
    /// The number the page gave this drop.
    n: u64,
    files: Vec<crate::clipboard::Copied>,
}

#[cfg(not(windows))]
pub fn listen(_win: &tauri::WebviewWindow) {}

#[cfg(windows)]
pub fn listen(win: &tauri::WebviewWindow) {
    use tauri::{Emitter, Manager};
    use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2File, ICoreWebView2WebMessageReceivedEventArgs2};
    use webview2_com::{take_pwstr, WebMessageReceivedEventHandler};
    use windows_core::{Interface, PWSTR};

    let app = win.app_handle().clone();
    let label = win.label().to_string();
    let went = win.with_webview(move |w| unsafe {
        let Ok(core) = w.controller().CoreWebView2() else { return };
        let heard = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
            // Everything the page says comes past here; only drops carry files.
            let Some(args) = args.and_then(|a| a.cast::<ICoreWebView2WebMessageReceivedEventArgs2>().ok()) else { return Ok(()) };
            let Ok(list) = args.AdditionalObjects() else { return Ok(()) };
            let mut count = 0u32;
            list.Count(&mut count)?;
            if count == 0 {
                return Ok(());
            }
            let mut said = PWSTR::null();
            args.TryGetWebMessageAsString(&mut said)?;
            let Some(n) = take_pwstr(said).strip_prefix("foxcull-drop ").and_then(|n| n.parse().ok()) else { return Ok(()) };
            let mut paths = Vec::new();
            for i in 0..count.min(2000) {
                let Ok(f) = list.GetValueAtIndex(i).and_then(|o| o.cast::<ICoreWebView2File>()) else { continue };
                let mut p = PWSTR::null();
                f.Path(&mut p)?;
                paths.push(std::path::PathBuf::from(take_pwstr(p)));
            }
            // Looking at the files can take a moment on a slow drive.
            let (app, label) = (app.clone(), label.clone());
            std::thread::spawn(move || {
                let files = crate::clipboard::described(&app, &paths);
                let _ = app.emit_to(label.as_str(), "explorer-drop", Dropped { n, files });
            });
            Ok(())
        }));
        let mut token = 0i64;
        if let Err(e) = core.add_WebMessageReceived(&heard, &mut token) {
            crate::log::line(&format!("EDIT drops from Explorer won't work: {e}"));
        }
    });
    if let Err(e) = went {
        crate::log::line(&format!("EDIT drops from Explorer won't work: {e}"));
    }
}
