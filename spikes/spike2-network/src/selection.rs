//! Spike 2 纯选路逻辑（无平台依赖，可在本机单测）。
//! 与正式设计的签名一致，供 Task 3 移植。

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
    /// None 表示 GetIpInterfaceEntry 读取失败：本轮不参与比较，
    /// 不以结构体默认的 0 当作有效指标。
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
    // 24=Loopback 131=Tunnel 53=PropVirtual(Wintun 等)；TunnelType 非 0 亦排除。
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
        // 24=Loopback 131=Tunnel 53=PropVirtual(含 Wintun) 均排除；
        // 以太网类型但 TunnelType 非 0 的隧道接口也排除；
        // 混入一张物理卡时应选中物理卡。
        let virtuals = [
            cand(AddrFamily::V4, 1, 1, 0, Some(0), 24, 0),
            cand(AddrFamily::V4, 2, 2, 0, Some(0), 131, 0),
            cand(AddrFamily::V4, 3, 3, 0, Some(0), 53, 0), // 模拟 Wintun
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
        // v6 的有效指标更低也必须先选 v4（策略：IPv4 优先，IPv6 兜底）。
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
        // 无 v4 存活候选时才看 v6（且 v4 的唯一候选被排除情形）。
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
            cand(AddrFamily::V4, 31, 7, 10, Some(10), ETHERNET, 0), // eff 20 idx7
            cand(AddrFamily::V4, 30, 3, 5, Some(15), ETHERNET, 0),  // eff 20 idx3
            cand(AddrFamily::V4, 32, 9, 50, Some(0), WIFI, 0),      // eff 50
        ];
        let sel = select_interface(&cands).unwrap();
        assert_eq!(sel.interface_luid, 30, "平局时按接口索引升序");
        assert_eq!(sel.effective_metric, 20);
    }

    #[test]
    fn metric_read_failure_excluded_not_zero() {
        // 读取失败候选即便 RouteMetric 为 0，也不得以默认 0 指标被选中。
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
    fn down_interface_and_no_candidate() {
        let mut down = cand(AddrFamily::V4, 50, 1, 0, Some(0), ETHERNET, 0);
        down.oper_up = false;
        assert_eq!(select_interface(&[down]), None);
        assert_eq!(select_interface(&[]), None);
    }
}
