# NetSpeedLite V1 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在 Windows 11 x64 上交付单 exe 的 Rust + 原生 Win32 桌面悬浮网速小工具，实时显示选定物理接口的当前下载/上传速度。

**Architecture:** UI 线程消息循环每秒同步采样： `GetIpForwardTable2` 枚举默认路由，过滤虚拟接口后按 IPv4 优先、有效指标最低选出唯一物理接口（`InterfaceMetric` 经 `GetIpInterfaceEntry` 读取，失败候选本轮排除），再由 `RateSampler` 对 `GetIfTable2` 计数做差值。窗口为 `WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED` 的 GDI 自绘窗，拖动、菜单、DPI、全屏隐藏、电源恢复与路由通知均在主窗口过程内收口。

**Tech Stack:** Rust（stable，MSVC 工具链） · `windows-rs`（Win32 / IP Helper） · serde + toml（仅配置） · Cargo release 构建。无 GUI 框架、无 WebView、无第三方运行时。

**Spec:** `docs/superpowers/specs/2026-12-11-netspeedlite-v1-design.md`

## Global Constraints

- 平台与交付：Windows 11 x64、单 exe、无安装程序、无管理员权限、无驱动/服务/抓包/遥测/自动更新。
- 窗口样式固定为 `WS_POPUP + WS_EX_TOPMOST + WS_EX_NOACTIVATE + WS_EX_TOOLWINDOW + WS_EX_LAYERED`；显示一律 `SW_SHOWNOACTIVATE`。
- 刷新周期 1 秒，按实际 elapsed 计算速率，不假设恰好 1.000 秒。
- 选路：`GetIpForwardTable2` 取默认路由（IPv4 `0.0.0.0/0` 优先，无存活候选才 IPv6 `::/0`）；同族按 `RouteMetric + InterfaceMetric` 最低选，平局按接口索引升序；`InterfaceMetric` 经 `GetIpInterfaceEntry`（先 `InitializeIpInterfaceEntry` 并设 `Family`/`InterfaceLuid`）读取，读取失败候选本轮排除、不以默认 0 参与比较。
- 虚拟接口过滤：类型 24（Loopback）、131（Tunnel）、53（PropVirtual）或 `TunnelType != NONE` 排除；不做名称匹配，不承诺识别注册为以太网类型的第三方虚拟接口。
- 统计口径：只统计选定的一个物理接口的链路流量（含封装开销）；非默认路由流量与 TUN 虚拟接口计数不计入。
- 路由通知回调只 `PostMessage` 通知 UI 线程，不持有窗口/采样状态裸指针、不在回调内注销；注销用 `CancelMibChangeNotify2`，且在销毁窗口与状态之前完成。回调上下文采用进程生命周期稳定对象（有意泄漏的静态分配），不依赖 `CancelMibChangeNotify2` 返回值释放内存——微软文档未承诺注销返回后回调必不再访问上下文。
- 通知范围（V1 定版）：只注册 `NotifyRouteChange2` 负责路由变化即时通知；接口状态/指标变化不另注册 `NotifyIpInterfaceChange`，由每秒重新选路兜底。
- 配置：`%LOCALAPPDATA%\NetSpeedLite\config.toml`，原子写入，损坏时备份 `.bak` 并回退默认；透明度默认 85，菜单档位 50/70/85/100，钳制范围 50–100。
- 开机启动：`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 值 `NetSpeedLite`，数据为带引号的 exe 绝对路径，失败回滚开关。
- DPI：Per-Monitor DPI Awareness V2；位置合法化目标为整窗位于某显示器工作区内。
- 性能目标（实测验收、非保证）：exe ≤5 MB、工作集 ≤20 MB、静置 60 秒 CPU <0.1% 单核、启动到首帧 <500 ms。
- 执行环境：构建、Spike 验证和人工验收均在 Windows 11 x64 测试机上执行（PowerShell + Cargo）；Linux 侧仅可审阅与改写文本，不作为验收环境。
- 流程门：Task 1、Task 2 两个 Spike 全部通过后才开始 Task 3 正式编码；任一 Spike 不通过，停下来修订设计/计划，不带病进入正式开发。

## Review Focus

- `GetIpInterfaceEntry` 读取失败或返回未初始化行时，候选不得以默认 0 指标误选——由 Task 2 单元测试与 Task 3 选路测试钉住（`metric_read_failure_excluded_not_zero`）。
- 路由通知回调与退出竞态：快速切换网络后立即退出，不得崩溃、不得访问已释放状态——Task 2 Spike 实测注销语义，Task 8 复验消息路径。
- 休眠恢复与计数器回退：恢复后不得出现假高速尖峰或以长时间平均误报低速——Task 4 单元测试覆盖回退/长间隔，Task 8 验电源广播路径。
- 显示器拔除与 DPI 变化后窗口必须整窗可见、不丢窗——Task 5 单元测试覆盖钳制，Task 9 验收含拔除/改分辨率实测。
- 右键菜单不得持续抢占焦点、不得打断记事本连续输入——Task 1 Spike 与 Task 7 集成时按 §13 第 4 条人工验收。

## File Structure

```text
Cargo.toml                     正式 crate：依赖与 release profile
src/
  main.rs                      入口、单实例互斥量、消息循环组装
  window.rs                    窗口样式、拖动、菜单、GDI 绘制、DPI、全屏显隐
  network.rs                   路由枚举/API 适配 + 纯选路逻辑
  sampler.rs                   计数差值与速率、基线重置规则
  text_format.rs               B/s…GB/s 格式化（纯函数）
  config.rs                    config.toml 读写（原子写、默认回退）
  placement.rs                 整窗可见钳制（纯函数）
  fullscreen.rs                全屏矩形判定（纯函数）+ 前台窗口获取
  autostart.rs                 注册表 Run 项读写与命令值引用
  route_notify.rs              NotifyRouteChange2 注册/注销与消息投递
spikes/
  spike1-window/               一次性验证原型（不进正式二进制）
  spike2-network/              一次性验证原型（不进正式二进制）
docs/verification/
  spike1-report.md
  spike2-report.md
  acceptance-report.md
README.md
```

跨任务共享签名（各任务 Interfaces 以此为准，不得改名）：

```rust
pub enum AddrFamily { V4, V6 }
pub struct RouteCandidate {
    pub family: AddrFamily, pub interface_luid: u64,
    pub interface_index: u32, pub route_metric: u32,
    pub interface_metric: Option<u32>,        // None = 读取失败，本轮排除
    pub interface_type: u32, pub tunnel_type: u32,
    pub oper_up: bool,
}
pub struct SelectedInterface { pub family: AddrFamily, pub interface_luid: u64,
    pub interface_index: u32, pub effective_metric: u32 }
pub fn select_interface(candidates: &[RouteCandidate]) -> Option<SelectedInterface>

pub struct CounterSample { pub in_octets: u64, pub out_octets: u64, pub at: std::time::Instant }
pub struct RateSampler { /* 私有基线 */ }
impl RateSampler {
    pub fn new() -> Self;
    pub fn reset(&mut self);
    pub fn rate(&mut self, luid: u64, s: CounterSample) -> Option<(u64, u64)>; // (下行 B/s, 上行 B/s)
}
pub fn format_speed(bytes_per_sec: u64) -> String

pub struct Rect { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }
pub fn clamp_whole_window(win: Rect, work_areas: &[Rect]) -> Rect
pub fn is_fullscreen_rect(win: Rect, monitor: Rect) -> bool   // 2 物理像素容差
```

---

### Task 1: Spike 1 — Win32 置顶不激活窗口验证

**Files:**
- Create: `spikes/spike1-window/Cargo.toml`
- Create: `spikes/spike1-window/src/main.rs`
- Create: `docs/verification/spike1-report.md`

**Interfaces:**
- Consumes: 无。
- Produces: 验证结论与可复用模式清单——样式组合、`WM_NCHITTEST` 拖动是否不激活、`TrackPopupMenuEx` 前台保存/恢复行为、Go/No-Go（对应设计 §13 第 4 条）。结论写入 spike1-report.md 供 Task 6/7 引用。

- [ ] **Step 1:** 在 spike1-report.md 写验收表（未验证状态）：记事本持续输入时拖动不改焦点、菜单显示/选择/外部点击关闭、菜单操作后焦点保持或恢复、无持续抢占；若项目根目录还不是 git 仓库先 `git init`。
- [ ] **Step 2:** 建最小原型：`WS_POPUP` + §Global 四个扩展样式、`SW_SHOWNOACTIVATE` 显示；客户区 `WM_NCHITTEST` 返回 `HTCAPTION` 拖动，`WM_MOUSEACTIVATE` 返回 `MA_NOACTIVATE`；`WM_RBUTTONUP` 时保存前台窗口、`SetForegroundWindow` 后 `TrackPopupMenuEx` 弹两项菜单，关闭后尝试恢复前台。固定尺寸、固定位置，不读配置。
- [ ] **Step 3:** 在测试机上运行 `cargo run --manifest-path spikes/spike1-window/Cargo.toml`，按验收表逐项实测（记事本打字同时拖动、菜单各项），结果与手感如实填入报告，特别记录拖动时是否丢过鼠标上行事件。
- [ ] **Step 4:** 判定 Go/No-Go 并写明：全过为 Go；菜单焦点不满足 §13 第 4 条则 No-Go 并记录现象，停下讨论，不进 Task 3。
- [ ] **Step 5:** Commit：`git add spikes/spike1-window docs/verification/spike1-report.md && git commit -m "spike: verify no-activate window drag and menu focus"`

### Task 2: Spike 2 — 网络选路与路由通知验证

**Files:**
- Create: `spikes/spike2-network/Cargo.toml`
- Create: `spikes/spike2-network/src/main.rs`
- Create: `spikes/spike2-network/src/selection.rs`
- Test: `spikes/spike2-network/src/selection.rs` 内 `#[cfg(test)]` 模块

**Interfaces:**
- Consumes: 无（与 Task 1 独立，可并行）。
- Produces: 已验证的选路纯逻辑（`RouteCandidate`/`select_interface`，签名见 File Structure）、`InitializeIpInterfaceEntry` + `GetIpInterfaceEntry` 的确切初始化顺序、指标失败的排除行为、`NotifyRouteChange2`/`CancelMibChangeNotify2` 生命周期结论；门禁报告 `docs/verification/spike2-report.md`。

- [ ] **Step 1:** 在 `selection.rs` 写失败的单元测试：
  - `virtual_types_excluded`：类型 24/131/53 与 `tunnel_type != 0` 均被排除，含一条 PROP_VIRTUAL(53) 模拟 Wintun；
  - `ipv4_preferred_over_ipv6`：v6 指标更低时仍选 v4 候选；`ipv6_fallback`：无 v4 存活候选才选 v6；
  - `lowest_effective_metric_wins` 与平局按 `interface_index` 升序；
  - `metric_read_failure_excluded_not_zero`：`interface_metric: None` 的候选即使路由指标为 0 也不被选中；
  - `down_interface_and_no_candidate`：`oper_up=false` 排除，全部排除返回 `None`。
- [ ] **Step 2:** 运行 `cargo test --manifest-path spikes/spike2-network/Cargo.toml`，预期失败（函数未定义）。
- [ ] **Step 3:** 实现 `selection.rs` 纯逻辑使测试通过；`main.rs` 控制台程序调用真实 API 枚举并打印每条默认路由的 LUID、两段指标、是否被过滤、最终选中接口，同时打印 `GetIfTable2` 对应计数行。
- [ ] **Step 4:** TUN 关闭状态跑一次、开启 V2RayN TUN 再跑一次，两次输出与任务管理器物理网卡归属、`route print` 有效指标对照后填 spike2-report.md；确认 TUN 开时选中的是物理接口而非 Wintun。
- [ ] **Step 5:** 注册 `NotifyRouteChange2(AF_UNSPEC, …)`：回调上下文为进程生命周期稳定对象——堆上分配后有意泄漏（`Box::leak`），仅含 `AtomicU32` 计数与窗口句柄值，原型无窗口时只用计数；回调只递增计数，不接触任何其他状态。切换网络后确认计数增加；退出路径上从非回调线程调用 `CancelMibChangeNotify2`，记录返回值与注销后计数是否继续增长，但**不**凭注销返回释放上下文、不在进程退出前释放它（靠进程退出由 OS 回收），以此从构造上排除注销竞态的 UAF。结论与该模式写入报告，Task 8 正式实现沿用同一生命周期约束。
- [ ] **Step 6:** 判定 Go/No-Go：指标读取失败排除行为、TUN 过滤、通知竞态三项全过为 Go；任一不过停下讨论。
- [ ] **Step 7:** Commit：`git add spikes/spike2-network docs/verification/spike2-report.md && git commit -m "spike: verify route selection and notification lifecycle"`

### Task 3: 正式 crate 脚手架与网络选路模块

**Files:**
- Create: `Cargo.toml`
- Create: `src/main.rs`（临时入口：打印选中接口，Task 6 替换为窗口入口）
- Create: `src/network.rs`
- Test: `src/network.rs` 内 `#[cfg(test)]` 模块

**Interfaces:**
- Consumes: Task 2 报告确认的初始化顺序与选路结论。
- Produces: `RouteCandidate`、`SelectedInterface`、`select_interface(&[RouteCandidate]) -> Option<SelectedInterface>`、`load_candidates() -> Vec<RouteCandidate>`；release profile（`lto = true`、`codegen-units = 1`、`strip = "symbols"`）。

- [ ] **Step 1:** 写失败测试：把 Task 2 六个用例迁入 `network.rs` 测试模块（同一批断言，不改期望值），并加一条 `effective_metric_none_when_read_failed` 钉住 `Option` 语义。
- [ ] **Step 2:** 运行 `cargo test` 确认失败（模块不存在）。
- [ ] **Step 3:** 建 crate：依赖 `windows`（features 只开 IpHelper/Win32 基础所需子集）与 `serde`/`toml`；`network.rs` 实现 `load_candidates`：`GetIpForwardTable2` 取 `/0` 行与 LUID/metric/type/tunnel/oper（计数表关联），逐候选 `InitializeIpInterfaceEntry` + `GetIpInterfaceEntry` 填 `interface_metric`（失败置 `None` 记日志），再跑纯 `select_interface`；`main.rs` 暂时打印选中结果。
- [ ] **Step 4:** 运行 `cargo test` 全绿；在测试机 `cargo run` 输出与 Spike 2 结论一致（同机同 TUN 状态下选中接口相同）。
- [ ] **Step 5:** Commit：`git add Cargo.toml src/main.rs src/network.rs Cargo.lock && git commit -m "feat: scaffold crate and route selection"`

### Task 4: 速率采样与文本格式化

**Files:**
- Create: `src/sampler.rs`
- Create: `src/text_format.rs`
- Test: 两文件内 `#[cfg(test)]` 模块

**Interfaces:**
- Consumes: `CounterSample`（Task 3 的 LUID 维度）、`SelectedInterface.interface_luid`。
- Produces: `RateSampler::rate(&mut self, luid: u64, s: CounterSample) -> Option<(u64, u64)>`、`reset()`；常量 `LONG_GAP_RESET = 10s`；`format_speed(u64) -> String`。

- [ ] **Step 1:** 写失败测试：
  - sampler：`first_sample_baselines`（首样返回 `None`）、`rate_uses_actual_elapsed`（间隔 2.0s、增量 2_000_000 B → 1_000_000 B/s）、`counter_rollback_resets`、`luid_change_resets`、`long_gap_resets`（间隔 >10s）、`zero_elapsed_no_divide`；
  - format：`0 -> "0 B/s"`、`512 -> "512 B/s"`、`1536 -> "1.5 KB/s"`、`13_000_000 -> "12.4 MB/s"`（二进制进位，KB 以上保留 1 位小数）。
- [ ] **Step 2:** 运行 `cargo test sampler text_format` 确认失败。
- [ ] **Step 3:** 实现：`rate` 的返回 `None` 表示无基线/已重置（上层显示 `0 B/s`）；增量用 `checked_sub`，回退或 elapsed 为 0/超阈值即重建基线；`reset()` 供电源恢复与接口切换调用。`format_speed` 按 1024 进位至 GB/s 封顶。方向映射在此钉死：返回元组第一项为下行（`InOctets` 增量）、第二项为上行（`OutOctets` 增量）。
- [ ] **Step 4:** 运行 `cargo test` 全绿。
- [ ] **Step 5:** Commit：`git add src/sampler.rs src/text_format.rs && git commit -m "feat: add rate sampler and speed formatting"`

### Task 5: 配置存储与窗口位置合法化

**Files:**
- Create: `src/config.rs`
- Create: `src/placement.rs`
- Test: 两文件内 `#[cfg(test)]` 模块

**Interfaces:**
- Consumes: 无。
- Produces: `AppConfig { x, y, width, height, monitor_id, dpi, opacity_percent, locked, autostart }` 及 `Default`（opacity 85、locked/autostart false）；`load(path) -> AppConfig`、`save_atomic(path, &AppConfig) -> io::Result<()>`、`clamp_opacity(u8) -> u8`；`Rect`、`clamp_whole_window(Rect, &[Rect]) -> Rect`。

- [ ] **Step 1:** 写失败测试：
  - config：默认值、临时目录 save/load 往返、字段缺失取默认、整文件损坏时回退默认且原文件被改名为 `.bak`、opacity 0→50 与 101→100 的钳制；
  - placement：整窗已在工作区不变、右越界整窗左移、保存位置的显示器不存在时落入重叠最大/最近工作区、窗口大于工作区时按定义回退左上对齐（合同外情形：整窗可见保证仅当窗口不大于工作区时成立；V1 窗口尺寸远小于任何可用工作区，Task 6 定版尺寸须验证可容纳于最小可用工作区）、空工作区列表原样返回。
- [ ] **Step 2:** 运行 `cargo test config placement` 确认失败。
- [ ] **Step 3:** 实现：serde+toml 读写（每字段 `#[serde(default)]`），保存写 `config.toml.tmp` 后 rename 覆盖；`load` 解析失败时拷贝备份再返回默认。位置走纯钳制。`AppConfig::default()` 的 `x/y/width/height` 取 0 表示“无已保存位置”，由 Task 6 在建窗时换算为默认位置与尺寸。
- [ ] **Step 4:** 运行 `cargo test` 全绿。
- [ ] **Step 5:** Commit：`git add src/config.rs src/placement.rs && git commit -m "feat: add config storage and placement clamping"`

### Task 6: 悬浮窗口、GDI 绘制与主循环

**Files:**
- Create: `src/window.rs`
- Modify: `src/main.rs`（替换临时打印入口）
- Test: `cargo test`（纯逻辑回归）+ 本任务人工验收表

**Interfaces:**
- Consumes: Task 1 报告的窗口模式；`select_interface`/`load_candidates`、`RateSampler`、`format_speed`、`AppConfig`、`clamp_whole_window`。
- Produces: 可运行的悬浮窗（置顶不激活、可拖动、锁定标志已接配置、1 秒刷新两行速度、DPI 重排、透明度生效）；`window::run(config) -> Result` 作为正式入口。

- [ ] **Step 1:** 写验收清单（人工）：首启右下 16 DIP 出现、拖动不抢焦点、小窗两行文字可读、数字变化不跳动、跨不同 DPI 显示器拖动后文字不模糊错位（单屏机器记 N/A 并说明）。
- [ ] **Step 2:** 实现 `window.rs`：注册类并建窗（§Global 样式）、`SetLayeredWindowAttributes`（alpha=opacity%×255/100）、`WM_TIMER` 内 采样→选路→计数→`rate`→`format_speed`→重绘；`WM_NCHITTEST` 未锁定时客户区回 `HTCAPTION`，`WM_MOUSEACTIVATE` 回 `MA_NOACTIVATE`；GDI 双缓冲绘制深色圆角背景 + Segoe UI 两行（按 `GetDpiForWindow` 换算字号）；`WM_DPICHANGED` 按建议矩形 `SetWindowPos` 并重建字体；`WM_EXITSIZEMOVE` 后回写位置到配置内存对象。
- [ ] **Step 3:** `main.rs` 接入：单实例命名互斥量（已存在直接退出）、读配置→枚举工作区钳制→`window::run`；清单 `dpiAwareness` 在建窗前生效（`SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)` 或清单文件，二选一并记入报告）。无已保存位置（配置默认 0）时定位主显示器工作区右下、距右下边缘 16 DIP；窗口宽高按当前 DPI 字体测量“↓ 999.9 MB/s”最长预期文本加内边距定尺寸，并核对在 800×600 分辨率工作区下仍可整窗容纳，建窗后固定不变。采样 `rate` 返回 `None` 时两行显示 `0 B/s`。
- [ ] **Step 4:** 运行 `cargo test` 全绿；测试机 `cargo run` 按清单验收，问题修正后复测并记录。
- [ ] **Step 5:** Commit：`git add src/main.rs src/window.rs && git commit -m "feat: floating window with live speed rendering"`

### Task 7: 右键菜单、开机自启与设置落盘

**Files:**
- Modify: `src/window.rs`
- Create: `src/autostart.rs`
- Test: `src/autostart.rs` 内 `#[cfg(test)]` 模块 + 人工验收

**Interfaces:**
- Consumes: Task 1 菜单焦点结论；`AppConfig.locked/opacity_percent/autostart`。
- Produces: `autostart::run_value_for_path(&str) -> String`、`autostart::set_enabled(path: &Path, enabled: bool) -> io::Result<()>`；菜单行为：锁定勾选、透明度单选（50/70/85/100）、自启勾选（失败回滚勾选）、退出（先存配置再销毁）。

- [ ] **Step 1:** 写失败测试（纯函数）：`run_value_for_path` 对普通路径、对含空格路径均输出带引号的绝对路径形式。
- [ ] **Step 2:** 运行 `cargo test autostart` 确认失败。
- [ ] **Step 3:** 实现 `autostart.rs`：`HKCU\…\Run` 读写（`windows` 注册表 API），`set_enabled(false)` 删除值，失败返回 `Err`。
- [ ] **Step 4:** 在 `window.rs` 接 `WM_RBUTTONUP`：按 Task 1 结论保存前台、`TrackPopupMenuEx` 弹出（锁定/透明度子菜单/自启/退出），关闭后尝试恢复前台；四项的配置变更即时 `save_atomic`，自启失败回滚菜单勾选并以日志记录（V1 不弹错误框）；退出走保存→`DestroyWindow`。
- [ ] **Step 5:** `cargo test` 全绿；测试机验收：四项菜单逐项操作、记事本输入中开菜单（§13 第 4 条）、`reg query "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v NetSpeedLite` 与开关一致、退出重开设置保持。
- [ ] **Step 6:** Commit：`git add src/autostart.rs src/window.rs && git commit -m "feat: context menu, autostart and settings persistence"`

### Task 8: 全屏检测、电源恢复与路由通知接线

**Files:**
- Create: `src/fullscreen.rs`
- Create: `src/route_notify.rs`
- Modify: `src/window.rs`、`src/main.rs`
- Test: `src/fullscreen.rs` 内 `#[cfg(test)]` 模块 + 人工验收

**Interfaces:**
- Consumes: Task 2 通知结论；`RateSampler::reset`；`Rect`。
- Produces: `is_fullscreen_rect(Rect, Rect) -> bool`（2px 容差）、`route_notify::NotificationHandle`（不透明包装，内含系统通知句柄）、`route_notify::register(hwnd) -> Option<NotificationHandle>`、`route_notify::unregister(&NotificationHandle)`；行为：每 tick 判全屏显隐、`WM_POWERBROADCAST` 恢复后重置基线、路由变更消息触发重选（变化即重置基线）。

- [ ] **Step 1:** 写失败测试：矩阵覆盖摆法——与 `rcMonitor` 完全一致为真、最大化工作区矩形（底部少任务栏高度）为假、差 1px 为真、差 3px 为假、不同显示器矩形互不影响。
- [ ] **Step 2:** 运行 `cargo test fullscreen` 确认失败。
- [ ] **Step 3:** 实现 `fullscreen.rs` 纯判定 + 取值层：`GetForegroundWindow`/`GetWindowRect`，`MonitorFromWindow(本窗)` 定显示器，排除本窗与 `#32768` 菜单窗；`route_notify.rs`：上下文为有意泄漏的稳定对象（仅含 `HWND` 值与原子标志），回调只向该 `HWND` `PostMessage(WM_ROUTE_CHANGED)`，不持有状态指针、进程内永不释放该上下文，`unregister` 调 `CancelMibChangeNotify2`（不在回调线程调用）。通知范围仅 `NotifyRouteChange2`，不注册 `NotifyIpInterfaceChange`。
- [ ] **Step 4:** 在 `window.rs` 接线：tick 判全屏→`SW_HIDE`/`SW_SHOWNOACTIVATE`；`WM_POWERBROADCAST` 的 `PBT_APMPOWERRESUMEAUTOMATIC`/`PBT_APMPOWERRESUMESUSPEND`→`sampler.reset()`；自定义路由消息→立即重选并在变化时重置基线。`main.rs` 退出顺序：停定时器→`unregister`→销毁窗口→丢弃状态。
- [ ] **Step 5:** `cargo test` 全绿；测试机验收：全屏视频进入 1s 内隐藏、退出恢复；最大化浏览器不隐藏；副屏全屏不隐藏主屏窗；休眠唤醒后首周期为 0、次周期正常不飙假值；热切网卡后不跳变假速率；触发路由变更后立即退出、重复数次，不崩溃（钉住 Review Focus 的回调竞态条）。
- [ ] **Step 6:** Commit：`git add src/fullscreen.rs src/route_notify.rs src/window.rs src/main.rs && git commit -m "feat: fullscreen hide, power resume and route-change wiring"`

### Task 9: Release 构建、性能实测与全量验收

**Files:**
- Modify: `Cargo.toml`（如需微调 release profile）
- Create: `README.md`
- Create: `docs/verification/acceptance-report.md`

**Interfaces:**
- Consumes: Task 6–8 正式二进制。
- Produces: 实测性能数字、§13 全 11 条验收证据、README（构建/运行/已知限制：IPv4 优先、无法识别以太网型虚拟网卡、多物理默认时 TUN 出口为近似）。

- [ ] **Step 1:** `cargo build --release`，记录 exe 大小（目标 ≤5 MB）；`target/release/` 产物即交付物，确认双击可运行、二次启动只留一个窗。
- [ ] **Step 2:** 性能实测写入报告：启动前后时间戳差（目标 <500 ms）、静置运行 60 秒后任务管理器工作集/私有内存（目标 ≤20 MB）、60 秒 CPU 采样均值（目标 <0.1%）。PowerShell 参考：`(Get-Process NetSpeedLite).WorkingSet64`、`.PrivateMemorySize64`，CPU 用 `Get-Counter '\Process\NetSpeedLite\% Processor Time'` 采样。
- [ ] **Step 3:** 按设计 §13 第 1–11 条逐条验收并把证据（现象/数值/截图名）写进 acceptance-report.md；第 10 条含 TUN 开关各一次，第 2 条与任务管理器物理网卡同口径对比；发现阻断问题只修阻断项并在本报告注明返工记录。
- [ ] **Step 4:** 写 README：简介、测试机要求（Win11 x64、Rust MSVC）、构建与运行命令、配置与自启说明、已知限制三条。
- [ ] **Step 5:** Commit：`git add Cargo.toml README.md docs/verification/acceptance-report.md && git commit -m "docs: record V1 release measurement and acceptance"`
