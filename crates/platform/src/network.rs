// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether the system has a way to the network, asked of the system alone: nothing is sent.

#[cfg(target_os = "macos")]
pub fn online() -> bool {
    use std::ffi::c_void;
    const REACHABLE: u32 = 0x2;
    const CONNECTION_REQUIRED: u32 = 0x4;
    #[link(name = "SystemConfiguration", kind = "framework")]
    unsafe extern "C" {
        fn SCNetworkReachabilityCreateWithAddress(allocator: *const c_void, address: *const c_void) -> *const c_void;
        fn SCNetworkReachabilityGetFlags(target: *const c_void, flags: *mut u32) -> u8;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(object: *const c_void);
    }
    // `sockaddr_in` of 0.0.0.0, which stands for the way out in general: its length, then AF_INET.
    let mut any = [0u8; 16];
    (any[0], any[1]) = (16, 2);
    let mut flags = 0;
    // SAFETY: `any` has the layout and length of `sockaddr_in` and is only read; the target made is
    // checked, used and released once.
    let known = unsafe {
        let target = SCNetworkReachabilityCreateWithAddress(std::ptr::null(), any.as_ptr().cast());
        !target.is_null() && {
            let known = SCNetworkReachabilityGetFlags(target, &mut flags) != 0;
            CFRelease(target);
            known
        }
    };
    !known || flags & (REACHABLE | CONNECTION_REQUIRED) == REACHABLE
}

#[cfg(windows)]
pub fn online() -> bool {
    use windows_sys::Win32::NetworkManagement::IpHelper::GetNetworkConnectivityHint;
    use windows_sys::Win32::Networking::WinSock::{NL_NETWORK_CONNECTIVITY_HINT, NetworkConnectivityLevelHintNone};
    let mut hint = NL_NETWORK_CONNECTIVITY_HINT::default();
    // SAFETY: `hint` is a valid out-parameter for the call.
    let failed = unsafe { GetNetworkConnectivityHint(&mut hint) } != 0;
    failed || hint.ConnectivityLevel != NetworkConnectivityLevelHintNone
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn online() -> bool {
    std::fs::read_to_string("/proc/net/route").map_or(true, |routes| has_way_out(&routes))
        || std::fs::read_to_string("/proc/net/ipv6_route").is_ok_and(|routes| has_way_out_v6(&routes))
}

/// Whether a line of `/proc/net/route` is the default route: destination and mask 0.
#[cfg(any(test, not(any(target_os = "macos", windows))))]
fn has_way_out(routes: &str) -> bool {
    routes.lines().skip(1).map(|line| line.split_whitespace().collect::<Vec<_>>()).any(|f| f.get(1) == Some(&"00000000") && f.get(7) == Some(&"00000000"))
}

/// The same of `/proc/net/ipv6_route`, which lists an unreachable default route on `lo` too.
#[cfg(any(test, not(any(target_os = "macos", windows))))]
fn has_way_out_v6(routes: &str) -> bool {
    let any = "0".repeat(32);
    routes
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .any(|f| f.first() == Some(&&*any) && f.get(1) == Some(&"00") && f.last() != Some(&"lo"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_is_online_with_a_default_route() {
        let head = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT\n";
        let near = "eth0\t0002A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n";
        let out = "eth0\t00000000\t0102A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\n";
        assert!(!has_way_out(head) && !has_way_out(&format!("{head}{near}")));
        assert!(has_way_out(&format!("{head}{near}{out}")));
        let v6 = |dev: &str| format!("{0} 00 {0} 00 fe80 00000400 00000001 00000000 00000003 {dev}\n", "0".repeat(32));
        assert!(has_way_out_v6(&v6("eth0")) && !has_way_out_v6(&v6("lo")));
    }

    #[test]
    fn the_system_answers() {
        online();
    }
}
