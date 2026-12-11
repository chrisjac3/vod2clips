//! The "Buy me a coffee" link: opens the maintainer's support page in the browser.

/// The only page this command opens. Fixed here so the frontend cannot pass another URL.
pub const SUPPORT_URL: &str = "https://buymeacoffee.com/dozytv";

/// Open the support page in the default browser. The app itself makes no request to it.
#[tauri::command]
pub async fn open_support_page(app: tauri::AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_url(SUPPORT_URL, None::<&str>)
        .map_err(|e| format!("could not open the browser: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_support_page_is_https_on_buymeacoffee() {
        assert!(SUPPORT_URL.starts_with("https://buymeacoffee.com/"));
    }
}
