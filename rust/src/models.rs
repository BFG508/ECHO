//! API payloads and their validation.

use axum::http::{HeaderMap, header};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Serialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::error::ApiError;

/// Lifetimes offered by the user interface, in seconds.
pub const EXPIRATIONS: [i64; 4] = [300, 3_600, 86_400, 604_800];

/// Accepted values of `maxFailedReveals`.
pub const FAILED_REVEAL_LIMITS: std::ops::RangeInclusive<i64> = 1..=10;

/// Deepest accepted nesting of JSON arrays and objects.
const MAX_JSON_DEPTH: usize = 31;

/// A validated request to store an encrypted message.
#[derive(Clone, Debug)]
pub struct NewEcho {
    /// Client-generated identifier.
    pub id: String,
    /// Base64url AES-256-GCM ciphertext.
    pub ciphertext: String,
    /// Base64url nonce.
    pub iv: String,
    /// Base64url SHA-256 of the access proof.
    pub access_token_hash: String,
    /// Whether the first successful reveal deletes the row.
    pub burn_after_reading: bool,
    /// Lifetime in seconds.
    pub expires_in_seconds: i64,
    /// Wrong access proofs after which the row is deleted. `None` means no limit.
    pub max_failed_reveals: Option<i64>,
}

/// Response to a successful creation.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedEcho {
    /// Identifier chosen by the client.
    pub id: String,
    /// Unix time of creation.
    pub created_at: i64,
    /// Unix time at which the echo stops being available.
    pub expires_at: i64,
}

/// Response to a successful reveal.
#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct EchoPayload {
    /// Base64url AES-256-GCM ciphertext.
    pub ciphertext: String,
    /// Base64url nonce.
    pub iv: String,
    /// Whether this reveal consumed the stored copy.
    pub burn_after_reading: bool,
    /// Unix time of creation.
    pub created_at: i64,
    /// Unix time at which the echo stops being available.
    pub expires_at: i64,
}

impl NewEcho {
    /// Validates a creation request.
    pub fn from_json(
        body: &Map<String, Value>,
        max_ciphertext_chars: usize,
    ) -> Result<Self, ApiError> {
        reject_unexpected_keys(
            body,
            &[
                "id",
                "ciphertext",
                "iv",
                "accessTokenHash",
                "burnAfterReading",
                "expiresInSeconds",
                "maxFailedReveals",
            ],
        )?;
        let id = required_string(body, "id")?;
        let ciphertext = required_string(body, "ciphertext")?;
        let iv = required_string(body, "iv")?;
        let access_token_hash = required_string(body, "accessTokenHash")?;

        for (field, valid) in [
            ("id", is_echo_id(id)),
            (
                "ciphertext",
                (24..=max_ciphertext_chars).contains(&ciphertext.len()) && is_base64url(ciphertext),
            ),
            ("iv", iv.len() == 16 && is_base64url(iv)),
            (
                "accessTokenHash",
                access_token_hash.len() == 43 && is_base64url(access_token_hash),
            ),
        ] {
            if !valid {
                return Err(ApiError::InvalidField(field));
            }
        }

        let burn_after_reading = body
            .get("burnAfterReading")
            .and_then(Value::as_bool)
            .ok_or(ApiError::InvalidField("burnAfterReading"))?;
        let expires_in_seconds = body
            .get("expiresInSeconds")
            .and_then(Value::as_i64)
            .filter(|seconds| EXPIRATIONS.contains(seconds))
            .ok_or(ApiError::InvalidField("expiresInSeconds"))?;
        let max_failed_reveals = body
            .get("maxFailedReveals")
            .map(|value| {
                value
                    .as_i64()
                    .filter(|limit| FAILED_REVEAL_LIMITS.contains(limit))
                    .ok_or(ApiError::InvalidField("maxFailedReveals"))
            })
            .transpose()?;

        Ok(Self {
            id: id.to_owned(),
            ciphertext: ciphertext.to_owned(),
            iv: iv.to_owned(),
            access_token_hash: access_token_hash.to_owned(),
            burn_after_reading,
            expires_in_seconds,
            max_failed_reveals,
        })
    }
}

/// Validates a reveal request and returns the base64url SHA-256 of its access proof.
///
/// The proof itself goes no further than this function.
pub fn access_token_hash(body: &Map<String, Value>) -> Result<String, ApiError> {
    reject_unexpected_keys(body, &["accessToken"])?;
    let token = required_string(body, "accessToken")?;
    if token.len() != 43 || !is_base64url(token) {
        return Err(ApiError::InvalidField("accessToken"));
    }
    // The decoder rejects non-canonical trailing bits, so each proof has one spelling.
    let proof = URL_SAFE_NO_PAD
        .decode(token)
        .map_err(|_| ApiError::EchoNotFound)?;
    Ok(URL_SAFE_NO_PAD.encode(Sha256::digest(proof)))
}

/// Parses a request body as a JSON object.
pub fn parse_object(headers: &HeaderMap, body: &[u8]) -> Result<Map<String, Value>, ApiError> {
    let is_json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .trim()
                .to_ascii_lowercase()
                .starts_with("application/json")
        });
    if !is_json {
        return Err(ApiError::UnsupportedMediaType);
    }

    // serde_json bounds recursion on its own; the check below narrows it to the
    // depth accepted by earlier releases.
    let value: Value = serde_json::from_slice(body).map_err(|_| ApiError::InvalidJson)?;
    if depth(&value) > MAX_JSON_DEPTH {
        return Err(ApiError::InvalidJson);
    }
    match value {
        // Earlier releases treated `{}` and objects keyed "0", "1", ... as lists.
        Value::Object(map)
            if !map
                .keys()
                .enumerate()
                .all(|(index, key)| *key == index.to_string()) =>
        {
            Ok(map)
        }
        _ => Err(ApiError::NotAnObject),
    }
}

/// Reports whether a path segment can name an echo at all.
pub fn is_echo_id(value: &str) -> bool {
    (20..=32).contains(&value.len()) && is_base64url(value)
}

/// Reports whether every byte belongs to the base64url alphabet.
pub fn is_base64url(value: &str) -> bool {
    value
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn depth(value: &Value) -> usize {
    match value {
        Value::Array(items) => 1 + items.iter().map(depth).max().unwrap_or(0),
        Value::Object(map) => 1 + map.values().map(depth).max().unwrap_or(0),
        _ => 0,
    }
}

fn reject_unexpected_keys(body: &Map<String, Value>, allowed: &[&str]) -> Result<(), ApiError> {
    if body.keys().all(|key| allowed.contains(&key.as_str())) {
        Ok(())
    } else {
        Err(ApiError::UnexpectedField)
    }
}

fn required_string<'a>(
    body: &'a Map<String, Value>,
    field: &'static str,
) -> Result<&'a str, ApiError> {
    body.get(field)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or(ApiError::InvalidField(field))
}
