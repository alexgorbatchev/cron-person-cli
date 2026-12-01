//! Go httpproxy selection, isolated from Hyper's HTTP/TLS protocol machinery.
//! Adapted from Go's vendored x/net/http/httpproxy (LICENSE-GO).
use base64::Engine;
use http::{HeaderValue, Uri};
use std::net::IpAddr;

#[derive(Clone, Debug)]
pub(crate) struct Proxy {
    pub(crate) uri: Uri,
    pub(crate) scheme: String,
    pub(crate) credentials: Option<(Vec<u8>, Vec<u8>)>,
}
impl Proxy {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        let parse = |value: &str| {
            let iri = fluent_uri::IriRef::parse(value).ok()?;
            let scheme = iri.scheme()?.as_str().to_ascii_lowercase();
            let authority = iri.authority()?;
            if authority.host().is_empty() {
                return None;
            }
            let credentials = authority
                .userinfo()
                .map(|info| {
                    let (user, pass) = info.as_str().split_once(':').unwrap_or((info.as_str(), ""));
                    Some((unescape(user)?, unescape(pass)?))
                })
                .transpose_option()?;
            let host = authority.host();
            let host = idna::domain_to_ascii(host).unwrap_or_else(|_| host.into());
            let port = authority
                .port()
                .map(|p| p.as_str())
                .filter(|p| !p.is_empty())
                .unwrap_or(if scheme == "https" {
                    "443"
                } else if scheme.starts_with("socks5") {
                    "1080"
                } else {
                    "80"
                });
            let uri = format!(
                "{}://{host}:{port}/",
                if scheme == "https" { "https" } else { "http" }
            )
            .parse()
            .ok()?;
            Some(Self {
                uri,
                scheme,
                credentials,
            })
        };
        parse(value).or_else(|| parse(&format!("http://{value}")))
    }
    pub(crate) fn basic_auth(&self) -> Option<HeaderValue> {
        let (user, password) = self.credentials.as_ref()?;
        let bytes = [user.as_slice(), b":", password.as_slice()].concat();
        HeaderValue::from_str(&format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        ))
        .ok()
    }
}
// Option<Option<T>> with failure in the inner option, absence in the outer.
trait TransposeOption<T> {
    fn transpose_option(self) -> Option<Option<T>>;
}
impl<T> TransposeOption<T> for Option<Option<T>> {
    fn transpose_option(self) -> Option<Option<T>> {
        match self {
            None => Some(None),
            Some(x) => x.map(Some),
        }
    }
}
fn unescape(value: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut bytes = value.as_bytes().iter().copied();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let digit = |b: u8| (b as char).to_digit(16).map(|n| n as u8);
            out.push(digit(bytes.next()?)? * 16 + digit(bytes.next()?)?);
        } else {
            out.push(byte);
        }
    }
    Some(out)
}

#[derive(Clone, Default)]
pub(crate) struct Config {
    http: Option<Proxy>,
    https: Option<Proxy>,
    no: Vec<String>,
    cgi: bool,
}
impl Config {
    pub(crate) fn new(http: &str, https: &str, no: &str, cgi: bool) -> Self {
        Self {
            http: Proxy::parse(http),
            https: Proxy::parse(https),
            no: no
                .split(',')
                .map(|s| s.trim_matches(crate::compat::space).to_lowercase())
                .filter(|s| !s.is_empty())
                .collect(),
            cgi,
        }
    }
    pub(crate) fn environment() -> Self {
        let first = |upper, lower| {
            std::env::var(upper)
                .ok()
                .filter(|s| !s.is_empty())
                .or_else(|| std::env::var(lower).ok())
                .unwrap_or_default()
        };
        Self::new(
            &first("HTTP_PROXY", "http_proxy"),
            &first("HTTPS_PROXY", "https_proxy"),
            &first("NO_PROXY", "no_proxy"),
            std::env::var_os("REQUEST_METHOD").is_some_and(|s| !s.is_empty()),
        )
    }
    pub(crate) fn select(&self, uri: &Uri) -> Result<Option<&Proxy>, &'static str> {
        let proxy = match uri.scheme_str() {
            Some("https") => self.https.as_ref(),
            Some("http") => {
                // Go checks CGI before localhost/NO_PROXY bypass.
                if self.http.is_some() && self.cgi {
                    return Err(
                        "refusing to use HTTP_PROXY value in CGI environment; see golang.org/s/cgihttpproxy",
                    );
                }
                self.http.as_ref()
            }
            _ => None,
        };
        let Some(proxy) = proxy else {
            return Ok(None);
        };
        let host = uri.host().unwrap_or_default().trim_matches(['[', ']']);
        let ip = host.parse::<IpAddr>().ok();
        if host == "localhost" || ip.is_some_and(|ip| mapped(ip).is_loopback()) {
            return Ok(None);
        }
        let host = idna::domain_to_ascii(host)
            .unwrap_or_else(|_| host.into())
            .to_lowercase();
        let port = uri
            .port_u16()
            .unwrap_or(if uri.scheme_str() == Some("https") {
                443
            } else {
                80
            })
            .to_string();
        if self
            .no
            .iter()
            .any(|rule| matches_rule(rule, &host, &port, ip))
        {
            Ok(None)
        } else {
            Ok(Some(proxy))
        }
    }
}
fn split_port(rule: &str) -> (&str, Option<&str>) {
    if let Some(tail) = rule.strip_prefix('[')
        && let Some((host, port)) = tail.split_once("]:")
    {
        return (host, Some(port));
    }
    if rule.bytes().filter(|b| *b == b':').count() == 1
        && let Some(pair) = rule.split_once(':')
    {
        return (pair.0, Some(pair.1));
    }
    (rule, None)
}
fn mapped(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(ip) => ip.to_ipv4_mapped().map_or(IpAddr::V6(ip), IpAddr::V4),
        ip => ip,
    }
}
fn matches_rule(rule: &str, host: &str, port: &str, ip: Option<IpAddr>) -> bool {
    if rule == "*" {
        return true;
    }
    if let Some((network, prefix)) = rule.split_once('/')
        && let (Ok(network), Ok(prefix), Some(ip)) =
            (network.parse::<IpAddr>(), prefix.parse::<u32>(), ip)
    {
        // ParseCIDR masks the network before IPNet.Contains converts mapped
        // IPv6 addresses to IPv4. A /96 mapped network is an IPv4 /0; a /64
        // network loses the mapping prefix and remains an IPv6 network.
        let (network, prefix) = match network {
            IpAddr::V6(net) if prefix <= 128 => {
                let mask = if prefix == 0 {
                    0
                } else {
                    u128::MAX << (128 - prefix)
                };
                let net = std::net::Ipv6Addr::from(u128::from(net) & mask);
                if let Some(net) = net.to_ipv4_mapped() {
                    (IpAddr::V4(net), prefix.saturating_sub(96))
                } else {
                    (IpAddr::V6(net), prefix)
                }
            }
            net => (net, prefix),
        };
        return match (network, mapped(ip)) {
            (IpAddr::V4(net), IpAddr::V4(ip)) if prefix <= 32 => {
                prefix == 0 || (u32::from(net) ^ u32::from(ip)) >> (32 - prefix) == 0
            }
            (IpAddr::V6(net), IpAddr::V6(ip)) if prefix <= 128 => {
                prefix == 0 || (u128::from(net) ^ u128::from(ip)) >> (128 - prefix) == 0
            }
            _ => false,
        };
    }
    let (rule, required_port) = split_port(rule);
    if rule.is_empty() || required_port.is_some_and(|p| !p.is_empty() && p != port) {
        return false;
    }
    if let Ok(rule) = rule.parse::<IpAddr>() {
        return ip.is_some_and(|ip| mapped(ip) == mapped(rule));
    }
    if ip.is_some() {
        return false;
    }
    let rule = if rule.starts_with("*.") {
        &rule[1..]
    } else {
        rule
    };
    let rule = idna::domain_to_ascii(rule).unwrap_or_else(|_| rule.into());
    if rule.starts_with('.') {
        host.ends_with(&rule)
    } else {
        host == rule || host.ends_with(&format!(".{rule}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn go_bypass_boundaries_and_cgi_order() {
        for (rule, url, bypass) in [
            ("*.example.test", "http://example.test", false),
            (".example.test", "http://child.example.test", true),
            ("example.test:81", "http://example.test", false),
            ("example.test:80", "http://example.test", true),
            ("example.test:", "http://example.test", true),
            ("10.2.0.0/16", "http://10.2.3.4", true),
            ("::ffff:10.2.0.0/112", "http://10.2.3.4", true),
            ("::ffff:10.2.0.0/64", "http://10.2.3.4", false),
            ("[2001:db8::1]:80", "http://[2001:db8::1]", true),
        ] {
            assert_eq!(
                Config::new("proxy.test", "", rule, false)
                    .select(&url.parse().unwrap())
                    .unwrap()
                    .is_none(),
                bypass
            );
        }
        assert!(
            Config::new("proxy.test", "", "*", true)
                .select(&"http://localhost".parse().unwrap())
                .is_err()
        );
        let proxy = Proxy::parse("http://u%ff:p%ff@proxy.test").unwrap();
        assert_eq!(
            proxy.credentials,
            Some((b"u\xff".to_vec(), b"p\xff".to_vec()))
        );
    }

    #[test]
    fn malformed_credentials_and_idna_names_do_not_become_another_proxy() {
        for value in [
            "http://u%:pass@proxy.test",
            "http://u%xx:pass@proxy.test",
            "http://\u{200d}.test",
        ] {
            assert!(Proxy::parse(value).is_none(), "{value:?}");
        }
        assert!(!matches_rule("\u{200d}.test", "example.test", "80", None));
        assert!(!matches_rule(
            "10.0.0.0/33",
            "10.0.0.1",
            "80",
            Some("10.0.0.1".parse().unwrap())
        ));
        assert!(!matches_rule(
            "::/129",
            "2001:db8::1",
            "80",
            Some("2001:db8::1".parse().unwrap())
        ));
        let proxy = Proxy::parse("socks5h://u:p@proxy.test").unwrap();
        assert_eq!(proxy.uri.port_u16(), Some(1080));
        assert_eq!(proxy.basic_auth().unwrap(), "Basic dTpw");
    }
}
