//! Models of an OpenAI-compatible server on this computer, such as Ollama or LM Studio (#130).

use std::time::Duration;

use serde::Deserialize;

const TIMEOUT: Duration = Duration::from_secs(5);

/// Whether `url` is an `http` server on this computer, like `local_url` in the core's
/// `providers.py`.
#[must_use]
pub fn is_local(url: &str) -> bool {
    reqwest::Url::parse(url.trim()).is_ok_and(|u| {
        u.scheme() == "http"
            && matches!(
                u.host_str(),
                Some("localhost" | "127.0.0.1" | "[::1]" | "::1")
            )
    })
}

/// The names of the models the server offers.
///
/// # Errors
/// The address is not on this computer, or no such server answers there.
pub async fn models(url: &str) -> Result<Vec<String>, String> {
    #[derive(Deserialize)]
    struct Model {
        id: String,
    }
    #[derive(Deserialize)]
    struct Models {
        // Ollama sends null without a model
        data: Option<Vec<Model>>,
    }
    if !is_local(url) {
        return Err("only a server on this computer is allowed (http://localhost:…)".into());
    }
    let url = format!("{}/models", url.trim().trim_end_matches('/'));
    let failed = |e: reqwest::Error| format!("no answer from {url}: {}", e.without_url());
    // Neither a proxy nor a redirect may lead to another computer.
    let http = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIMEOUT)
        .build()
        .map_err(failed)?;
    let answer = http.get(&url).send().await.map_err(failed)?;
    if !answer.status().is_success() {
        return Err(format!("{url} answered {}", answer.status()));
    }
    let models: Models = answer.json().await.map_err(failed)?;
    let models = models.data.unwrap_or_default();
    Ok(models.into_iter().map(|m| m.id).collect())
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    #[test]
    fn only_this_computer_is_local() {
        for url in [
            "http://localhost:11434/v1",
            " http://127.0.0.1:1234/v1/ ",
            "http://[::1]:1234/v1",
        ] {
            assert!(is_local(url), "{url}");
        }
        for url in [
            "",
            "localhost:11434",
            "https://localhost/v1",
            "http://192.168.0.5/v1",
            "http://localhost@example.com/v1",
            "http://localhost.example.com/v1",
        ] {
            assert!(!is_local(url), "{url}");
        }
    }

    #[tokio::test]
    async fn models_are_listed() {
        let server = MockServer::start().await;
        let reply = |body| ResponseTemplate::new(200).set_body_json(body);
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(reply(json!({"object": "list", "data": [{"id": "a:8b"}]})))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(reply(json!({"object": "list", "data": null})))
            .mount(&server)
            .await;
        let url = format!("{}/v1/", server.uri());
        assert_eq!(models(&url).await.unwrap(), ["a:8b"]);
        assert_eq!(models(&url).await.unwrap(), Vec::<String>::new());
        assert!(models("http://example.com/v1").await.is_err());
    }

    #[tokio::test]
    async fn a_redirect_is_not_followed() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(302).insert_header("Location", "http://example.com/"),
            )
            .mount(&server)
            .await;
        assert!(models(&server.uri()).await.unwrap_err().contains("302"));
    }
}
