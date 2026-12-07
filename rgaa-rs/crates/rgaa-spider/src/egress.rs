use spider::client::dns::{Addrs, Name, Resolve, Resolving};
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

/// Resolves only public destinations. The returned addresses are the ones reqwest connects to,
/// so a later DNS answer cannot rebind the request to a private host.
pub struct PublicResolver;

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            if forbidden_domain(&host) {
                return Err(
                    io::Error::new(io::ErrorKind::PermissionDenied, "forbidden host").into(),
                );
            }
            let addresses = tokio::net::lookup_host((host.as_str(), 0)).await?;
            let allowed = public_addresses(addresses)?;
            Ok(Box::new(allowed.into_iter()) as Addrs)
        })
    }
}

fn public_addresses(addresses: impl Iterator<Item = SocketAddr>) -> io::Result<Vec<SocketAddr>> {
    let mut public = Vec::new();
    for address in addresses {
        if is_forbidden_ip(address.ip()) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "forbidden address",
            ));
        }
        public.push(address);
    }
    if public.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "host has no addresses",
        ));
    }
    Ok(public)
}

pub fn forbidden_domain(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    let host = host.trim_end_matches('.');
    host.is_empty()
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host == "metadata"
        || host.starts_with("metadata.")
}

pub fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => forbidden_v4(ip),
        IpAddr::V6(ip) => {
            if ip.is_unspecified()
                || ip.is_loopback()
                || ip.is_multicast()
                || ip.segments()[0] & 0xfe00 == 0xfc00
                || ip.segments()[0] & 0xffc0 == 0xfe80
                || ip.segments()[0] & 0xffc0 == 0xfec0
            {
                return true;
            }
            if let Some(mapped) = ip.to_ipv4_mapped() {
                return forbidden_v4(mapped);
            }
            let segments = ip.segments();
            segments[0] == 0x2002 || (segments[0] == 0x0064 && segments[1] == 0xff9b)
        }
    }
}

fn forbidden_v4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast()
        || octets[0] == 100 && (0x40..=0x7f).contains(&octets[1])
        || octets[0] == 198 && (octets[1] == 18 || octets[1] == 19)
        || octets[0] == 192 && octets[1] == 0 && octets[2] == 0
        || octets[0] == 192 && octets[1] == 0 && octets[2] == 2
        || octets[0] >= 240
}

/// `false` si l'URL n'est pas HTTP(S), porte des identifiants ou vise une destination interdite.
/// Ne résout pas les noms : à compléter par [`PublicResolver`].
pub fn public_http_url(raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return false;
    }
    match url.host() {
        Some(url::Host::Ipv4(ip)) => !is_forbidden_ip(IpAddr::V4(ip)),
        Some(url::Host::Ipv6(ip)) => !is_forbidden_ip(IpAddr::V6(ip)),
        Some(url::Host::Domain(host)) => !forbidden_domain(host),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_private_and_special_destinations() {
        assert!(!public_http_url("http://127.0.0.1/"));
        assert!(!public_http_url("http://[::1]/"));
        assert!(!public_http_url("http://metadata.google.internal/"));
        assert!(public_http_url("https://example.com/"));
    }

    #[test]
    fn blocks_embedded_private_ipv4_addresses() {
        assert!(is_forbidden_ip("::ffff:127.0.0.1".parse().unwrap()));
        assert!(is_forbidden_ip("2002:7f00:1::".parse().unwrap()));
        assert!(is_forbidden_ip("64:ff9b::7f00:1".parse().unwrap()));
        assert!(is_forbidden_ip("fec0::1".parse().unwrap()));
        assert!(!is_forbidden_ip("2606:4700:4700::1111".parse().unwrap()));
    }

    #[test]
    fn rejects_a_mixed_public_and_private_dns_answer() {
        let addresses = ["93.184.216.34:0", "10.0.0.1:0"].map(|address| address.parse().unwrap());
        assert_eq!(
            public_addresses(addresses.into_iter()).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }
}
