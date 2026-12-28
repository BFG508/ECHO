//! Origin parsing and comparison.

use axum::http::uri::Authority;

/// URL scheme of a request or browser origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scheme {
    /// Plain HTTP.
    Http,
    /// HTTP over TLS.
    Https,
}

impl Scheme {
    /// Parses a scheme name, ignoring ASCII case.
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "http" => Some(Self::Http),
            "https" => Some(Self::Https),
            _ => None,
        }
    }

    const fn default_port(self) -> u16 {
        match self {
            Self::Http => 80,
            Self::Https => 443,
        }
    }
}

/// A normalised `scheme://host:port` triple.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Origin {
    scheme: Scheme,
    host: String,
    port: u16,
}

impl Origin {
    /// Parses a serialised origin. Anything beyond scheme, host and port is rejected.
    pub fn parse(value: &str) -> Option<Self> {
        let (scheme, authority) = value.split_once("://")?;
        Self::from_parts(Scheme::parse(scheme)?, authority)
    }

    /// Combines a scheme with a `host[:port]` authority.
    pub fn from_parts(scheme: Scheme, authority: &str) -> Option<Self> {
        let (host, port) = split_authority(authority)?;
        Some(Self {
            scheme,
            host,
            port: port.unwrap_or(scheme.default_port()),
        })
    }
}

/// Splits `host[:port]` and lowercases the host.
///
/// The parts must reassemble to the input, which rejects user info, empty or padded
/// ports, and ports outside 1-65535.
pub fn split_authority(value: &str) -> Option<(String, Option<u16>)> {
    let authority: Authority = value.parse().ok()?;
    let host = authority.host();
    let port = authority.port_u16();
    let reassembled = port.map_or_else(|| host.to_owned(), |port| format!("{host}:{port}"));
    (!host.is_empty() && port != Some(0) && reassembled == value)
        .then(|| (host.to_ascii_lowercase(), port))
}
