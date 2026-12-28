//! Trusted proxies and client resolution.
use std::net::Ipv4Addr;

use axum::http::{HeaderMap, header};
use echo_server::{
    origin::Scheme,
    proxy::{Client, PeerAddr, TrustedProxies},
};
use proptest::prelude::*;

const RANGES: &str = "127.0.0.1, 10.0.0.0/8,2001:db8::/32,nonsense,1.2.3.4/33,1.2.3.4/+8,::/129";

fn trusted(address: &str) -> bool {
    TrustedProxies::parse(RANGES).contains(address.parse().unwrap())
}

fn resolve(peer: &str, extra: &[(&'static str, &str)]) -> Client {
    let mut headers = HeaderMap::new();
    headers.insert(header::HOST, "internal:8080".parse().unwrap());
    for (name, value) in extra {
        headers.append(*name, value.parse().unwrap());
    }
    Client::resolve(
        PeerAddr(peer.parse().unwrap()),
        &headers,
        &TrustedProxies::parse(RANGES),
    )
}

const FORWARDED: [(&str, &str); 3] = [
    ("x-forwarded-for", "198.51.100.250, 203.0.113.9"),
    ("x-forwarded-proto", "https"),
    ("x-forwarded-host", "Echo.example.org"),
];

#[test]
fn addresses_and_ranges_match() {
    for address in ["127.0.0.1", "10.42.0.7", "2001:db8::1234"] {
        assert!(trusted(address), "{address}");
    }
    for address in ["127.0.0.2", "11.42.0.7", "2001:db9::1", "::1", "1.2.3.4"] {
        assert!(!trusted(address), "{address}");
    }
    assert!(TrustedProxies::parse("0.0.0.0/0").contains("8.8.8.8".parse().unwrap()));
    assert!(!TrustedProxies::parse("0.0.0.0/0").contains("::1".parse().unwrap()));
    assert!(TrustedProxies::parse("::/0").contains("::1".parse().unwrap()));
}

#[test]
fn trusted_proxy_supplies_client_details() {
    let client = resolve("127.0.0.1", &FORWARDED);
    assert_eq!(client.ip.to_string(), "203.0.113.9");
    assert_eq!(client.scheme, Scheme::Https);
    assert_eq!(client.host, "echo.example.org");
    // An IPv4 peer on a dual-stack socket is still the same proxy.
    assert_eq!(resolve("::ffff:127.0.0.1", &FORWARDED), client);
}

#[test]
fn untrusted_peer_cannot_spoof_anything() {
    let client = resolve("198.51.100.7", &FORWARDED);
    assert_eq!(client.ip.to_string(), "198.51.100.7");
    assert_eq!(client.scheme, Scheme::Http);
    assert_eq!(client.host, "internal:8080");
}

#[test]
fn last_hop_wins_across_repeated_headers() {
    let client = resolve(
        "127.0.0.1",
        &[
            ("x-forwarded-for", "192.0.2.1"),
            ("x-forwarded-for", "192.0.2.2, 192.0.2.3"),
        ],
    );
    assert_eq!(client.ip.to_string(), "192.0.2.3");
}

#[test]
fn malformed_forwarded_values_are_ignored() {
    for host in ["evil.com?x=1", "evil.com#frag", "evil.com/path", "a@b", ""] {
        assert_eq!(
            resolve("127.0.0.1", &[("x-forwarded-host", host)]).host,
            "internal:8080"
        );
    }
    for value in ["", "unknown", "203.0.113.9,", "203.0.113.9:80"] {
        let client = resolve(
            "127.0.0.1",
            &[("x-forwarded-for", value), ("x-forwarded-proto", "ws")],
        );
        assert_eq!(client.ip.to_string(), "127.0.0.1");
        assert_eq!(client.scheme, Scheme::Http);
    }
    assert_eq!(
        resolve("127.0.0.1", &[("x-forwarded-host", "[::1]:8443")]).host,
        "[::1]:8443"
    );
}

proptest! {
    #[test]
    fn range_membership_matches_masking(network: u32, address: u32, prefix in 0u32..=32) {
        let mask = u32::MAX.checked_shl(32 - prefix).unwrap_or(0);
        let ranges = TrustedProxies::parse(&format!("{}/{prefix}", Ipv4Addr::from_bits(network)));
        prop_assert_eq!(
            ranges.contains(Ipv4Addr::from_bits(address).into()),
            network & mask == address & mask
        );
    }

    #[test]
    fn arbitrary_ranges_never_panic(value in any::<String>()) {
        TrustedProxies::parse(&value).contains(Ipv4Addr::LOCALHOST.into());
    }
}
