//! Replays requests recorded against the PHP 1.1.2 backend.
//!
//! The fixture holds each request with the status, headers and body that PHP returned.
//! Two things were normalised while recording: timestamps, and the `Content-Type` that
//! PHP attached to empty 204 responses. The health endpoint reports the current version.
use std::collections::BTreeMap;

use axum::body::Body;
use echo_server::app::VERSION;
use serde::Deserialize;

use crate::support::TestApp;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Exchange {
    name: String,
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    /// Run-length encoded text.
    body: Vec<(String, usize)>,
    status: u16,
    response_headers: BTreeMap<String, String>,
    response_body: String,
}

#[tokio::test]
async fn responses_match_php() {
    let exchanges: Vec<Exchange> =
        serde_json::from_str(include_str!("../fixtures/php-1.1.2-contract.json")).unwrap();
    assert!(exchanges.len() > 80);
    let app = TestApp::new(&[
        ("ECHO_ALLOWED_ORIGINS", "https://example.org/"),
        ("ECHO_TRUSTED_PROXIES", "127.0.0.1"),
        ("ECHO_ENABLE_HSTS", "true"),
        ("ECHO_CREATE_LIMIT", "300"),
        ("ECHO_REVEAL_LIMIT", "300"),
    ])
    .await;
    let version = format!(r#""version":"{VERSION}""#);
    let timestamps = regex_lite::Regex::new(r#"("(?:createdAt|expiresAt)":)\d{10}"#).unwrap();

    for expected in exchanges {
        let headers: Vec<_> = expected
            .headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let body: String = expected
            .body
            .iter()
            .map(|(text, count)| text.repeat(*count))
            .collect();
        let path = expected.path.replace("PORT", "18080");
        let actual = app
            .request(&expected.method, &path, &headers, Body::from(body))
            .await;

        let name = &expected.name;
        assert_eq!(actual.status.as_u16(), expected.status, "{name}: status");
        assert_eq!(
            timestamps.replace_all(&actual.body, "${1}T"),
            expected
                .response_body
                .replace(r#""version":"1.1.2""#, &version),
            "{name}: body"
        );
        let actual_headers: BTreeMap<_, _> = actual
            .headers
            .iter()
            .filter(|(name, _)| *name != "content-length")
            .map(|(name, value)| (name.to_string(), value.to_str().unwrap().to_owned()))
            .collect();
        assert_eq!(actual_headers, expected.response_headers, "{name}: headers");
    }
}
