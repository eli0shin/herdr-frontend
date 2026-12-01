//! This device's network addresses, to tell whether a connection's own address is still there
//! after the network changed ([`crate::SupervisorHandle::network_changed`]).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Whether one of this device's interfaces has `ip` now. Unknown (the list can't be read) counts
/// as yes, so the caller tests the connection rather than drop it.
pub(crate) fn has_address(ip: IpAddr) -> bool {
    addresses().is_none_or(|all| all.contains(&ip))
}

/// Every address on this device's interfaces, up or not.
fn addresses() -> Option<Vec<IpAddr>> {
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: `getifaddrs` fills `list` with a list it allocates, freed below.
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return None;
    }
    let mut found = Vec::new();
    let mut at = list;
    while !at.is_null() {
        // SAFETY: `at` is a node of the list `getifaddrs` returned, not yet freed.
        let node = unsafe { &*at };
        if let Some(ip) = ip_of(node.ifa_addr) {
            found.push(ip);
        }
        at = node.ifa_next;
    }
    // SAFETY: `list` came from `getifaddrs`, and nothing points into it any more.
    unsafe { libc::freeifaddrs(list) };
    Some(found)
}

/// The IPv4 or IPv6 address in `addr`, if it holds one.
fn ip_of(addr: *const libc::sockaddr) -> Option<IpAddr> {
    if addr.is_null() {
        return None;
    }
    // SAFETY: a non-null `ifa_addr` points at a socket address whose family says its type.
    unsafe {
        match i32::from((*addr).sa_family) {
            libc::AF_INET => {
                let v4 = &*addr.cast::<libc::sockaddr_in>();
                Some(IpAddr::V4(Ipv4Addr::from(u32::from_be(v4.sin_addr.s_addr))))
            }
            libc::AF_INET6 => {
                let v6 = &*addr.cast::<libc::sockaddr_in6>();
                Some(IpAddr::V6(Ipv6Addr::from(v6.sin6_addr.s6_addr)))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_is_here_and_a_documentation_address_isnt() {
        assert!(has_address(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        assert!(!has_address("203.0.113.9".parse().unwrap()));
        assert!(!has_address("2001:db8::9".parse().unwrap()));
    }
}
