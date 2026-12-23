use std::net::{IpAddr, Ipv4Addr};

pub fn lan_ipv4() -> Vec<Ipv4Addr> {
    match if_addrs::get_if_addrs() {
        Ok(interfaces) => lan_ipv4_of(interfaces.iter().map(|interface| interface.ip())),
        Err(error) => {
            tracing::warn!("Cannot list network interfaces: {error}");
            Vec::new()
        }
    }
}

fn lan_ipv4_of(addresses: impl Iterator<Item = IpAddr>) -> Vec<Ipv4Addr> {
    let mut ips: Vec<Ipv4Addr> = Vec::new();
    for address in addresses {
        if let IpAddr::V4(ip) = address
            && is_lan_ipv4(ip)
            && !ips.contains(&ip)
        {
            ips.push(ip);
        }
    }
    ips.sort_by_key(|ip| !ip.is_private());
    ips
}

fn is_lan_ipv4(ip: Ipv4Addr) -> bool {
    !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v4(text: &str) -> IpAddr {
        IpAddr::V4(text.parse().unwrap())
    }

    fn lan_ipv4_from(addresses: &[IpAddr]) -> Vec<Ipv4Addr> {
        lan_ipv4_of(addresses.iter().copied())
    }

    #[test]
    fn loopback_link_local_unspecified_and_ipv6_are_dropped() {
        assert_eq!(
            lan_ipv4_from(&[
                v4("127.0.0.1"),
                v4("169.254.10.20"),
                v4("0.0.0.0"),
                "fe80::1".parse().unwrap(),
                v4("192.168.1.15"),
            ]),
            vec![Ipv4Addr::new(192, 168, 1, 15)]
        );
    }

    #[test]
    fn private_addresses_come_first_in_interface_order_without_duplicates() {
        assert_eq!(
            lan_ipv4_from(&[
                v4("100.64.3.7"),
                v4("192.168.1.15"),
                v4("10.0.0.5"),
                v4("192.168.1.15"),
            ]),
            vec![
                Ipv4Addr::new(192, 168, 1, 15),
                Ipv4Addr::new(10, 0, 0, 5),
                Ipv4Addr::new(100, 64, 3, 7),
            ]
        );
    }

    #[test]
    fn lan_ipv4_of_this_machine_holds_no_loopback() {
        assert!(!lan_ipv4().iter().any(Ipv4Addr::is_loopback));
    }
}
