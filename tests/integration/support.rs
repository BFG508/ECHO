//! Shared fixtures.
use std::{fs, path::Path, sync::Arc, time::Duration};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderMap, Request, StatusCode, header},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use echo_server::{app, config::Config, models::NewEcho, proxy::PeerAddr, store::Store};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tower::ServiceExt;

pub const SECRET: &str = "unit-test-rate-limit-secret-at-least-32-bytes";
pub const CIPHERTEXT: &str = "ciphertext-value-long-enough";

/// Access proof and its hash, as a browser would derive them.
pub fn proof(byte: u8) -> (String, String) {
    let proof = [byte; 32];
    (
        URL_SAFE_NO_PAD.encode(proof),
        URL_SAFE_NO_PAD.encode(Sha256::digest(proof)),
    )
}

pub fn id(letter: char) -> String {
    letter.to_string().repeat(22)
}

pub fn echo(letter: char, burn: bool, seconds: i64) -> NewEcho {
    NewEcho {
        id: id(letter),
        ciphertext: CIPHERTEXT.to_owned(),
        iv: "V".repeat(16),
        access_token_hash: proof(7).1,
        burn_after_reading: burn,
        expires_in_seconds: seconds,
        max_failed_reveals: None,
    }
}

pub fn create_body(letter: char, burn: bool) -> Value {
    json!({
        "id": id(letter),
        "ciphertext": CIPHERTEXT,
        "iv": "V".repeat(16),
        "accessTokenHash": proof(7).1,
        "burnAfterReading": burn,
        "expiresInSeconds": 300,
    })
}

pub async fn open(path: &Path) -> Store {
    Store::open(path, Duration::from_secs(10), SECRET)
        .await
        .unwrap()
}

pub struct TestApp {
    pub router: Router,
    pub store: Store,
    _directory: TempDir,
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: String,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap()
    }

    pub fn header(&self, name: &str) -> &str {
        self.headers
            .get(name)
            .map_or("", |value| value.to_str().unwrap())
    }
}

impl TestApp {
    pub async fn new(variables: &[(&str, &str)]) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let files = directory.path().join("dist");
        fs::create_dir_all(files.join("assets")).unwrap();
        fs::write(
            files.join("index.html"),
            "<!doctype html><title>ECHO</title>",
        )
        .unwrap();
        fs::write(files.join("styles.css"), "body{}").unwrap();
        fs::write(files.join("styles.css.gz"), b"gzip bytes").unwrap();
        fs::write(files.join("styles.css.br"), b"brotli bytes").unwrap();
        fs::write(files.join("assets/main.js"), "export {};").unwrap();
        fs::write(directory.path().join("private.txt"), "outside the web root").unwrap();

        let database = directory.path().join("echo.sqlite");
        let config = Config::from_lookup(|name| match name {
            "ECHO_DSN" => Some(format!("sqlite:{}", database.display())),
            "ECHO_STATIC_DIR" => Some(files.display().to_string()),
            _ => variables
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned()),
        })
        .unwrap();
        let store = open(&config.database_path).await;
        Self {
            router: app::router(Arc::new(config), store.clone()),
            store,
            _directory: directory,
        }
    }

    pub async fn send(&self, request: Request<Body>) -> Reply {
        send(self.router.clone(), request).await
    }

    pub async fn get(&self, path: &str, headers: &[(&str, &str)]) -> Reply {
        self.request("GET", path, headers, Body::empty()).await
    }

    pub async fn post(&self, path: &str, body: &Value) -> Reply {
        let headers = [("content-type", "application/json")];
        self.request("POST", path, &headers, Body::from(body.to_string()))
            .await
    }

    pub async fn reveal(&self, letter: char, token: &str) -> Reply {
        let path = format!("/api/echoes/{}/reveal", id(letter));
        self.post(&path, &json!({ "accessToken": token })).await
    }

    pub async fn request(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Body,
    ) -> Reply {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "127.0.0.1:18080")
            .extension(PeerAddr([127, 0, 0, 1].into()));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        self.send(request.body(body).unwrap()).await
    }
}

pub async fn send(router: Router, request: Request<Body>) -> Reply {
    let (parts, body) = router.oneshot(request).await.unwrap().into_parts();
    let body = to_bytes(body, 4 << 20).await.unwrap();
    Reply {
        status: parts.status,
        headers: parts.headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    }
}
