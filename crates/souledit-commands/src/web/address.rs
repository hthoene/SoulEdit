//! Web addresses, whose servers may be asked, and which networks are open to everybody.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use soulkit::config::{Rule, Text, Value};
use soulkit::message::Message;

/// The characters of an address at most.
const MOST: usize = 2_000;
/// The port when none is named.
const PORT: u16 = 443;
/// What every address begins with.
const SCHEME: &str = "https://";

/// An address with `https`, a host name and nothing that could mean something else: no user, no
/// number in place of the name.
#[derive(Clone, PartialEq, Eq)]
pub struct Address {
    host: String,
    port: u16,
    /// With what is asked for behind `?`.
    path: String,
}

impl Address {
    /// Whether a text is meant as an address and not as the name of a file, in which `:` cannot be.
    pub fn is_meant(text: &str) -> bool {
        text.contains("://")
    }

    /// Reads an address, or says what is wrong with it.
    pub fn parse(text: &str) -> Result<Self, Message> {
        if text.len() > MOST {
            return Err(Message::new("web.address.long").arg(MOST));
        }
        let scheme = text.get(..SCHEME.len());
        if !scheme.is_some_and(|scheme| scheme.eq_ignore_ascii_case(SCHEME)) {
            return Err(Message::new("web.address.not-https"));
        }
        // Nothing that some program reads as the end of the host, and nothing that ends a line.
        let is_odd = |c: &char| !c.is_ascii_graphic() || "\\\"<>^`{|}".contains(*c);
        if let Some(odd) = text.chars().find(is_odd) {
            return Err(Message::new("web.address.odd").arg(odd.escape_debug().to_string()));
        }
        let rest = &text[SCHEME.len()..];
        let rest = rest.split('#').next().unwrap_or_default();
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (server, path) = rest.split_at(end);
        if server.contains('@') {
            return Err(Message::new("web.address.user"));
        }
        let (host, port) = host_and_port(server).ok_or_else(|| Message::new("web.address.host"))?;
        let path = match path.strip_prefix('?') {
            _ if path.is_empty() => "/".to_owned(),
            Some(_) => format!("/{path}"),
            None => path.to_owned(),
        };
        Ok(Self { host, port, path })
    }

    /// The name of the server, in lower case.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The last part of the path, to call the file by.
    pub fn file_name(&self) -> &str {
        let path = self.path.split('?').next().unwrap_or_default();
        let name = path.rsplit('/').find(|part| !part.is_empty());
        name.unwrap_or(&self.host)
    }

    /// Where an answer leads to that names another place. `None` if that is no address we take, or
    /// one of another server.
    pub fn redirected(&self, to: &str) -> Option<Self> {
        let (path, _) = self.path.split_once('?').unwrap_or((&self.path, ""));
        let server = format!("{SCHEME}{}:{}", self.host, self.port);
        let whole = if Self::is_meant(to.split(['?', '#']).next().unwrap_or_default()) {
            to.to_owned()
        } else if to.starts_with("//") {
            format!("https:{to}")
        } else if to.starts_with('/') {
            format!("{server}{to}")
        } else if to.starts_with('?') {
            format!("{server}{path}{to}")
        } else {
            let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
            format!("{server}{folder}/{to}")
        };
        let there = Self::parse(&whole).ok()?;
        (there.host == self.host && there.port == self.port).then_some(there)
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{SCHEME}{}", self.host)?;
        if self.port != PORT {
            write!(f, ":{}", self.port)?;
        }
        f.write_str(&self.path)
    }
}

/// Without the path, which may hold a secret of the operator.
impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{SCHEME}{}:{}/…", self.host, self.port)
    }
}

/// `name` or `name:port`, the name in lower case.
fn host_and_port(text: &str) -> Option<(String, u16)> {
    let (host, port) = match text.split_once(':') {
        Some((host, port)) => {
            let is_number = !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
            let port = port.parse().ok().filter(|&port| is_number && port > 0);
            (host, port?)
        }
        None => (text, PORT),
    };
    let host = host.to_ascii_lowercase();
    is_host(&host).then_some((host, port))
}

/// Whether a text is the full name of a server. Numbers such as `127.1` and `0x7f000001`, which
/// some systems read as an address, end in a part that begins with a digit; no name does.
fn is_host(name: &str) -> bool {
    let is_part = |part: &str| {
        let is_known = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        (1..=63).contains(&part.len())
            && part.bytes().all(is_known)
            && !part.starts_with('-')
            && !part.ends_with('-')
    };
    let last = name.rsplit('.').next().unwrap_or_default();
    name.len() <= 253
        && name.contains('.')
        && name.split('.').all(is_part)
        && last.starts_with(|c: char| c.is_ascii_lowercase())
}

/// Servers that may be asked: one name, or with `*.` in front all names below it, and one port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllowedHost {
    name: String,
    port: u16,
    /// Whether it means the names below this one instead of the name itself.
    is_above: bool,
}

impl AllowedHost {
    /// Reads `example.com`, `*.example.com` or `example.com:8443`.
    pub fn parse(text: &str) -> Option<Self> {
        let below = text.strip_prefix("*.");
        let (name, port) = host_and_port(below.unwrap_or(text))?;
        Some(Self {
            name,
            port,
            is_above: below.is_some(),
        })
    }

    /// Whether it means the server of an address.
    pub fn covers(&self, address: &Address) -> bool {
        let is_it = if self.is_above {
            let below = address.host.strip_suffix(&self.name);
            below.is_some_and(|below| below.len() > 1 && below.ends_with('.'))
        } else {
            address.host == self.name
        };
        is_it && address.port == self.port
    }
}

/// A [`AllowedHost`] in the settings.
#[derive(Clone, Copy, Debug)]
pub struct HostRule;

impl Rule for HostRule {
    type Value = AllowedHost;

    fn read(&self, value: &Value<'_>) -> Result<AllowedHost, Message> {
        let host = value.as_str().and_then(AllowedHost::parse);
        host.ok_or_else(|| Message::new("web.config.not-host"))
    }

    fn write(&self, host: &AllowedHost) -> String {
        let below = if host.is_above { "*." } else { "" };
        let port = match host.port {
            PORT => String::new(),
            port => format!(":{port}"),
        };
        Text.write(&format!("{below}{}{port}", host.name))
    }
}

/// An [`Address`] in the settings.
#[derive(Clone, Copy, Debug)]
pub struct AddressRule;

impl Rule for AddressRule {
    type Value = Address;

    fn read(&self, value: &Value<'_>) -> Result<Address, Message> {
        Address::parse(value.as_str().unwrap_or_default())
    }

    fn write(&self, address: &Address) -> String {
        Text.write(&address.to_string())
    }
}

/// Whether an address lies in the part of the internet that is open to everybody. Everything set
/// apart for something else is not: private, local, shared and multicast networks, those for tests,
/// examples and the future, and ways to write IPv4 as IPv6 around such a place.
pub fn is_public(at: IpAddr) -> bool {
    match at {
        IpAddr::V4(at) => is_public_v4(at),
        IpAddr::V6(at) => is_public_v6(at),
    }
}

fn is_public_v4(at: Ipv4Addr) -> bool {
    let is_within = |net: [u8; 4], bits: u32| {
        (u32::from(at) ^ u32::from(Ipv4Addr::from(net))) >> (32 - bits) == 0
    };
    // The registry of special-purpose addresses of the IANA.
    let set_apart = [
        ([0, 0, 0, 0], 8),
        ([10, 0, 0, 0], 8),
        ([100, 64, 0, 0], 10),
        ([127, 0, 0, 0], 8),
        ([169, 254, 0, 0], 16),
        ([172, 16, 0, 0], 12),
        ([192, 0, 0, 0], 24),
        ([192, 0, 2, 0], 24),
        ([192, 88, 99, 0], 24),
        ([192, 168, 0, 0], 16),
        ([198, 18, 0, 0], 15),
        ([198, 51, 100, 0], 24),
        ([203, 0, 113, 0], 24),
        // Multicast, reserved and broadcast.
        ([224, 0, 0, 0], 3),
    ];
    !set_apart
        .into_iter()
        .any(|(net, bits)| is_within(net, bits))
}

fn is_public_v6(at: Ipv6Addr) -> bool {
    let bits = u128::from(at);
    let is_within = |net: [u16; 8], length: u32| {
        (bits ^ u128::from(Ipv6Addr::from(net))) >> (128 - length) == 0
    };
    // IPv4 as it is, and as networks without IPv4 reach it.
    let holds_v4 = is_within([0, 0, 0, 0, 0, 0xffff, 0, 0], 96)
        || is_within([0x64, 0xff9b, 0, 0, 0, 0, 0, 0], 96);
    if holds_v4 {
        let [.., a, b, c, d] = at.octets();
        return is_public_v4(Ipv4Addr::new(a, b, c, d));
    }
    // Only this eighth is given out for the internet.
    let is_given_out = is_within([0x2000, 0, 0, 0, 0, 0, 0, 0], 3);
    let set_apart = [
        // Protocols, among them Teredo, which holds an IPv4 address.
        ([0x2001, 0, 0, 0, 0, 0, 0, 0], 23),
        ([0x2001, 0xdb8, 0, 0, 0, 0, 0, 0], 32),
        // 6to4, which holds one too.
        ([0x2002, 0, 0, 0, 0, 0, 0, 0], 16),
        ([0x3fff, 0, 0, 0, 0, 0, 0, 0], 20),
    ];
    is_given_out
        && !set_apart
            .into_iter()
            .any(|(net, length)| is_within(net, length))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Option<String> {
        Address::parse(text).ok().map(|address| address.to_string())
    }

    #[test]
    fn addresses_have_a_name_and_nothing_hidden() {
        for (typed, meant) in [
            ("https://example.com", "https://example.com/"),
            ("HTTPS://Example.COM/A.schem", "https://example.com/A.schem"),
            (
                "https://a.example.com?id=1#x",
                "https://a.example.com/?id=1",
            ),
            ("https://example.com:443/a", "https://example.com/a"),
            (
                "https://example.com:8443/a?b=/@",
                "https://example.com:8443/a?b=/@",
            ),
        ] {
            assert_eq!(read(typed).as_deref(), Some(meant));
        }
        for bad in [
            "http://example.com/a",
            "ftp://example.com/a",
            "file:///etc/passwd",
            "https://",
            "https:///a",
            "https://localhost/a",
            "https://127.0.0.1/a",
            "https://127.1/a",
            "https://2130706433/a",
            "https://0x7f.0.0.0x1/a",
            "https://[::1]/a",
            "https://[::ffff:127.0.0.1]/a",
            "https://user@example.com/a",
            "https://example.com@127.0.0.1/a",
            "https://example.com:pass@other.com/a",
            "https://example.com\\@other.com/a",
            "https://example.com:0/a",
            "https://example.com:/a",
            "https://example.com:+443/a",
            "https://example.com:70000/a",
            "https://example.com./a",
            "https://.example.com/a",
            "https://-a.example.com/a",
            "https://exämple.com/a",
            "https://example.com/a b",
            "https://example.com/a\r\nHost: b",
        ] {
            assert_eq!(read(bad), None, "{bad}");
        }
        assert_eq!(
            read(&format!("https://example.com/{}", "a".repeat(MOST))),
            None
        );
    }

    #[test]
    fn a_host_means_itself_or_only_those_below() {
        let covers = |host: &str, address: &str| {
            let address = Address::parse(address).unwrap();
            AllowedHost::parse(host).unwrap().covers(&address)
        };
        assert!(covers("Example.com", "https://example.com/a"));
        assert!(!covers("example.com", "https://a.example.com/a"));
        assert!(!covers("example.com", "https://badexample.com/a"));
        assert!(!covers("example.com", "https://example.com.bad.org/a"));
        assert!(!covers("example.com", "https://example.com:8443/a"));
        assert!(covers("example.com:8443", "https://example.com:8443/a"));
        assert!(!covers("example.com:8443", "https://example.com/a"));
        assert!(covers("*.example.com", "https://a.b.example.com/a"));
        assert!(!covers("*.example.com", "https://example.com/a"));
        assert!(!covers("*.example.com", "https://badexample.com/a"));
        for bad in [
            "*",
            "*.com",
            "localhost",
            "10.0.0.1",
            "https://a.b",
            "a.b/c",
            "a.*.b",
            "",
        ] {
            assert_eq!(AllowedHost::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_redirect_stays_on_the_server() {
        let from = Address::parse("https://example.com/a/b?c").unwrap();
        let to = |to: &str| from.redirected(to).map(|there| there.to_string());
        for (named, there) in [
            ("/x", "https://example.com/x"),
            (
                "x?u=https://b.org",
                "https://example.com/a/x?u=https://b.org",
            ),
            ("?x", "https://example.com/a/b?x"),
            ("//example.com/x", "https://example.com/x"),
            ("https://EXAMPLE.com/x", "https://example.com/x"),
        ] {
            assert_eq!(to(named).as_deref(), Some(there));
        }
        for bad in [
            "http://example.com/x",
            "https://a.example.com/x",
            "https://example.com:8443/x",
            "//127.0.0.1/x",
            "https://example.com@127.0.0.1/",
        ] {
            assert_eq!(to(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_the_open_internet_is_public() {
        for open in [
            "1.1.1.1",
            "93.184.215.14",
            "100.63.255.255",
            "100.128.0.1",
            "172.15.0.1",
            "172.32.0.1",
            "223.255.255.255",
            "2606:4700::1111",
            "2001:4860:4860::8888",
            "64:ff9b::1.1.1.1",
            "::ffff:1.1.1.1",
        ] {
            assert!(is_public(open.parse().unwrap()), "{open}");
        }
        for shut in [
            "0.0.0.0",
            "0.1.2.3",
            "10.0.0.1",
            "100.64.0.1",
            "127.0.0.1",
            "127.255.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.8",
            "192.0.2.1",
            "192.88.99.1",
            "192.168.1.1",
            "198.19.0.1",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::127.0.0.1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:0:127.0.0.1",
            "64:ff9b::10.0.0.1",
            "64:ff9b:1::1",
            "100::1",
            "2001::1",
            "2001:db8::1",
            "2002:7f00:1::",
            "3fff::1",
            "fc00::1",
            "fd12::1",
            "fe80::1",
            "fec0::1",
            "ff02::1",
        ] {
            assert!(!is_public(shut.parse().unwrap()), "{shut}");
        }
    }
}
