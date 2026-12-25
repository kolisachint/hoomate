//! Pairing: where the host is and the token it wants, written as one line the person copies
//! from `hoomate pair` into an app: `hoomate://100.101.102.103:7466?token=…`.

use hoomate_protocol::DEFAULT_PORT;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pairing {
    /// `host:port`.
    pub addr: String,
    pub token: String,
    /// Another address of the same host, tried when `addr` doesn't answer. Not part of the line.
    pub also: Option<String>,
}

impl Pairing {
    /// The host is on the network the device is on, not reached over Tailscale or the internet. An
    /// iPhone asks the person before an app uses that.
    pub fn is_local(&self) -> bool {
        let host = self.addr.rsplit_once(':').map_or(&*self.addr, |(h, _)| h);
        if host.ends_with(".local") {
            return true;
        }
        host.parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_private() || ip.is_link_local())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairError {
    NotAPairingLine,
    NoToken,
    NoHost,
}

impl std::fmt::Display for PairError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            PairError::NotAPairingLine => {
                "that is not a pairing line: it starts with hoomate:// (run `hoomate pair` on the host)"
            }
            PairError::NoToken => "the pairing line has no token",
            PairError::NoHost => "the pairing line has no host",
        })
    }
}

impl std::error::Error for PairError {}

impl Pairing {
    /// Reads a pairing line. The port defaults to 7466.
    pub fn parse(line: &str) -> Result<Pairing, PairError> {
        let rest = line
            .trim()
            .strip_prefix("hoomate://")
            .ok_or(PairError::NotAPairingLine)?;
        let (hostport, query) = rest.split_once('?').unwrap_or((rest, ""));
        let hostport = hostport.trim_end_matches('/');
        if hostport.is_empty() {
            return Err(PairError::NoHost);
        }
        let token = query
            .split('&')
            .find_map(|kv| kv.strip_prefix("token="))
            .filter(|t| !t.is_empty())
            .ok_or(PairError::NoToken)?;
        let has_port = match hostport.rsplit_once(':') {
            // An IPv6 address in brackets has colons of its own.
            Some((h, p)) => {
                !h.ends_with(':')
                    && p.chars().all(|c| c.is_ascii_digit())
                    && !p.is_empty()
                    && (!h.contains(':') || h.ends_with(']'))
            }
            None => false,
        };
        let addr = if has_port {
            hostport.to_string()
        } else {
            format!("{hostport}:{DEFAULT_PORT}")
        };
        Ok(Pairing {
            addr,
            token: token.to_string(),
            also: None,
        })
    }

    /// The line `parse` reads.
    pub fn to_line(&self) -> String {
        format!("hoomate://{}?token={}", self.addr, self.token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_address_of_the_same_network_is_local() {
        let local = |addr: &str| {
            Pairing::parse(&format!("hoomate://{addr}:7466?token=t"))
                .unwrap()
                .is_local()
        };
        assert!(local("192.168.1.4") && local("10.0.0.2") && local("mac.local"));
        // Tailscale, and a name anywhere.
        assert!(!local("100.101.102.103") && !local("mac.tail1234.ts.net") && !local("127.0.0.1"));
    }

    #[test]
    fn parses_and_prints() {
        let p = Pairing::parse(" hoomate://100.1.2.3:9000/?token=abc ").unwrap();
        assert_eq!(p.addr, "100.1.2.3:9000");
        assert_eq!(p.token, "abc");
        assert_eq!(Pairing::parse(&p.to_line()).unwrap(), p);
    }

    #[test]
    fn default_port_and_ipv6() {
        assert_eq!(
            Pairing::parse("hoomate://mac.tail1234.ts.net?token=x")
                .unwrap()
                .addr,
            "mac.tail1234.ts.net:7466"
        );
        assert_eq!(
            Pairing::parse("hoomate://[fd7a::1]:7000?token=x")
                .unwrap()
                .addr,
            "[fd7a::1]:7000"
        );
        assert_eq!(
            Pairing::parse("hoomate://[fd7a::1]?token=x").unwrap().addr,
            "[fd7a::1]:7466"
        );
    }

    #[test]
    fn errors() {
        assert_eq!(
            Pairing::parse("http://x?token=a"),
            Err(PairError::NotAPairingLine)
        );
        assert_eq!(Pairing::parse("hoomate://x"), Err(PairError::NoToken));
        assert_eq!(Pairing::parse("hoomate://?token=a"), Err(PairError::NoHost));
    }
}
