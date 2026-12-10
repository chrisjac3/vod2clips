//! Wizard commands that need the window or the browser: folder picker and Twitch activation page.

use std::path::PathBuf;

/// Only Twitch pages may be opened this way.
const TWITCH_ORIGINS: [&str; 2] = ["https://www.twitch.tv/", "https://id.twitch.tv/"];

fn is_twitch_page(url: &str) -> bool {
    TWITCH_ORIGINS.iter().any(|o| url.starts_with(o)) && !url.contains(['\\', '@', ' '])
}

/// A native folder picker; `None` when cancelled.
#[tauri::command]
pub async fn pick_folder(app: tauri::AppHandle) -> Option<PathBuf> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_folder(move |folder| {
        let _ = tx.send(folder.and_then(|f| f.into_path().ok()));
    });
    rx.await.ok().flatten()
}

/// Open Twitch's activation page (the `verification_uri` of the device login) in the browser.
#[tauri::command]
pub async fn twitch_open_activation(app: tauri::AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !is_twitch_page(&url) {
        return Err(format!("not a Twitch page: {url}"));
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| format!("could not open the browser: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_twitch_pages_are_opened() {
        assert!(is_twitch_page("https://www.twitch.tv/activate"));
        assert!(is_twitch_page(
            "https://www.twitch.tv/activate?device-code=ABCDEFGH"
        ));
        assert!(is_twitch_page("https://id.twitch.tv/oauth2/device"));
        for bad in [
            "http://www.twitch.tv/activate",
            "https://www.twitch.tv.example.com/",
            "https://example.com/?https://www.twitch.tv/",
            "https://www.twitch.tv@example.com/",
            "file:///C:/Windows",
            "",
        ] {
            assert!(!is_twitch_page(bad), "{bad}");
        }
    }
}
