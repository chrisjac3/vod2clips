//! The one-shot HTTP listener on `127.0.0.1` that receives TikTok's redirect after the login.

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::{AuthError, Secret};

/// What the browser shows after the redirect.
const DONE_PAGE: &str = "<!doctype html><meta charset=\"utf-8\"><title>VOD2Clips</title>\
<p style=\"font-family:sans-serif\">VOD2Clips: TikTok-Anmeldung abgeschlossen. Du kannst diesen Tab schließen.<br>\
TikTok login finished. You can close this tab.</p>";
const MAX_REQUEST: usize = 16 * 1024;
const READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// Outcome of one redirect.
#[derive(Debug, PartialEq, Eq)]
pub enum Callback {
    Code(Secret),
    Error(String),
    /// Not our redirect (another path, or a state that does not match): keep waiting.
    Ignore,
}

/// Wait for the redirect with the authorization code; other requests (a favicon, a stray tab)
/// are answered with 404 and do not end the wait. Each connection is read in its own task, so an
/// idle one (browsers open spare connections ahead of time) never holds up the real redirect.
pub async fn wait(listener: &TcpListener, state: &str) -> Result<Secret, AuthError> {
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (stream, _) = accepted
                    .map_err(|e| AuthError::Network(format!("login listener failed: {e}")))?;
                let (tx, state) = (tx.clone(), state.to_owned());
                tokio::spawn(async move {
                    if let Some(result) = handle(stream, &state).await {
                        let _ = tx.send(result).await;
                    }
                });
            }
            Some(result) = rx.recv() => return result,
        }
    }
}

/// Answer one connection; `None` if it was not our redirect.
async fn handle(mut stream: TcpStream, state: &str) -> Option<Result<Secret, AuthError>> {
    let Ok(Ok(line)) = tokio::time::timeout(READ_TIMEOUT, read_request_line(&mut stream)).await
    else {
        return None;
    };
    match parse(&line, state) {
        Callback::Ignore => {
            respond(&mut stream, "404 Not Found", "").await;
            None
        }
        Callback::Code(code) => {
            respond(&mut stream, "200 OK", DONE_PAGE).await;
            Some(Ok(code))
        }
        Callback::Error(e) => {
            respond(&mut stream, "200 OK", DONE_PAGE).await;
            Some(Err(if e == "access_denied" {
                AuthError::Denied
            } else {
                AuthError::Rejected(e)
            }))
        }
    }
}

/// The request line of an HTTP request, e.g. `GET /callback/?code=… HTTP/1.1`.
async fn read_request_line(stream: &mut TcpStream) -> std::io::Result<String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < MAX_REQUEST {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let text = String::from_utf8_lossy(&buf);
    Ok(text.lines().next().unwrap_or_default().to_owned())
}

async fn respond(stream: &mut TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    // The browser may already be gone; the login result does not depend on this answer.
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// Read the redirect from the request line. Only `GET /callback/` with the expected `state`
/// counts, so a forged request from another page cannot inject a code (CSRF).
pub fn parse(request_line: &str, state: &str) -> Callback {
    let mut parts = request_line.split_whitespace();
    let (Some("GET"), Some(target)) = (parts.next(), parts.next()) else {
        return Callback::Ignore;
    };
    let Ok(url) = url::Url::parse(&format!("http://127.0.0.1{target}")) else {
        return Callback::Ignore;
    };
    if url.path() != "/callback/" {
        return Callback::Ignore;
    }
    let param = |key: &str| {
        url.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
    };
    if param("state").as_deref() != Some(state) {
        return Callback::Ignore;
    }
    match (param("code"), param("error")) {
        (_, Some(error)) => Callback::Error(error),
        (Some(code), None) if !code.is_empty() => Callback::Code(Secret::new(code)),
        _ => Callback::Error("no code in the redirect".to_owned()),
    }
}
