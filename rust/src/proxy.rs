//! Client identity and trusted reverse proxies.

use std::net::{IpAddr, Ipv4Addr};

use axum::http::{HeaderMap, header};

use crate::origin::{Origin, Scheme, split_authority};

/// Address of the directly connected peer, attached to each request by the server.
#[derive(Clone, Copy, Debug)]
pub struct PeerAddr(pub IpAddr);

impl Default for PeerAddr {
    fn default() -> Self {
        Self(Ipv4Addr::UNSPECIFIED.into())
    }
}

/// Networks whose forwarding headers are believed.
#[derive(Clone, Debug, Default)]
pub struct TrustedProxies(Vec<Network>);

#[derive(Clone, Copy, Debug)]
struct Network {
    address: IpAddr,
    prefix: u32,
}

impl TrustedProxies {
    /// Parses comma-separated addresses and CIDR ranges.
    ///
    /// Malformed entries are dropped, which withholds trust rather than granting it.
    pub fn parse(value: &str) -> Self {
        Self(
            value
                .split(',')
                .filter_map(|entry| Network::parse(entry.trim()))
                .collect(),
        )
    }

    /// Reports whether an address belongs to a trusted network.
    pub fn contains(&self, address: IpAddr) -> bool {
        self.0.iter().any(|network| network.contains(address))
    }
}

impl Network {
    fn parse(value: &str) -> Option<Self> {
        let (address, prefix) = match value.split_once('/') {
            Some((address, prefix)) => (address, Some(prefix)),
            None => (value, None),
        };
        let address: IpAddr = address.parse().ok()?;
        let bits = if address.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix {
            None => bits,
            Some(digits) if digits.bytes().all(|byte| byte.is_ascii_digit()) => {
                digits.parse().ok()?
            }
            Some(_) => return None,
        };
        (prefix <= bits).then_some(Self { address, prefix })
    }

    fn contains(self, address: IpAddr) -> bool {
        // A zero-length prefix shifts by the full width, which `checked_shr` maps to
        // `None`: every address of the family matches.
        match (self.address, address) {
            (IpAddr::V4(network), IpAddr::V4(address)) => (network.to_bits() ^ address.to_bits())
                .checked_shr(32 - self.prefix)
                .is_none_or(|difference| difference == 0),
            (IpAddr::V6(network), IpAddr::V6(address)) => (network.to_bits() ^ address.to_bits())
                .checked_shr(128 - self.prefix)
                .is_none_or(|difference| difference == 0),
            _ => false,
        }
    }
}

/// How the application sees the client after proxy resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Client {
    /// Address used for rate limiting.
    pub ip: IpAddr,
    /// Scheme of the public URL.
    pub scheme: Scheme,
    /// Host and optional port of the public URL.
    pub host: String,
}

impl Client {
    /// Resolves the client, using `X-Forwarded-*` only when the peer is trusted.
    pub fn resolve(peer: PeerAddr, headers: &HeaderMap, proxies: &TrustedProxies) -> Self {
        let peer = peer.0.to_canonical();
        let mut client = Self {
            ip: peer,
            scheme: Scheme::Http,
            host: headers
                .get(header::HOST)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("localhost")
                .trim()
                .to_ascii_lowercase(),
        };
        if !proxies.contains(peer) {
            return client;
        }

        if let Some(scheme) = first(headers, "x-forwarded-proto").and_then(Scheme::parse) {
            client.scheme = scheme;
        }
        if let Some(host) = first(headers, "x-forwarded-host")
            && split_authority(host).is_some()
        {
            client.host = host.to_ascii_lowercase();
        }
        // Only the last hop was written by the trusted proxy; earlier entries are
        // supplied by the client.
        if let Some(ip) = last(headers, "x-forwarded-for").and_then(|value| value.parse().ok()) {
            client.ip = IpAddr::to_canonical(&ip);
        }
        client
    }

    /// The application's own origin as seen by the browser.
    pub fn origin(&self) -> Option<Origin> {
        Origin::from_parts(self.scheme, &self.host)
    }
}

fn first<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let value = headers.get(name)?.to_str().ok()?;
    value.split(',').next().map(str::trim)
}

fn last<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let value = headers.get_all(name).iter().next_back()?.to_str().ok()?;
    value.rsplit(',').next().map(str::trim)
}
