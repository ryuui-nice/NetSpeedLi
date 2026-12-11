mod network;
#[allow(dead_code)]
mod config;
#[allow(dead_code)]
mod placement;
// sampler/text_format 在 Task 6 接入窗口主循环前暂无调用方。
#[allow(dead_code)]
mod sampler;
#[allow(dead_code)]
mod text_format;

#[cfg(windows)]
use network::{effective_metric, is_virtual};

#[cfg(not(windows))]
fn main() {
    println!("netspeedlite 正式入口在 Windows 上运行；本机请用 cargo test 验证纯逻辑。");
}

#[cfg(windows)]
fn main() {
    let candidates = network::load_candidates();
    println!("== 默认路由候选 ({} 条) ==", candidates.len());
    for c in &candidates {
        println!(
            "  {:?} luid={} idx={} type={} tunnel={} up={} routeMetric={} ifaceMetric={:?} effective={:?} virtual={}",
            c.family,
            c.interface_luid,
            c.interface_index,
            c.interface_type,
            c.tunnel_type,
            c.oper_up,
            c.route_metric,
            c.interface_metric,
            effective_metric(c),
            is_virtual(c)
        );
    }
    match network::select_interface(&candidates) {
        Some(sel) => println!(
            "选中接口: {:?} luid={} idx={} effective={}",
            sel.family, sel.interface_luid, sel.interface_index, sel.effective_metric
        ),
        None => println!("选中接口: 无"),
    }
}
