//! HTTP behaviour that the recorded contract does not cover.
use std::{
    pin::Pin,
    task::{Context, Poll},
};

use axum::{
    body::{Body, Bytes},
    http::StatusCode,
};
use hyper::body::Frame;
use serde_json::json;

use crate::{
    corpus::SQL_INJECTION,
    support::{TestApp, create_body, id, proof},
};

#[tokio::test]
async fn static_files_carry_page_headers() {
    let app = TestApp::new(&[]).await;
    for (path, content_type, cache) in [
        ("/", "text/html; charset=utf-8", "no-store, max-age=0"),
        ("/index.html", "text/html; charset=utf-8", "no-cache"),
        ("/styles.css", "text/css; charset=utf-8", "no-cache"),
        (
            "/assets/main.js",
            "text/javascript; charset=utf-8",
            "no-cache",
        ),
    ] {
        let reply = app.get(path, &[]).await;
        assert_eq!(reply.status, StatusCode::OK, "{path}");
        assert_eq!(reply.header("content-type"), content_type);
        assert_eq!(reply.header("cache-control"), cache);
        let csp = reply.header("content-security-policy");
        assert!(csp.contains("script-src 'self'"), "{csp}");
        assert!(csp.contains("require-trusted-types-for 'script'"), "{csp}");
        assert!(csp.contains("trusted-types 'none'"), "{csp}");
        assert_eq!(reply.header("x-content-type-options"), "nosniff");
        assert_eq!(reply.header("x-frame-options"), "DENY");
        assert_eq!(reply.header("referrer-policy"), "no-referrer");

        let head = app.request("HEAD", path, &[], Body::empty()).await;
        assert_eq!((head.status, head.body.as_str()), (StatusCode::OK, ""));
    }
}

#[tokio::test]
async fn static_files_support_compression_and_revalidation() {
    let app = TestApp::new(&[]).await;
    let zipped = app.get("/styles.css", &[("accept-encoding", "gzip")]).await;
    assert_eq!(zipped.header("content-encoding"), "gzip");
    assert_eq!(zipped.body, "gzip bytes");
    let brotli = app
        .get("/styles.css", &[("accept-encoding", "gzip, deflate, br")])
        .await;
    assert_eq!(brotli.header("content-encoding"), "br");
    assert_eq!(brotli.body, "brotli bytes");

    let plain = app.get("/styles.css", &[]).await;
    assert_eq!(plain.header("content-encoding"), "");
    let modified = plain.header("last-modified");
    let cached = app
        .get("/styles.css", &[("if-modified-since", modified)])
        .await;
    assert_eq!(cached.status, StatusCode::NOT_MODIFIED);
}

#[tokio::test]
async fn files_outside_the_web_root_are_unreachable() {
    let app = TestApp::new(&[]).await;
    for path in [
        "/../private.txt",
        "/%2e%2e/private.txt",
        "/assets/..%2f..%2fprivate.txt",
        "/..%5cprivate.txt",
        "/assets",
        "/assets/",
        "/%00",
        "/echo.sqlite",
    ] {
        let reply = app.get(path, &[]).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{path}");
        assert_eq!(reply.json()["error"]["code"], "not_found");
    }
}

#[tokio::test]
async fn rate_limits_are_exact_per_client_and_bucket() {
    let app = TestApp::new(&[
        ("ECHO_CREATE_LIMIT", "3"),
        ("ECHO_REVEAL_LIMIT", "2"),
        ("ECHO_RATE_WINDOW_SECONDS", "3600"),
        ("ECHO_TRUSTED_PROXIES", "127.0.0.1"),
    ])
    .await;
    let create = |ip: &'static str| {
        let headers = [("content-type", "text/plain"), ("x-forwarded-for", ip)];
        let app = &app;
        async move {
            app.request("POST", "/api/echoes", &headers, Body::empty())
                .await
        }
    };
    // Rejected requests spend budget too, so probing is not free.
    for _ in 0..3 {
        assert_eq!(
            create("203.0.113.9").await.status,
            StatusCode::UNSUPPORTED_MEDIA_TYPE
        );
    }
    let limited = create("203.0.113.9").await;
    assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(limited.json()["error"]["code"], "rate_limited");
    let retry_after: i64 = limited.header("retry-after").parse().unwrap();
    assert!((1..=3600).contains(&retry_after));

    // Only the hop written by the proxy counts; spoofed prefixes change nothing.
    assert_eq!(
        create("1.1.1.1, 203.0.113.9").await.status,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        create("203.0.113.10").await.status,
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );

    let (token, _) = proof(7);
    assert_eq!(app.reveal('A', &token).await.status, StatusCode::NOT_FOUND);
    assert_eq!(app.reveal('A', &token).await.status, StatusCode::NOT_FOUND);
    assert_eq!(
        app.reveal('A', &token).await.status,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn burned_echo_is_gone_and_wrong_proof_does_not_burn() {
    let app = TestApp::new(&[]).await;
    let created = app.post("/api/echoes", &create_body('A', true)).await;
    assert_eq!(created.status, StatusCode::CREATED);
    let created = created.json();
    assert_eq!(
        created["expiresAt"].as_i64().unwrap() - created["createdAt"].as_i64().unwrap(),
        300
    );

    assert_eq!(
        app.reveal('A', &proof(8).0).await.status,
        StatusCode::NOT_FOUND
    );
    let revealed = app.reveal('A', &proof(7).0).await;
    assert_eq!(revealed.status, StatusCode::OK);
    assert_eq!(revealed.json()["burnAfterReading"], true);
    assert_eq!(
        app.reveal('A', &proof(7).0).await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn wrong_proofs_up_to_the_limit_delete_the_echo() {
    let app = TestApp::new(&[]).await;
    let mut body = create_body('B', false);
    body["maxFailedReveals"] = json!(2);
    assert_eq!(
        app.post("/api/echoes", &body).await.status,
        StatusCode::CREATED
    );
    body["id"] = json!(id('C'));
    body["maxFailedReveals"] = json!(0);
    assert_eq!(
        app.post("/api/echoes", &body).await.json()["error"]["message"],
        "Invalid field: maxFailedReveals."
    );

    assert_eq!(
        app.reveal('B', &proof(8).0).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(app.reveal('B', &proof(7).0).await.status, StatusCode::OK);
    assert_eq!(
        app.reveal('B', &proof(8).0).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.reveal('B', &proof(7).0).await.status,
        StatusCode::NOT_FOUND,
        "the second wrong proof deleted the echo"
    );
}

#[tokio::test]
async fn invalid_utf8_is_invalid_json() {
    let app = TestApp::new(&[]).await;
    let headers = [("content-type", "application/json")];
    let body = Body::from(&b"{\"\xff\":1}"[..]);
    let reply = app.request("POST", "/api/echoes", &headers, body).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    assert_eq!(reply.json()["error"]["code"], "invalid_json");
}

#[tokio::test]
async fn sql_injection_attempts_change_nothing() {
    let app = TestApp::new(&[("ECHO_CREATE_LIMIT", "1000"), ("ECHO_REVEAL_LIMIT", "1000")]).await;
    app.post("/api/echoes", &create_body('S', true)).await;
    let (token, hash) = proof(7);

    for attack in SQL_INJECTION {
        for field in ["id", "ciphertext", "iv", "accessTokenHash"] {
            let mut body = create_body('T', true);
            body[field] = json!(attack);
            let reply = app.post("/api/echoes", &body).await;
            assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{field}: {attack}");
        }
        let path = format!("/api/echoes/{}/reveal", id('S'));
        let reply = app.post(&path, &json!({ "accessToken": attack })).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST);

        // Bypass validation: bound parameters must hold on their own.
        for (id, hash) in [(attack, hash.as_str()), (&id('S'), attack)] {
            assert!(
                app.store
                    .reveal(id, hash, || Ok(0))
                    .await
                    .unwrap()
                    .is_none()
            );
        }
        app.store
            .consume(echo_server::store::Bucket::Create, attack, 5, 60, 0)
            .await
            .unwrap();
    }
    assert_eq!(app.reveal('S', &token).await.status, StatusCode::OK);
}

/// A body that yields one frame and then stalls or fails.
struct BrokenBody {
    frame: Option<Bytes>,
    fails: bool,
}

impl hyper::body::Body for BrokenBody {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        match self.frame.take() {
            Some(bytes) => Poll::Ready(Some(Ok(Frame::data(bytes)))),
            None if self.fails => Poll::Ready(Some(Err(std::io::Error::other("connection reset")))),
            None => Poll::Pending,
        }
    }
}

#[tokio::test]
async fn undeclared_oversized_bodies_are_cut_off() {
    let app = TestApp::new(&[("ECHO_MAX_CIPHERTEXT_CHARS", "4096")]).await;
    let limit = 4096 + 8192;
    for (size, status) in [
        (limit, StatusCode::BAD_REQUEST),
        (limit + 1, StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        // No Content-Length header, as with chunked transfer encoding.
        let headers = [("content-type", "application/json")];
        let body = Body::from(vec![b'x'; size]);
        let reply = app.request("POST", "/api/echoes", &headers, body).await;
        assert_eq!(reply.status, status, "{size}");
    }
}

#[tokio::test]
async fn interrupted_bodies_are_reported() {
    let app = TestApp::new(&[]).await;
    let frame = Some(Bytes::from_static(b"{"));
    let body = Body::new(BrokenBody { frame, fails: true });
    let reply = app.request("POST", "/api/echoes", &[], body).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    assert_eq!(reply.json()["error"]["code"], "invalid_request");
}

#[tokio::test]
async fn stalled_bodies_time_out() {
    let app = TestApp::new(&[]).await;
    tokio::time::pause();
    let body = Body::new(BrokenBody {
        frame: None,
        fails: false,
    });
    let reply = app.request("POST", "/api/echoes", &[], body).await;
    assert_eq!(reply.status, StatusCode::REQUEST_TIMEOUT);
}

#[tokio::test]
async fn database_failures_reveal_no_details() {
    let app = TestApp::new(&[]).await;
    app.store.close().await;
    let reply = app.post("/api/echoes", &create_body('A', true)).await;
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        reply.json(),
        json!({ "error": {
            "code": "internal_error",
            "message": "The server could not complete the request.",
        } })
    );
    assert_eq!(app.get("/api/health", &[]).await.status, StatusCode::OK);
}
