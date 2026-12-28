//! Origin parsing and comparison.
use echo_server::origin::{Origin, split_authority};
use proptest::prelude::*;

#[test]
fn default_ports_and_case_are_normalised() {
    assert_eq!(
        Origin::parse("https://EXAMPLE.org:443"),
        Origin::parse("HTTPS://example.org")
    );
    assert_ne!(
        Origin::parse("https://echo.test:444"),
        Origin::parse("https://echo.test")
    );
    assert_ne!(
        Origin::parse("http://echo.test"),
        Origin::parse("https://echo.test")
    );
    assert!(Origin::parse("http://[::1]:8443").is_some());
}

#[test]
fn non_origins_are_rejected() {
    for value in [
        "",
        "null",
        "example.org",
        "ftp://example.org",
        "https://",
        "https://example.org/",
        "https://example.org/path",
        "https://example.org?x=1",
        "https://example.org#x",
        "https://user@example.org",
        "https://user:pass@example.org",
        "https://example.org:0",
        "https://example.org:0443",
        "https://example.org:65536",
        "https://example.org\r\n",
        "https://example.org\n",
        "https://exa mple.org",
    ] {
        assert_eq!(Origin::parse(value), None, "{value:?}");
    }
}

/// Expected values were observed on the PHP 1.1.2 implementation.
#[test]
fn authorities_are_validated_like_php() {
    for valid in ["a.b", "a.b:80", "[::1]", "[::1]:1", "A.b", "a_b"] {
        assert!(split_authority(valid).is_some(), "{valid:?}");
    }
    for invalid in [
        "a.b:080",
        "a.b:",
        "a.b:0",
        "a.b:65536",
        "a@b",
        "a b",
        "",
        "evil.com?x=1",
        "evil.com#frag",
        "evil.com/path",
    ] {
        assert_eq!(split_authority(invalid), None, "{invalid:?}");
    }
}

proptest! {
    #[test]
    fn accepted_origins_never_contain_delimiters(value in "https?://\\PC{0,24}") {
        if Origin::parse(&value).is_some() {
            let (_, authority) = value.split_once("://").unwrap();
            prop_assert!(!authority.contains(['/', '?', '#', '@', '\\', ' ', '\r', '\n']));
        }
    }
}
