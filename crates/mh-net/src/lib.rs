//! Safe, minimal network interface enumeration for Tailscale discovery.
//!
//! Isolated in its own crate so `mh-daemon` keeps workspace `unsafe_code = "forbid"`.

use std::io;
use std::net::IpAddr;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetInterface {
    pub name: String,
    pub ip: IpAddr,
    pub is_up: bool,
    pub is_running: bool,
    pub is_loopback: bool,
}

#[cfg(unix)]
#[allow(unsafe_code)]
pub fn list_interfaces() -> io::Result<Vec<NetInterface>> {
    use std::ffi::CStr;
    use std::net::{Ipv4Addr, Ipv6Addr};
    use std::ptr;

    struct IfAddrs(*mut libc::ifaddrs);

    impl Drop for IfAddrs {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was allocated by `libc::getifaddrs` and is freed once here.
                unsafe { libc::freeifaddrs(self.0) };
            }
        }
    }

    let mut head: *mut libc::ifaddrs = ptr::null_mut();
    // SAFETY: `head` is a valid aligned out-pointer; return value is checked before dereferencing.
    if unsafe { libc::getifaddrs(&mut head) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let _guard = IfAddrs(head);

    let mut out = Vec::new();
    let mut cursor = head;
    while !cursor.is_null() {
        // SAFETY: `cursor` is a valid node in the linked list owned by `_guard`.
        let ifa = unsafe { &*cursor };
        cursor = ifa.ifa_next;

        if ifa.ifa_name.is_null() || ifa.ifa_addr.is_null() {
            continue;
        }
        // SAFETY: `ifa_name` is a non-null NUL-terminated C string from `getifaddrs`.
        let name = unsafe { CStr::from_ptr(ifa.ifa_name) }
            .to_string_lossy()
            .into_owned();
        // SAFETY: `ifa_addr` is a valid non-null `sockaddr` pointer from `getifaddrs`.
        let family = unsafe { (*ifa.ifa_addr).sa_family } as i32;
        let ip = match family {
            libc::AF_INET => {
                // SAFETY: `sa_family == AF_INET` guarantees `ifa_addr` points to a `sockaddr_in`.
                let addr = unsafe { ptr::read_unaligned(ifa.ifa_addr.cast::<libc::sockaddr_in>()) };
                IpAddr::V4(Ipv4Addr::from(u32::from_be(addr.sin_addr.s_addr)))
            }
            libc::AF_INET6 => {
                // SAFETY: `sa_family == AF_INET6` guarantees `ifa_addr` points to a `sockaddr_in6`.
                let addr =
                    unsafe { ptr::read_unaligned(ifa.ifa_addr.cast::<libc::sockaddr_in6>()) };
                IpAddr::V6(Ipv6Addr::from(addr.sin6_addr.s6_addr))
            }
            _ => continue,
        };
        let flags = ifa.ifa_flags as i32;
        out.push(NetInterface {
            name,
            ip,
            is_up: (flags & libc::IFF_UP) != 0,
            is_running: (flags & libc::IFF_RUNNING) != 0,
            is_loopback: (flags & libc::IFF_LOOPBACK) != 0,
        });
    }
    Ok(out)
}

#[cfg(not(unix))]
pub fn list_interfaces() -> io::Result<Vec<NetInterface>> {
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn enumerates_local_loopback_interface() {
        let interfaces = list_interfaces().expect("getifaddrs succeeds");
        assert!(
            interfaces
                .iter()
                .any(|iface| iface.ip.is_loopback() && iface.is_up && iface.is_loopback),
            "expected at least one active loopback interface, got: {interfaces:?}"
        );
    }
}
