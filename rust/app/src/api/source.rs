use axum::{
    extract::{ConnectInfo, FromRequestParts},
    http::{HeaderMap, request::Parts},
};
use std::{
    convert::Infallible,
    net::{IpAddr, SocketAddr},
    sync::LazyLock,
};

pub(super) struct SourceIp(pub IpAddr);

struct Prefix {
    address: IpAddr,
    bits: u32,
}

impl Prefix {
    fn parse(input: &str) -> Option<Self> {
        let (address, size) = input
            .split_once('/')
            .map_or((input, None), |(ip, size)| (ip, Some(size)));
        let address = address.parse::<IpAddr>().ok()?.to_canonical();
        let max = if address.is_ipv4() { 32 } else { 128 };
        let bits = match size {
            Some(size) => size.parse::<u32>().ok().filter(|bits| *bits <= max)?,
            None => max,
        };
        Some(Self { address, bits })
    }

    fn contains(&self, ip: IpAddr) -> bool {
        match (self.address, ip) {
            (IpAddr::V4(base), IpAddr::V4(ip)) => {
                (base.to_bits() ^ ip.to_bits()).leading_zeros() >= self.bits
            }
            (IpAddr::V6(base), IpAddr::V6(ip)) => {
                (base.to_bits() ^ ip.to_bits()).leading_zeros() >= self.bits
            }
            _ => false,
        }
    }
}

static PROXIES: LazyLock<Vec<Prefix>> = LazyLock::new(|| {
    std::env::var("MINGHUB_TRUSTED_PROXIES")
        .unwrap_or_default()
        .split([',', ' '])
        .filter_map(|value| Prefix::parse(value.trim()))
        .collect()
});

fn client_ip(peer: IpAddr, headers: &HeaderMap, proxies: &[Prefix]) -> IpAddr {
    let trusted = |ip| proxies.iter().any(|prefix| prefix.contains(ip));
    if !trusted(peer) {
        return peer;
    }
    // The socket peer is the authority. Peel off only hops in the configured
    // proxy set, from the right, so a client-supplied prefix cannot choose its IP.
    let values: Vec<_> = headers.get_all("x-forwarded-for").iter().take(17).collect();
    if values.len() > 16 || values.iter().map(|line| line.len()).sum::<usize>() > 4096 {
        return peer;
    }
    for line in values.into_iter().rev() {
        let Ok(line) = line.to_str() else { return peer };
        for hop in line.rsplit(',') {
            let Ok(ip) = hop.trim().parse::<IpAddr>() else {
                return peer;
            };
            let ip = ip.to_canonical();
            if !trusted(ip) {
                return ip;
            }
        }
    }
    peer
}

impl<S: Sync> FromRequestParts<S> for SourceIp {
    type Rejection = Infallible;
    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let source = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(addr)| client_ip(addr.ip().to_canonical(), &parts.headers, &PROXIES))
            .unwrap_or(IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
        Ok(Self(source))
    }
}

#[test]
fn forwarded_sources_only_come_from_trusted_proxy_chain() {
    let ip = |value: &str| value.parse::<IpAddr>().unwrap();
    let proxies = [
        Prefix::parse("10.21.0.0/24").unwrap(),
        Prefix::parse("::1").unwrap(),
    ];
    let mut headers = HeaderMap::new();
    headers.append(
        "x-forwarded-for",
        "192.0.2.99, 198.51.100.5".parse().unwrap(),
    );
    headers.append("x-forwarded-for", "10.21.0.2".parse().unwrap());
    assert_eq!(
        client_ip(ip("198.51.100.80"), &headers, &proxies),
        ip("198.51.100.80")
    );
    assert_eq!(
        client_ip(ip("10.21.0.3"), &headers, &proxies),
        ip("198.51.100.5")
    );
    assert_eq!(client_ip(ip("::1"), &headers, &proxies), ip("198.51.100.5"));
    headers.append("x-forwarded-for", "unknown".parse().unwrap());
    assert_eq!(
        client_ip(ip("10.21.0.3"), &headers, &proxies),
        ip("10.21.0.3")
    );
}
