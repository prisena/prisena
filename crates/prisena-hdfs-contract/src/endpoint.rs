use std::{fmt, net::IpAddr};

use crate::ValidationError;

/// The syntax of an explicit endpoint host, without performing resolution.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostKind {
    Dns,
    Ipv4,
    Ipv6,
}

/// An explicit TCP endpoint. Equality compares DNS names in ASCII lowercase
/// and numeric addresses by their address value; display spelling is retained.
#[derive(Clone, Debug)]
pub struct Endpoint {
    spelling: String,
    identity: HostIdentity,
    port: u16,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum HostIdentity {
    Dns(String),
    Ip(IpAddr),
}

impl Endpoint {
    pub fn new(host: &str, port: u16) -> Result<Self, ValidationError> {
        if host.is_empty() || host.len() > 255 || !host.is_ascii() || port == 0 {
            return Err(ValidationError::InvalidEndpoint);
        }
        let identity = match host.parse::<IpAddr>() {
            Ok(address) => HostIdentity::Ip(address),
            Err(_) if valid_dns(host) => HostIdentity::Dns(host.to_ascii_lowercase()),
            Err(_) => return Err(ValidationError::InvalidEndpoint),
        };
        Ok(Self {
            spelling: host.to_owned(),
            identity,
            port,
        })
    }

    pub fn host(&self) -> &str {
        &self.spelling
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn host_kind(&self) -> HostKind {
        match &self.identity {
            HostIdentity::Dns(_) => HostKind::Dns,
            HostIdentity::Ip(IpAddr::V4(_)) => HostKind::Ipv4,
            HostIdentity::Ip(IpAddr::V6(_)) => HostKind::Ipv6,
        }
    }

    pub fn ip_addr(&self) -> Option<IpAddr> {
        match self.identity {
            HostIdentity::Ip(address) => Some(address),
            HostIdentity::Dns(_) => None,
        }
    }
}

impl PartialEq for Endpoint {
    fn eq(&self, other: &Self) -> bool {
        self.port == other.port && self.identity == other.identity
    }
}

impl Eq for Endpoint {}

impl fmt::Display for Endpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host_kind() == HostKind::Ipv6 {
            write!(formatter, "[{}]:{}", self.host(), self.port())
        } else {
            write!(formatter, "{}:{}", self.host(), self.port())
        }
    }
}

fn valid_dns(host: &str) -> bool {
    let name = host.strip_suffix('.').unwrap_or(host);
    // RFC 1035 section 3.1 includes each label-length octet and the final
    // root label in the 255-byte encoded-name limit (text length plus two).
    if name.is_empty() || name.len() > 253 || ambiguous_numeric(name) {
        return false;
    }
    name.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && label.as_bytes()[0].is_ascii_alphanumeric()
            && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    })
}

/// Refuse nonstandard inet_aton-style decimal/octal/hex addresses rather than
/// relying on a later resolver's interpretation of an ostensibly DNS host.
fn ambiguous_numeric(host: &str) -> bool {
    host.split('.').all(|part| {
        if let Some(hex) = part.strip_prefix("0x").or_else(|| part.strip_prefix("0X")) {
            !hex.is_empty() && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
        } else {
            !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())
        }
    })
}
