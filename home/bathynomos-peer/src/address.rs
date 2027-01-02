//! Which addresses a device speaks to: those of the network of the home, and the ranges that
//! its owner names.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

use if_addrs::IfAddr;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// The length of the prefix of a local IPv6 network. The address of a tunnel can come with a
/// shorter one, such as 16 for 6to4, which covers machines all over the Internet.
const LOCAL_PREFIX: u8 = 64;

/// Whether a device at `address` is in the home: a private or a link-local address, or one
/// of the prefix that an interface of this machine has, since every device of a home with
/// IPv6 has a public address. Those of `allowed` count as such.
pub(crate) fn is_of_the_home(address: IpAddr, allowed: &[Network]) -> bool {
    // A socket for both versions of IP shows an IPv4 address inside an IPv6 one.
    let address = address.to_canonical();
    let is_local = match address {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || v4.is_loopback(),
        IpAddr::V6(v6) => v6.is_unique_local() || v6.is_unicast_link_local() || v6.is_loopback(),
    };
    is_local
        || allowed.iter().any(|network| network.contains(address))
        || address.is_ipv6() && own_networks().any(|network| network.contains(address))
}

/// The IPv6 networks that this machine is in at this moment: a router gives another prefix
/// from time to time.
fn own_networks() -> impl Iterator<Item = Network> {
    let interfaces = if_addrs::get_if_addrs().unwrap_or_else(|error| {
        tracing::warn!(%error, "cannot read the addresses of this machine");
        Vec::new()
    });
    interfaces
        .into_iter()
        .filter_map(|interface| match interface.addr {
            IfAddr::V6(own) => own_network(own.ip, own.prefixlen),
            IfAddr::V4(_) => None,
        })
}

/// The network of an interface; `None` without a prefix.
fn own_network(address: Ipv6Addr, prefix: u8) -> Option<Network> {
    (1..=128)
        .contains(&prefix)
        .then(|| Network::around(address.into(), prefix.max(LOCAL_PREFIX)))
}

/// A range of addresses, written as `10.8.0.0/24`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Network {
    address: IpAddr,
    prefix: u8,
}

/// Why a text is not a range of addresses.
#[derive(PartialEq, Eq, Debug, thiserror::Error)]
pub enum InvalidNetwork {
    #[error("a range of addresses is written as 10.8.0.0/24 or fd12:3456::/64")]
    Form,
    #[error("the number after the slash is at most {0} for such an address")]
    Prefix(u8),
    #[error("the range that holds this address is {0}")]
    Start(Network),
    #[error("write this range with its IPv4 addresses")]
    Mapped,
}

impl Network {
    /// The range of `prefix` bits that holds `address`.
    fn around(address: IpAddr, prefix: u8) -> Self {
        let address = match address {
            IpAddr::V4(address) => {
                let mask = u32::MAX.checked_shl(32 - u32::from(prefix)).unwrap_or(0);
                Ipv4Addr::from_bits(address.to_bits() & mask).into()
            }
            IpAddr::V6(address) => {
                let mask = u128::MAX.checked_shl(128 - u32::from(prefix)).unwrap_or(0);
                Ipv6Addr::from_bits(address.to_bits() & mask).into()
            }
        };
        Self { address, prefix }
    }

    fn contains(&self, address: IpAddr) -> bool {
        address.is_ipv4() == self.address.is_ipv4() && Self::around(address, self.prefix) == *self
    }
}

impl fmt::Display for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.address, self.prefix)
    }
}

impl FromStr for Network {
    type Err = InvalidNetwork;

    /// Reads a range, or one address alone.
    fn from_str(text: &str) -> Result<Self, InvalidNetwork> {
        let (address, prefix) = match text.split_once('/') {
            Some((address, prefix)) => (address, Some(prefix)),
            None => (text, None),
        };
        let address: IpAddr = address.parse().map_err(|_| InvalidNetwork::Form)?;
        if address.to_canonical() != address {
            return Err(InvalidNetwork::Mapped);
        }
        let longest = if address.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix {
            Some(prefix) => prefix.parse().map_err(|_| InvalidNetwork::Form)?,
            None => longest,
        };
        if prefix > longest {
            return Err(InvalidNetwork::Prefix(longest));
        }
        let network = Self::around(address, prefix);
        if network.address != address {
            return Err(InvalidNetwork::Start(network));
        }
        Ok(network)
    }
}

impl Serialize for Network {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Network {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn only_addresses_of_a_home_are_let_in() -> TestResult {
        for home in [
            "10.0.0.0",
            "10.255.255.255",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.20",
            "169.254.7.7",
            "127.0.0.1",
            "::1",
            "fc00::1",
            "fdff:ffff::1",
            "fe80::1",
            "febf::1",
            "::ffff:192.168.1.20",
        ] {
            assert!(is_of_the_home(home.parse()?, &[]), "{home}");
        }
        for elsewhere in [
            "9.255.255.255",
            "11.0.0.0",
            "172.15.255.255",
            "172.32.0.0",
            "192.169.0.0",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "::",
            "fbff::1",
            "fec0::1",
            "ff02::1",
            "2001:4860:4860::8888",
            "::ffff:8.8.8.8",
            "::192.168.1.20",
        ] {
            assert!(!is_of_the_home(elsewhere.parse()?, &[]), "{elsewhere}");
        }
        Ok(())
    }

    #[test]
    fn a_tunnel_does_not_open_more_than_a_local_network() -> TestResult {
        let network = |address: &str, prefix| -> Result<Option<String>, std::net::AddrParseError> {
            Ok(own_network(address.parse()?, prefix).map(|network| network.to_string()))
        };
        let shown = |text: &str| Some(text.to_owned());
        assert_eq!(network("2001:db8:1:2::9", 64)?, shown("2001:db8:1:2::/64"));
        assert_eq!(
            network("2002:cb00:7109::1", 16)?,
            shown("2002:cb00:7109::/64")
        );
        assert_eq!(network("2001:db8::7", 128)?, shown("2001:db8::7/128"));
        assert_eq!(network("2001:db8::7", 0)?, None);
        Ok(())
    }

    #[test]
    fn the_ranges_of_the_owner_are_let_in() -> TestResult {
        let allowed = ["100.64.0.0/10", "2001:db8:5::/48", "203.0.113.7"]
            .map(str::parse)
            .into_iter()
            .collect::<Result<Vec<Network>, _>>()?;
        for (address, is_let_in) in [
            ("100.127.0.1", true),
            ("::ffff:100.64.0.1", true),
            ("100.128.0.1", false),
            ("2001:db8:5:9::1", true),
            ("2001:db8:6::1", false),
            ("203.0.113.7", true),
            ("203.0.113.8", false),
        ] {
            assert_eq!(
                is_of_the_home(address.parse()?, &allowed),
                is_let_in,
                "{address}"
            );
        }
        Ok(())
    }

    #[test]
    fn a_range_is_checked() -> TestResult {
        for text in ["10.8.0.0/24", "0.0.0.0/0", "::/0", "fd12:3456::/64"] {
            assert_eq!(text.parse::<Network>()?.to_string(), text);
        }
        for text in [
            "",
            "home",
            "10.8.0/24",
            "10.8.0.0/",
            "10.8.0.0/a",
            "10.8.0.0/256",
        ] {
            assert_eq!(text.parse::<Network>(), Err(InvalidNetwork::Form), "{text}");
        }
        assert_eq!(
            "10.8.0.0/33".parse::<Network>(),
            Err(InvalidNetwork::Prefix(32))
        );
        assert_eq!(
            "10.8.0.5/24".parse::<Network>(),
            Err(InvalidNetwork::Start("10.8.0.0/24".parse()?))
        );
        assert_eq!(
            "::ffff:10.8.0.0/120".parse::<Network>(),
            Err(InvalidNetwork::Mapped)
        );
        Ok(())
    }
}
