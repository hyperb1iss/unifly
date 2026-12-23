//! IPv4 subnets as the controller spells them: `10.40.20.0/24`, or the
//! gateway's own address with the prefix length.

use std::net::{IpAddr, Ipv4Addr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Subnet {
    network: u32,
    mask: u32,
}

impl Subnet {
    pub(super) fn parse(text: &str) -> Option<Self> {
        let (address, prefix) = text.split_once('/')?;
        let address: Ipv4Addr = address.trim().parse().ok()?;
        let prefix: u32 = prefix.trim().parse().ok().filter(|prefix| *prefix <= 32)?;
        let mask = u32::MAX.checked_shl(32 - prefix).unwrap_or(0);
        Some(Self {
            network: u32::from(address) & mask,
            mask,
        })
    }

    pub(super) fn holds(self, address: IpAddr) -> bool {
        matches!(address, IpAddr::V4(v4) if u32::from(v4) & self.mask == self.network)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_subnet_holds_its_hosts_however_it_is_written() {
        for text in ["10.40.20.0/24", "10.40.20.1/24"] {
            let subnet = Subnet::parse(text).expect(text);
            assert!(subnet.holds("10.40.20.200".parse().expect("ip")));
            assert!(!subnet.holds("10.40.21.1".parse().expect("ip")));
            assert!(!subnet.holds("2001:db8::1".parse().expect("ip")));
        }
        let everything = Subnet::parse("0.0.0.0/0").expect("default route");
        assert!(everything.holds("203.0.113.9".parse().expect("ip")));
        for bad in ["10.0.0.0", "10.0.0.0/33", "2001:db8::/32", "/24"] {
            assert_eq!(Subnet::parse(bad), None, "{bad}");
        }
    }
}
