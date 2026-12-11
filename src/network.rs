//! 网络选路：默认路由枚举（平台 API）+ 纯选路逻辑。
//! 纯逻辑由 Spike 2 验证后移植，签名与 Spike 2 保持一致。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddrFamily {
    V4,
    V6,
}

#[derive(Clone, Debug)]
pub struct RouteCandidate {
    pub family: AddrFamily,
    pub interface_luid: u64,
    pub interface_index: u32,
    pub route_metric: u32,
    /// None 表示 GetIpInterfaceEntry 读取失败：本轮不参与比较。
    pub interface_metric: Option<u32>,
    pub interface_type: u32,
    pub tunnel_type: u32,
    pub oper_up: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectedInterface {
    pub family: AddrFamily,
    pub interface_luid: u64,
    pub interface_index: u32,
    pub effective_metric: u32,
}

pub fn is_virtual(c: &RouteCandidate) -> bool {
    // 24=Loopback 131=Tunnel 53=PropVirtual(Wintun/sing-tun 等)；TunnelType 非 0 亦排除。
    matches!(c.interface_type, 24 | 131 | 53) || c.tunnel_type != 0
}

pub fn effective_metric(c: &RouteCandidate) -> Option<u32> {
    c.interface_metric.map(|m| c.route_metric.saturating_add(m))
}

pub fn select_interface(candidates: &[RouteCandidate]) -> Option<SelectedInterface> {
    let alive: Vec<&RouteCandidate> = candidates
        .iter()
        .filter(|c| c.oper_up && !is_virtual(c) && effective_metric(c).is_some())
        .collect();

    // IPv4 优先整族；IPv4 无存活候选才回退 IPv6。
    for family in [AddrFamily::V4, AddrFamily::V6] {
        let best = alive
            .iter()
            .filter(|c| c.family == family)
            .min_by_key(|c| (effective_metric(c).unwrap(), c.interface_index));
        if let Some(c) = best {
            return Some(SelectedInterface {
                family: c.family,
                interface_luid: c.interface_luid,
                interface_index: c.interface_index,
                effective_metric: effective_metric(c).unwrap(),
            });
        }
    }
    None
}

#[cfg(windows)]
mod platform {
    use super::{AddrFamily, RouteCandidate};
    use std::{ffi::c_void, slice};
    use windows::Win32::{
        NetworkManagement::{
            IpHelper::*,
            Ndis::{IfOperStatusUp, NET_LUID_LH},
        },
        Networking::WinSock::{AF_INET, AF_INET6},
    };

    unsafe fn load_if_table() -> Vec<MIB_IF_ROW2> {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        let err = GetIfTable2(&mut table);
        if err.0 != 0 || table.is_null() {
            eprintln!("GetIfTable2 failed: WIN32_ERROR={}", err.0);
            return Vec::new();
        }
        let count = (*table).NumEntries as usize;
        let rows = slice::from_raw_parts((*table).Table.as_ptr(), count).to_vec();
        FreeMibTable(table as *const c_void);
        rows
    }

    unsafe fn read_interface_metric(family: AddrFamily, luid: NET_LUID_LH) -> Option<u32> {
        // 初始化顺序已由 Spike 2 在 Win11 实测确认：
        // InitializeIpInterfaceEntry 后设置 Family 与 InterfaceLuid，再读取。
        let mut row = MIB_IPINTERFACE_ROW::default();
        InitializeIpInterfaceEntry(&mut row);
        row.Family = if family == AddrFamily::V4 {
            AF_INET
        } else {
            AF_INET6
        };
        row.InterfaceLuid = luid;
        let err = GetIpInterfaceEntry(&mut row);
        if err.0 == 0 {
            Some(row.Metric)
        } else {
            eprintln!(
                "GetIpInterfaceEntry failed luid={}: WIN32_ERROR={}",
                luid.Value, err.0
            );
            None
        }
    }

    /// 枚举两族的默认路由（/0），关联接口行后逐候选读取 InterfaceMetric；
    /// 读取失败的候选以 interface_metric=None 进入选路（被排除）。
    pub unsafe fn load_candidates() -> Vec<RouteCandidate> {
        let ifrows = load_if_table();
        let mut out = Vec::new();
        for &(win_family, our_family) in &[(AF_INET, AddrFamily::V4), (AF_INET6, AddrFamily::V6)] {
            let mut table: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
            let err = GetIpForwardTable2(win_family, &mut table);
            if err.0 != 0 || table.is_null() {
                eprintln!("GetIpForwardTable2({our_family:?}) failed: WIN32_ERROR={}", err.0);
                continue;
            }
            let count = (*table).NumEntries as usize;
            let rows = slice::from_raw_parts((*table).Table.as_ptr(), count);
            for row in rows {
                if row.DestinationPrefix.PrefixLength != 0 {
                    continue;
                }
                if row.DestinationPrefix.Prefix.si_family != win_family {
                    continue;
                }
                let Some(ifrow) = ifrows
                    .iter()
                    .find(|r| r.InterfaceLuid.Value == row.InterfaceLuid.Value)
                else {
                    continue;
                };
                out.push(RouteCandidate {
                    family: our_family,
                    interface_luid: row.InterfaceLuid.Value,
                    interface_index: row.InterfaceIndex,
                    route_metric: row.Metric,
                    interface_metric: read_interface_metric(our_family, row.InterfaceLuid),
                    interface_type: ifrow.Type,
                    tunnel_type: ifrow.TunnelType.0 as u32,
                    oper_up: ifrow.OperStatus == IfOperStatusUp,
                });
            }
            FreeMibTable(table as *const c_void);
        }
        out
    }
    pub unsafe fn load_counter(luid: u64) -> Option<(u64, u64)> {
        let rows = load_if_table();
        rows.iter()
            .find(|r| r.InterfaceLuid.Value == luid)
            .map(|r| (r.InOctets, r.OutOctets))
    }
}

#[cfg(windows)]
pub fn load_candidates() -> Vec<RouteCandidate> {
    unsafe { platform::load_candidates() }
}

#[cfg(windows)]
pub fn load_counter(luid: u64) -> Option<(u64, u64)> {
    unsafe { platform::load_counter(luid) }
}

#[cfg(not(windows))]
pub fn load_counter(_luid: u64) -> Option<(u64, u64)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(
        family: AddrFamily,
        luid: u64,
        idx: u32,
        route: u32,
        iface: Option<u32>,
        ty: u32,
        tunnel: u32,
    ) -> RouteCandidate {
        RouteCandidate {
            family,
            interface_luid: luid,
            interface_index: idx,
            route_metric: route,
            interface_metric: iface,
            interface_type: ty,
            tunnel_type: tunnel,
            oper_up: true,
        }
    }

    const ETHERNET: u32 = 6;
    const WIFI: u32 = 71;

    #[test]
    fn virtual_types_excluded() {
        let virtuals = [
            cand(AddrFamily::V4, 1, 1, 0, Some(0), 24, 0),
            cand(AddrFamily::V4, 2, 2, 0, Some(0), 131, 0),
            cand(AddrFamily::V4, 3, 3, 0, Some(0), 53, 0),
            cand(AddrFamily::V4, 4, 4, 0, Some(0), ETHERNET, 9),
        ];
        assert_eq!(select_interface(&virtuals), None);

        let mut mixed: Vec<RouteCandidate> = virtuals.to_vec();
        mixed.push(cand(AddrFamily::V4, 99, 9, 25, Some(25), ETHERNET, 0));
        let sel = select_interface(&mixed).expect("物理候选应被选中");
        assert_eq!(sel.interface_luid, 99);
    }

    #[test]
    fn ipv4_preferred_over_ipv6() {
        let cands = [
            cand(AddrFamily::V6, 20, 2, 1, Some(0), WIFI, 0),
            cand(AddrFamily::V4, 10, 1, 100, Some(0), ETHERNET, 0),
        ];
        let sel = select_interface(&cands).unwrap();
        assert_eq!(sel.family, AddrFamily::V4);
        assert_eq!(sel.interface_luid, 10);
    }

    #[test]
    fn ipv6_fallback() {
        let cands = [
            cand(AddrFamily::V4, 10, 1, 0, Some(0), 53, 0),
            cand(AddrFamily::V6, 20, 2, 30, Some(5), WIFI, 0),
        ];
        let sel = select_interface(&cands).unwrap();
        assert_eq!(sel.family, AddrFamily::V6);
        assert_eq!(sel.effective_metric, 35);
    }

    #[test]
    fn lowest_effective_metric_wins_and_tie_breaks_by_index() {
        let cands = [
            cand(AddrFamily::V4, 31, 7, 10, Some(10), ETHERNET, 0),
            cand(AddrFamily::V4, 30, 3, 5, Some(15), ETHERNET, 0),
            cand(AddrFamily::V4, 32, 9, 50, Some(0), WIFI, 0),
        ];
        let sel = select_interface(&cands).unwrap();
        assert_eq!(sel.interface_luid, 30);
        assert_eq!(sel.effective_metric, 20);
    }

    #[test]
    fn metric_read_failure_excluded_not_zero() {
        let cands = [
            cand(AddrFamily::V4, 40, 1, 0, None, ETHERNET, 0),
            cand(AddrFamily::V4, 41, 2, 10, Some(5), ETHERNET, 0),
        ];
        let sel = select_interface(&cands).unwrap();
        assert_eq!(sel.interface_luid, 41);

        let all_failed = [cand(AddrFamily::V4, 40, 1, 0, None, ETHERNET, 0)];
        assert_eq!(select_interface(&all_failed), None);
    }

    #[test]
    fn effective_metric_none_when_read_failed() {
        let c = cand(AddrFamily::V4, 40, 1, 7, None, ETHERNET, 0);
        assert_eq!(effective_metric(&c), None);
        let ok = cand(AddrFamily::V4, 40, 1, 7, Some(3), ETHERNET, 0);
        assert_eq!(effective_metric(&ok), Some(10));
    }

    #[test]
    fn down_interface_and_no_candidate() {
        let mut down = cand(AddrFamily::V4, 50, 1, 0, Some(0), ETHERNET, 0);
        down.oper_up = false;
        assert_eq!(select_interface(&[down]), None);
        assert_eq!(select_interface(&[]), None);
    }
}
