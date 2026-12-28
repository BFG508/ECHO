//! Environment configuration.

use std::{
    collections::HashSet,
    env,
    net::{AddrParseError, SocketAddr},
    path::PathBuf,
    time::Duration,
};

use thiserror::Error;
use tracing::level_filters::LevelFilter;

use crate::{origin::Origin, proxy::TrustedProxies};

const DEFAULT_DATABASE: &str = "var/echo.sqlite";
const DEFAULT_RATE_LIMIT_SECRET: &str =
    "echo-prototype-rate-limit-secret-change-me-before-public-deployment";
/// Values that ship in this repository and therefore offer no secrecy.
const PUBLIC_SECRETS: [&str; 3] = [
    DEFAULT_RATE_LIMIT_SECRET,
    "change-me-with-at-least-32-random-bytes",
    "prototype-only-change-this-rate-limit-secret-before-public-use",
];

/// A setting that prevents the application from starting.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// The DSN does not name a SQLite database file.
    #[error("ECHO_DSN must have the form sqlite:<path to a database file>")]
    Dsn,
    /// The listen address could not be parsed.
    #[error("ECHO_BIND_ADDR must be an IP address and port such as 127.0.0.1:8080")]
    BindAddress(#[from] AddrParseError),
}

/// Validated application settings.
///
/// `Debug` is deliberately not implemented because the value holds a secret.
pub struct Config {
    /// Deployment label. It is reported in the startup log and has no other effect.
    pub environment: String,
    /// SQLite database file.
    pub database_path: PathBuf,
    /// How long a connection waits for another writer.
    pub database_busy_timeout: Duration,
    /// Listen address.
    pub bind_address: SocketAddr,
    /// Directory that contains the built frontend.
    pub static_dir: PathBuf,
    /// Maximum number of simultaneously open client connections.
    pub max_connections: usize,
    /// Origins allowed in addition to the application's own.
    pub allowed_origins: HashSet<Origin>,
    /// Peers whose `X-Forwarded-*` headers are honoured.
    pub trusted_proxies: TrustedProxies,
    /// HMAC key that pseudonymises client addresses.
    pub rate_limit_secret: String,
    /// Creations allowed per client and window.
    pub create_limit: i64,
    /// Reveals allowed per client and window.
    pub reveal_limit: i64,
    /// Rate-limit window length in seconds.
    pub rate_window_seconds: i64,
    /// Longest accepted base64url ciphertext.
    pub max_ciphertext_chars: usize,
    /// Whether HTTPS responses carry `Strict-Transport-Security`.
    pub enable_hsts: bool,
    /// Most verbose level that is logged.
    pub log_level: LevelFilter,
}

impl Config {
    /// Reads the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| env::var(name).ok())
    }

    /// Builds a configuration from any variable source.
    ///
    /// Out-of-range numbers are clamped and malformed optional values fall back to
    /// their defaults, as in earlier releases. Settings that decide where data is
    /// stored or served are rejected instead.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let text = |name: &str| {
            lookup(name)
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let integer = |name: &str, default, min, max| {
            text(name)
                .and_then(|value| parse_integer(&value))
                .map_or(default, |value| value.clamp(min, max))
        };
        let size = |name: &str, default, min, max| {
            usize::try_from(integer(name, default, min, max)).unwrap_or(usize::MAX)
        };

        let database_path = match text("ECHO_DSN") {
            None => PathBuf::from(DEFAULT_DATABASE),
            Some(dsn) => dsn
                .strip_prefix("sqlite:")
                .filter(|path| !path.is_empty() && !path.starts_with(":memory:"))
                .map(PathBuf::from)
                .ok_or(ConfigError::Dsn)?,
        };
        let busy_timeout_ms = integer("ECHO_DB_BUSY_TIMEOUT_MS", 5_000, 100, 60_000);

        Ok(Self {
            environment: text("ECHO_APP_ENV").unwrap_or_else(|| "production".to_owned()),
            database_path,
            database_busy_timeout: Duration::from_millis(busy_timeout_ms.unsigned_abs()),
            bind_address: text("ECHO_BIND_ADDR")
                .as_deref()
                .unwrap_or("127.0.0.1:8080")
                .parse()?,
            static_dir: text("ECHO_STATIC_DIR")
                .map_or_else(|| PathBuf::from("app/dist"), PathBuf::from),
            max_connections: size("ECHO_MAX_CONNECTIONS", 256, 1, 10_000),
            allowed_origins: text("ECHO_ALLOWED_ORIGINS")
                .unwrap_or_default()
                .split(',')
                .filter_map(|origin| Origin::parse(origin.trim().trim_end_matches('/')))
                .collect(),
            trusted_proxies: TrustedProxies::parse(
                &text("ECHO_TRUSTED_PROXIES").unwrap_or_default(),
            ),
            rate_limit_secret: text("ECHO_RATE_LIMIT_SECRET")
                .unwrap_or_else(|| DEFAULT_RATE_LIMIT_SECRET.to_owned()),
            create_limit: integer("ECHO_CREATE_LIMIT", 20, 1, 1_000),
            reveal_limit: integer("ECHO_REVEAL_LIMIT", 60, 1, 5_000),
            rate_window_seconds: integer("ECHO_RATE_WINDOW_SECONDS", 60, 10, 3_600),
            max_ciphertext_chars: size("ECHO_MAX_CIPHERTEXT_CHARS", 100_000, 4_096, 1_000_000),
            enable_hsts: text("ECHO_ENABLE_HSTS").is_some_and(|value| {
                ["1", "true", "on", "yes"]
                    .iter()
                    .any(|accepted| value.eq_ignore_ascii_case(accepted))
            }),
            log_level: match text("ECHO_LOG_LEVEL")
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str()
            {
                "off" => LevelFilter::OFF,
                "error" => LevelFilter::ERROR,
                _ => LevelFilter::INFO,
            },
        })
    }

    /// Reports whether the rate-limit secret is one of the published placeholders.
    pub fn uses_public_secret(&self) -> bool {
        PUBLIC_SECRETS.contains(&self.rate_limit_secret.as_str())
    }

    /// Largest accepted request body: the ciphertext plus its JSON envelope.
    pub fn max_body_bytes(&self) -> usize {
        self.max_ciphertext_chars.saturating_add(8_192)
    }
}

/// Parses an optionally negative decimal integer, saturating when it is too large.
fn parse_integer(value: &str) -> Option<i64> {
    let digits = value.strip_prefix('-').unwrap_or(value);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(value.parse().unwrap_or(if value.starts_with('-') {
        i64::MIN
    } else {
        i64::MAX
    }))
}
