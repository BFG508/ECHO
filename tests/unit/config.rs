//! Configuration parsing.
use std::{path::PathBuf, time::Duration};

use echo_server::config::{Config, ConfigError};
use proptest::prelude::*;
use tracing::level_filters::LevelFilter;

fn load(vars: &[(&str, &str)]) -> Result<Config, ConfigError> {
    Config::from_lookup(|name| {
        vars.iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| (*value).to_owned())
    })
}

#[test]
fn defaults_match_the_documented_values() {
    let config = load(&[]).unwrap();
    assert_eq!(config.environment, "production");
    assert_eq!(config.database_path, PathBuf::from("var/echo.sqlite"));
    assert_eq!(config.bind_address.to_string(), "127.0.0.1:8080");
    assert_eq!((config.create_limit, config.reveal_limit), (20, 60));
    assert_eq!(config.rate_window_seconds, 60);
    assert_eq!(config.max_ciphertext_chars, 100_000);
    assert_eq!(config.max_body_bytes(), 108_192);
    assert_eq!(config.database_busy_timeout, Duration::from_secs(5));
    assert_eq!(config.max_connections, 256);
    assert_eq!(config.log_level, LevelFilter::INFO);
    assert!(!config.enable_hsts);
    assert!(config.allowed_origins.is_empty());
    assert!(config.uses_public_secret());
}

#[test]
fn blank_values_mean_unset() {
    let config = load(&[("ECHO_DSN", "  "), ("ECHO_RATE_LIMIT_SECRET", "")]).unwrap();
    assert_eq!(config.database_path, PathBuf::from("var/echo.sqlite"));
    assert!(config.uses_public_secret());
}

/// Expected values were observed on the PHP 1.1.2 implementation.
#[test]
fn integers_are_clamped_like_php() {
    for (raw, expected) in [
        ("5", 5),
        ("-5", 1),
        ("99999999999999999999999", 1_000),
        ("-99999999999999999999", 1),
        ("+7", 20),
        (" 30 ", 30),
        ("3.5", 20),
        ("", 20),
        ("abc", 20),
        ("0x10", 20),
    ] {
        let config = load(&[("ECHO_CREATE_LIMIT", raw)]).unwrap();
        assert_eq!(config.create_limit, expected, "{raw:?}");
    }
}

/// Expected values were observed on the PHP 1.1.2 implementation.
#[test]
fn booleans_are_parsed_like_php() {
    for raw in ["true", "TRUE", "1", "on", "yes", " yes "] {
        assert!(
            load(&[("ECHO_ENABLE_HSTS", raw)]).unwrap().enable_hsts,
            "{raw:?}"
        );
    }
    for raw in ["0", "false", "off", "no", "", "maybe", "2"] {
        assert!(
            !load(&[("ECHO_ENABLE_HSTS", raw)]).unwrap().enable_hsts,
            "{raw:?}"
        );
    }
}

#[test]
fn log_levels_fall_back_to_info() {
    for (raw, level) in [
        ("OFF", LevelFilter::OFF),
        ("error", LevelFilter::ERROR),
        ("info", LevelFilter::INFO),
        ("debug", LevelFilter::INFO),
    ] {
        assert_eq!(load(&[("ECHO_LOG_LEVEL", raw)]).unwrap().log_level, level);
    }
}

#[test]
fn origins_are_normalised() {
    let config = load(&[(
        "ECHO_ALLOWED_ORIGINS",
        "https://example.org/, https://EXAMPLE.org:443,,not an origin",
    )])
    .unwrap();
    assert_eq!(config.allowed_origins.len(), 1);
}

#[test]
fn unusable_locations_are_rejected() {
    for dsn in [
        "mysql:host=db",
        "sqlite:",
        "sqlite::memory:",
        "/var/lib/echo",
    ] {
        assert!(
            matches!(load(&[("ECHO_DSN", dsn)]), Err(ConfigError::Dsn)),
            "{dsn}"
        );
    }
    assert!(matches!(
        load(&[("ECHO_BIND_ADDR", "localhost")]),
        Err(ConfigError::BindAddress(_))
    ));
}

proptest! {
    #[test]
    fn limits_always_stay_in_range(raw in any::<String>()) {
        let config = load(&[
            ("ECHO_CREATE_LIMIT", &raw),
            ("ECHO_MAX_CIPHERTEXT_CHARS", &raw),
            ("ECHO_RATE_WINDOW_SECONDS", &raw),
        ]).unwrap();
        prop_assert!((1..=1_000).contains(&config.create_limit));
        prop_assert!((4_096..=1_000_000).contains(&config.max_ciphertext_chars));
        prop_assert!((10..=3_600).contains(&config.rate_window_seconds));
    }
}
