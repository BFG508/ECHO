//! Routing, request policy and handlers.

use std::{
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use axum::{
    Extension, Json, Router,
    body::{Body, Bytes},
    extract::{Path, Request, State},
    http::{
        HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, header, uri::PathAndQuery,
    },
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use http_body_util::{BodyExt, LengthLimitError, Limited};
use serde::Serialize;
use tokio::time::timeout;
use tower::ServiceExt;
use tower_http::services::ServeDir;

use crate::{
    config::Config,
    error::ApiError,
    models::{
        CreatedEcho, EchoPayload, NewEcho, access_token_hash, is_base64url, is_echo_id,
        parse_object,
    },
    origin::{Origin, Scheme},
    proxy::Client,
    store::{Bucket, RateLimit, Store, StoreError},
};

/// Release version reported by the health endpoint.
pub const VERSION: &str = include_str!("../../VERSION").trim_ascii();

const BODY_TIMEOUT: Duration = Duration::from_secs(30);

const API_CSP: HeaderValue =
    HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'; base-uri 'none'");
/// Trusted Types make the browser refuse any string that would reach an HTML or script
/// sink, so a flaw in the client cannot turn message text into code.
const PAGE_CSP: HeaderValue = HeaderValue::from_static(
    "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self'; \
     connect-src 'self'; object-src 'none'; worker-src 'none'; frame-ancestors 'none'; \
     base-uri 'none'; form-action 'self'; require-trusted-types-for 'script'; \
     trusted-types 'none'",
);
const SECURITY_HEADERS: [(HeaderName, HeaderValue); 6] = [
    (
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    ),
    (header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY")),
    (
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    ),
    (
        HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), geolocation=(), payment=(), usb=()"),
    ),
    (
        HeaderName::from_static("cross-origin-opener-policy"),
        HeaderValue::from_static("same-origin"),
    ),
    (
        HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("same-origin"),
    ),
];
const HSTS: HeaderValue = HeaderValue::from_static("max-age=31536000; includeSubDomains");
const NO_STORE: HeaderValue = HeaderValue::from_static("no-store, max-age=0");

/// Dependencies shared by all requests.
#[derive(Clone)]
struct AppState {
    config: Arc<Config>,
    store: Store,
    files: ServeDir,
}

/// Builds the application.
///
/// The server attaches a [`PeerAddr`](crate::proxy::PeerAddr) extension to each request; without one the
/// client counts as unidentified and untrusted.
pub fn router(config: Arc<Config>, store: Store) -> Router {
    let files = ServeDir::new(&config.static_dir)
        .append_index_html_on_directories(false)
        .precompressed_br()
        .precompressed_gzip();
    let state = AppState {
        config,
        store,
        files,
    };
    let api = Router::new()
        .route("/api/health", get(health).head(route_not_found))
        .route("/api/echoes", post(create))
        .route("/api/echoes/{id}/reveal", post(reveal))
        .fallback(route_not_found)
        .method_not_allowed_fallback(route_not_found)
        .with_state(state.clone());
    // Nesting the API lets `guard` see final responses, including the headers that
    // the inner router adds itself.
    Router::new()
        .fallback_service(api)
        .layer(middleware::from_fn_with_state(state, guard))
}

/// Current Unix time in seconds.
pub fn unix_now() -> Result<i64, StoreError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
        .ok_or(StoreError::Clock)
}

/// Applies the policy common to all requests and the headers common to all responses.
async fn guard(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let peer = request.extensions().get().copied().unwrap_or_default();
    let client = Client::resolve(peer, request.headers(), &state.config.trusted_proxies);
    let hsts = state.config.enable_hsts && client.scheme == Scheme::Https;

    let mut response = dispatch(&state, client, request, next)
        .await
        .unwrap_or_else(IntoResponse::into_response);

    let headers = response.headers_mut();
    headers.extend(SECURITY_HEADERS);
    headers
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(API_CSP);
    headers.entry(header::CACHE_CONTROL).or_insert(NO_STORE);
    // Method mismatches are reported as 404, where `Allow` has no meaning.
    headers.remove(header::ALLOW);
    if let Some(content_type) = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| with_charset(value.as_bytes()))
    {
        headers.insert(header::CONTENT_TYPE, content_type);
    }
    if hsts {
        headers.insert(header::STRICT_TRANSPORT_SECURITY, HSTS);
    }
    response
}

/// Declares UTF-8 for the text formats this application serves.
fn with_charset(content_type: &[u8]) -> Option<HeaderValue> {
    let value = match content_type {
        b"application/json" => "application/json; charset=utf-8",
        b"text/html" => "text/html; charset=utf-8",
        b"text/css" => "text/css; charset=utf-8",
        b"text/javascript" => "text/javascript; charset=utf-8",
        _ => return None,
    };
    Some(HeaderValue::from_static(value))
}

/// Runs the checks in the order clients have always observed: body size, static
/// files, origin, preflight, then the API route.
async fn dispatch(
    state: &AppState,
    client: Client,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let (mut parts, body) = request.into_parts();
    let body = read_body(&parts.headers, body, state.config.max_body_bytes()).await?;

    if matches!(parts.method, Method::GET | Method::HEAD)
        && let Some(response) = static_file(state, &parts.method, &parts.uri, &parts.headers).await
    {
        return Ok(response);
    }

    let allow_origin = allowed_origin(&state.config, &client, &parts.headers)?;
    let mut response = if parts.method == Method::OPTIONS {
        (
            StatusCode::NO_CONTENT,
            [
                (
                    header::ACCESS_CONTROL_ALLOW_METHODS,
                    HeaderValue::from_static("GET, POST, OPTIONS"),
                ),
                (
                    header::ACCESS_CONTROL_ALLOW_HEADERS,
                    HeaderValue::from_static("Content-Type"),
                ),
                (
                    header::ACCESS_CONTROL_MAX_AGE,
                    HeaderValue::from_static("600"),
                ),
            ],
        )
            .into_response()
    } else {
        parts.extensions.insert(client);
        next.run(Request::from_parts(parts, Body::from(body))).await
    };
    if let Some(origin) = allow_origin {
        let headers = response.headers_mut();
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    }
    Ok(response)
}

/// Buffers the request body within a size and time limit.
async fn read_body(headers: &HeaderMap, body: Body, limit: usize) -> Result<Bytes, ApiError> {
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok()?.parse::<u64>().ok());
    if declared.is_some_and(|length| usize::try_from(length).map_or(true, |length| length > limit))
    {
        return Err(ApiError::RequestTooLarge);
    }
    match timeout(BODY_TIMEOUT, Limited::new(body, limit).collect()).await {
        Err(_) => Err(ApiError::RequestTimeout),
        Ok(Ok(body)) => Ok(body.to_bytes()),
        Ok(Err(error)) if error.is::<LengthLimitError>() => Err(ApiError::RequestTooLarge),
        Ok(Err(_)) => Err(ApiError::UnreadableBody),
    }
}

/// Serves a file of the built frontend, or `None` if the path does not name one.
async fn static_file(
    state: &AppState,
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
) -> Option<Response> {
    let path = uri.path();
    if path == "/api" || path.starts_with("/api/") {
        return None;
    }
    let is_index = path == "/";
    let mut request = Request::new(Body::empty());
    *request.method_mut() = method.clone();
    *request.headers_mut() = headers.clone();
    *request.uri_mut() = if is_index {
        Uri::from(PathAndQuery::from_static("/index.html"))
    } else {
        uri.clone()
    };

    let mut response = match state.files.clone().oneshot(request).await {
        Ok(response) if response.status() != StatusCode::NOT_FOUND => response.map(Body::new),
        _ => return None,
    };
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_SECURITY_POLICY, PAGE_CSP);
    if !is_index {
        // File names carry no version, so caches must revalidate.
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    }
    Some(response)
}

/// Checks the `Origin` header and returns the value to echo in CORS headers.
fn allowed_origin(
    config: &Config,
    client: &Client,
    headers: &HeaderMap,
) -> Result<Option<HeaderValue>, ApiError> {
    let Some(value) = headers
        .get(header::ORIGIN)
        .filter(|value| !value.is_empty())
    else {
        return Ok(None);
    };
    let origin = value
        .to_str()
        .ok()
        .and_then(Origin::parse)
        .filter(|origin| {
            client.origin().as_ref() == Some(origin) || config.allowed_origins.contains(origin)
        });
    match origin {
        Some(_) => Ok(Some(value.clone())),
        None => Err(ApiError::OriginNotAllowed),
    }
}

async fn enforce_rate_limit(
    state: &AppState,
    client: &Client,
    bucket: Bucket,
    limit: i64,
) -> Result<(), ApiError> {
    let outcome = state
        .store
        .consume(
            bucket,
            &client.ip.to_string(),
            limit,
            state.config.rate_window_seconds,
            unix_now()?,
        )
        .await?;
    match outcome {
        RateLimit::Allowed => Ok(()),
        RateLimit::Limited { retry_after } => {
            tracing::info!(event = "rate_limited", bucket = bucket.name());
            Err(ApiError::RateLimited { retry_after })
        }
    }
}

#[derive(Serialize)]
struct Health {
    status: &'static str,
    service: &'static str,
    version: &'static str,
}

async fn health() -> Response {
    json(
        StatusCode::OK,
        Health {
            status: "ok",
            service: "ECHO",
            version: VERSION,
        },
    )
}

async fn route_not_found() -> ApiError {
    ApiError::RouteNotFound
}

async fn create(
    State(state): State<AppState>,
    Extension(client): Extension<Client>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    enforce_rate_limit(&state, &client, Bucket::Create, state.config.create_limit).await?;
    let echo = NewEcho::from_json(
        &parse_object(&headers, &body)?,
        state.config.max_ciphertext_chars,
    )?;

    let now = unix_now()?;
    if !state.store.create(&echo, now).await? {
        return Err(ApiError::IdConflict);
    }
    tracing::info!(
        event = "echo_created",
        burn_after_reveal = echo.burn_after_reading,
        ttl_seconds = echo.expires_in_seconds,
        duration_ms = elapsed_ms(started),
    );
    Ok(json(
        StatusCode::CREATED,
        CreatedEcho {
            id: echo.id,
            created_at: now,
            expires_at: now.saturating_add(echo.expires_in_seconds),
        },
    ))
}

async fn reveal(
    State(state): State<AppState>,
    Extension(client): Extension<Client>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    // Segments that could never be identifiers are unknown routes and cost no budget.
    if id.len() > 64 || !is_base64url(&id) {
        return Err(ApiError::RouteNotFound);
    }
    enforce_rate_limit(&state, &client, Bucket::Reveal, state.config.reveal_limit).await?;
    if !is_echo_id(&id) {
        return Err(ApiError::EchoNotFound);
    }
    let presented_hash = access_token_hash(&parse_object(&headers, &body)?)?;

    let payload: EchoPayload = state
        .store
        .reveal(&id, &presented_hash, unix_now)
        .await?
        .ok_or(ApiError::EchoNotFound)?;
    tracing::info!(
        event = "echo_revealed",
        burn_after_reveal = payload.burn_after_reading,
        duration_ms = elapsed_ms(started),
    );
    Ok(json(StatusCode::OK, payload))
}

fn json(status: StatusCode, payload: impl Serialize) -> Response {
    (status, Json(payload)).into_response()
}

/// Elapsed milliseconds with two decimals.
fn elapsed_ms(started: Instant) -> f64 {
    (started.elapsed().as_secs_f64() * 100_000.0).round() / 100.0
}
