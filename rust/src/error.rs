//! Client-visible errors.

use axum::{
    Json,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Serialize;
use thiserror::Error;

use crate::store::StoreError;

/// A request failure. The display text is part of the public API.
#[derive(Debug, Error)]
pub enum ApiError {
    /// No route matches the method and path.
    #[error("Resource not found.")]
    RouteNotFound,
    /// The echo is absent, expired, consumed, or the access proof is wrong. These
    /// cases are deliberately indistinguishable.
    #[error("Echo not found or no longer available.")]
    EchoNotFound,
    /// The browser origin is not allowed.
    #[error("Request origin is not allowed.")]
    OriginNotAllowed,
    /// The body exceeds the configured limit.
    #[error("Request body is too large.")]
    RequestTooLarge,
    /// The body did not arrive in time.
    #[error("Request body was not received in time.")]
    RequestTimeout,
    /// The body could not be read.
    #[error("Unable to read request body.")]
    UnreadableBody,
    /// The body is not declared as JSON.
    #[error("Content-Type must be application/json.")]
    UnsupportedMediaType,
    /// The body is not valid JSON.
    #[error("Request body is not valid JSON.")]
    InvalidJson,
    /// The body is valid JSON but not an object.
    #[error("JSON body must be an object.")]
    NotAnObject,
    /// The body contains an unknown key.
    #[error("Request contains an unexpected field.")]
    UnexpectedField,
    /// A field is missing or malformed.
    #[error("Invalid field: {0}.")]
    InvalidField(&'static str),
    /// The identifier is already in use.
    #[error("Please retry with a newly generated echo.")]
    IdConflict,
    /// The client exceeded its request budget.
    #[error("Too many requests. Please try again shortly.")]
    RateLimited {
        /// Seconds until the current window ends.
        retry_after: i64,
    },
    /// The database failed. Details are logged but never returned.
    #[error("The server could not complete the request.")]
    Internal(#[from] StoreError),
}

impl ApiError {
    /// HTTP status and stable machine-readable code.
    pub const fn status_and_code(&self) -> (StatusCode, &'static str) {
        match self {
            Self::RouteNotFound | Self::EchoNotFound => (StatusCode::NOT_FOUND, "not_found"),
            Self::OriginNotAllowed => (StatusCode::FORBIDDEN, "origin_not_allowed"),
            Self::RequestTooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "request_too_large"),
            Self::RequestTimeout => (StatusCode::REQUEST_TIMEOUT, "request_timeout"),
            Self::UnreadableBody | Self::UnexpectedField => {
                (StatusCode::BAD_REQUEST, "invalid_request")
            }
            Self::UnsupportedMediaType => {
                (StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type")
            }
            Self::InvalidJson | Self::NotAnObject => (StatusCode::BAD_REQUEST, "invalid_json"),
            Self::InvalidField(_) => (StatusCode::BAD_REQUEST, "invalid_field"),
            Self::IdConflict => (StatusCode::CONFLICT, "id_conflict"),
            Self::RateLimited { .. } => (StatusCode::TOO_MANY_REQUESTS, "rate_limited"),
            Self::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
        }
    }
}

#[derive(Serialize)]
struct Envelope {
    error: Detail,
}

#[derive(Serialize)]
struct Detail {
    code: &'static str,
    message: String,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code) = self.status_and_code();
        match &self {
            Self::Internal(error) => tracing::error!(event = "internal_error", %error),
            // Unknown paths are mostly scanner noise.
            Self::RouteNotFound => {}
            _ => tracing::info!(event = "request_rejected", status = status.as_u16(), code),
        }

        let message = self.to_string();
        let body = Json(Envelope {
            error: Detail { code, message },
        });
        let mut response = (status, body).into_response();
        if let Self::RateLimited { retry_after } = self {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(retry_after));
        }
        response
    }
}
