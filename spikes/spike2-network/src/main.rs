//! Spike 2: 真实 IP Helper API 选路 + 路由通知生命周期验证（一次性原型）。
//! 验证流程与记录表见 docs/verification/spike2-report.md。

mod selection;

use selection::{effective_metric, is_virtual, AddrFamily, RouteCandidate};

#[cfg(not(windows))]
fn main() {
    println!("spike2-network 仅在 Windows 上运行真实 API 路径；本机请用 cargo test 验证选路纯逻辑。");
}

#[cfg(windows)]
use std::{
    ffi::c_void,
    io::{BufRead, Write},
    slice,
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

#[cfg(windows)]
use windows::{
    Win32::{
        Foundation::HANDLE,
        NetworkManagement::{
            IpHelper::*,
            Ndis::{IfOperStatusUp, NET_LUID_LH},
        },
        Networking::WinSock::{ADDRESS_FAMILY, AF_INET, AF_INET6, AF_UNSPEC},
    },
};

#[cfg(windows)]
unsafe fn load_if_table() -> Vec<MIB_IF_ROW2> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    let err = GetIfTable2(&mut table);
    if err.0 != 0 || table.is_null() {
        eprintln!("GetIfTable2 failed: {}", err.0);
        return Vec::new();
    }
    let count = (*table).NumEntries as usize;
    let rows = slice::from_raw_parts((*table).Table.as_ptr(), count).to_vec();
    FreeMibTable(table as *const c_void);
    rows
}

#[cfg(windows)]
unsafe fn read_interface_metric(family: AddrFamily, luid: NET_LUID_LH) -> Option<u32> {
    // 关键顺序：先 InitializeIpInterfaceEntry 初始化行，
    // 再设置 Family 与 InterfaceLuid，然后调用 GetIpInterfaceEntry。
    // 读取失败返回 None —— 上层选路将其排除，绝不当作默认 0 的有效指标。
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
        println!("    GetIpInterfaceEntry(INTERFACE_METRIC) failed: WIN32_ERROR={}", err.0);
        None
    }
}

#[cfg(windows)]
unsafe fn load_candidates(ifrows: &[MIB_IF_ROW2]) -> Vec<RouteCandidate> {
    let mut out = Vec::new();
    for &(win_family, our_family) in &[(AF_INET, AddrFamily::V4), (AF_INET6, AddrFamily::V6)] {
        let mut table: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
        let err = GetIpForwardTable2(win_family, &mut table);
        if err.0 != 0 || table.is_null() {
            eprintln!("GetIpForwardTable2({:?}) failed: {}", our_family, err.0);
            continue;
        }
        let count = (*table).NumEntries as usize;
        let rows = slice::from_raw_parts((*table).Table.as_ptr(), count);
        for row in rows {
            if row.DestinationPrefix.PrefixLength != 0 {
                continue; // 只看默认路由 /0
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

#[cfg(windows)]
fn wide_lossy(wide: &[u16]) -> String {
    let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

#[cfg(windows)]
struct NotifyCtx {
    count: AtomicU32,
}

#[cfg(windows)]
unsafe extern "system" fn on_route_change(
    ctx: *const c_void,
    _row: *const MIB_IPFORWARD_ROW2,
    _notification_type: MIB_NOTIFICATION_TYPE,
) {
    // 回调约定：只做原子计数，不触碰任何其他状态，不调用注销函数。
    if !ctx.is_null() {
        let c = &*(ctx as *const NotifyCtx);
        c.count.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(windows)]
fn fmt_metric(m: Option<u32>) -> String {
    match m {
        Some(v) => v.to_string(),
        None => "FAIL".to_string(),
    }
}

#[cfg(windows)]
unsafe fn run() {
    let ifrows = load_if_table();
    println!("== 接口表 ({} 行) ==", ifrows.len());
    for r in &ifrows {
        println!(
            "  idx={:<3} type={:<4} tunnel={:<3} luid={:<22} oper={:?} desc={}",
            r.InterfaceIndex,
            r.Type,
            r.TunnelType.0,
            r.InterfaceLuid.Value,
            r.OperStatus.0,
            wide_lossy(&r.Description)
        );
    }

    let candidates = load_candidates(&ifrows);
    println!("\n== 默认路由候选 ({} 条) ==", candidates.len());
    for c in &candidates {
        println!(
            "  {:?} luid={} idx={} type={} tunnel={} up={} routeMetric={} ifaceMetric={} effective={} virtual={}",
            c.family,
            c.interface_luid,
            c.interface_index,
            c.interface_type,
            c.tunnel_type,
            c.oper_up,
            c.route_metric,
            fmt_metric(c.interface_metric),
            fmt_metric(effective_metric(c)),
            is_virtual(c)
        );
    }

    match selection::select_interface(&candidates) {
        Some(sel) => {
            println!(
                "\n== 选中接口 = {:?} luid={} idx={} effective={}",
                sel.family, sel.interface_luid, sel.interface_index, sel.effective_metric
            );
            let snap = |label: &str| -> Option<(u64, u64)> {
                let rows = load_if_table();
                let r = rows.iter().find(|r| r.InterfaceLuid.Value == sel.interface_luid)?;
                println!(
                    "  {}: desc={} InOctets={} OutOctets={}",
                    label,
                    wide_lossy(&r.Description),
                    r.InOctets,
                    r.OutOctets
                );
                Some((r.InOctets, r.OutOctets))
            };
            if let Some((in0, out0)) = snap("计数#1") {
                std::thread::sleep(Duration::from_secs(2));
                if let Some((in1, out1)) = snap("计数#2") {
                    println!(
                        "  2秒增量: down={} B/s up={} B/s（与任务管理器同网卡对照）",
                        in1.saturating_sub(in0) / 2,
                        out1.saturating_sub(out0) / 2
                    );
                }
            }
        }
        None => println!("\n== 无选中接口（全部候选被过滤或读取失败） =="),
    }

    // 路由通知：上下文堆分配后有意泄漏（进程生命周期稳定），永不释放，
    // 从构造上排除“注销与回调竞态”的 UAF；不在回调线程调用注销函数。
    let ctx: &'static NotifyCtx =
        Box::leak(Box::new(NotifyCtx { count: AtomicU32::new(0) }));
    let mut handle = HANDLE::default();
    let err = NotifyRouteChange2(
        AF_UNSPEC,
        Some(on_route_change),
        ctx as *const NotifyCtx as *const c_void,
        false,
        &mut handle,
    );
    if err.0 != 0 {
        println!("\nNotifyRouteChange2 注册失败: WIN32_ERROR={}", err.0);
        return;
    }
    println!("\n== 路由通知已注册 ==");
    println!("现在切换网络（开/关 Wi-Fi 或开/关 V2RayN TUN），然后回到本窗口按 Enter 结束。");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);

    let before = ctx.count.load(Ordering::Relaxed);
    let cancel_err = CancelMibChangeNotify2(handle);
    std::thread::sleep(Duration::from_millis(700));
    let after = ctx.count.load(Ordering::Relaxed);
    println!(
        "注销结果: CancelMibChangeNotify2 -> WIN32_ERROR={}；注销前回调计数={}, 注销后={}（上下文未释放，进程退出回收）",
        cancel_err.0, before, after
    );
    // 注意：这里故意不释放 ctx —— 验证的是“不依赖注销语义的安全模式”，不是释放时机。
    // 双击运行时控制台会随进程退出而关闭，故退出前等待一次，保证结果行可读。
    println!("请看上方注销结果，按 Enter 退出。");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
}

#[cfg(windows)]
fn main() {
    unsafe { run() }
}

// 保持与 selection 模块一致的地址族断言入口（避免 WinSock 类型在非 Windows 构建下闲置导入告警）。
#[cfg(windows)]
#[allow(dead_code)]
fn _family_marker() -> ADDRESS_FAMILY {
    AF_UNSPEC
}
