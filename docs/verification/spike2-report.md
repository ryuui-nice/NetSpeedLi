# Spike 2 验证报告 — 网络选路与路由通知

状态：**选路部分通过，通知尾段待补测**

## 测试环境

| 项目 | 值 |
| --- | --- |
| 操作系统版本 | Windows 11（工作机本地操作，具体内部版本未记录） |
| Rust 工具链 / 构建方式 | 预构建 exe（`spike2-network.exe`） |
| 物理网卡（有线/Wi-Fi 型号） | Realtek Gaming 2.5GbE Family Controller |
| V2RayN 版本与 TUN 模式开关方式 | TUN 底层为 sing-tun Tunnel（type=53），用户在 V2RayN 中开关 TUN |
| 任务管理器对照的物理适配器名 | Realtek Gaming 2.5GbE Family Controller（选中接口描述一致） |

接口表共 26 行，包含 WFP/QoS 轻量过滤层实例行与 VMware 虚拟网卡行；
路由按 LUID 关联到基础适配器行，计数行与描述均正确对应。

## 本机已验证（沙盒）

- 选路纯逻辑单元测试 6 项通过：虚拟类型排除（24/131/53 与 TunnelType）、
  IPv4 优先、IPv6 兜底、有效指标最低与平局、指标读取失败排除、无候选返回空。
- Windows 交叉构建通过。

## 实测记录

### 第一次：TUN 关闭

选中接口与计数（完整输出已由用户回传）：

```text
== 默认路由候选 (1 条) ==
  V4 luid=1689399632855040 idx=8 type=6 tunnel=0 up=true routeMetric=256 ifaceMetric=35 effective=291 virtual=false

== 选中接口 = V4 luid=1689399632855040 idx=8 effective=291
  计数#1: desc=Realtek Gaming 2.5GbE Family Controller InOctets=1806156316 OutOctets=828129302
  计数#2: desc=Realtek Gaming 2.5GbE Family Controller InOctets=1806159910 OutOctets=828129692
  2秒增量: down=1797 B/s up=195 B/s（与任务管理器同网卡对照）
```

- [x] 选中接口的描述与任务管理器中的物理适配器一致（Realtek Gaming 2.5GbE）
- [ ] `route print` 对照（未回传；程序内 RouteMetric=256、InterfaceMetric=35、Effective=291 三段自洽， sing-tun 行为 0/0 是读取成功返回 0 而非失败默认）

### 第二次：TUN 开启

```text
== 默认路由候选 (2 条) ==
  V4 luid=1689399632855040 idx=8 type=6 tunnel=0 up=true routeMetric=256 ifaceMetric=35 effective=291 virtual=false
  V4 luid=14918723521478656 idx=15 type=53 tunnel=0 up=true routeMetric=0 ifaceMetric=0 effective=0 virtual=true

== 选中接口 = V4 luid=1689399632855040 idx=8 effective=291
  计数#1: desc=Realtek Gaming 2.5GbE Family Controller InOctets=1806840588 OutOctets=828348122
  计数#2: desc=Realtek Gaming 2.5GbE Family Controller InOctets=1806935651 OutOctets=828362929
```

- [x] sing-tun Tunnel 呈 type=53、up=true、virtual=true，被过滤未选中
- [x] 实际选中底层 Realtek 物理接口，与 TUN 关闭时为同一接口（LUID 相同）
- [x] sing-tun 有效指标为 0（全场最低）仍被过滤排除，证明过滤先于择优

### 路由通知阶段（待补测）

用户回传的两份输出分别截断于等待提示与计数#2，尚缺：等待期间是否切换网络、
按 Enter 后的 `CancelMibChangeNotify2` 返回值、注销前/后回调计数、进程是否正常退出。

- [ ] 切换网络期间程序不崩溃（待补）
- [ ] 按 Enter 后的注销结果行原文（待补）
- [ ] 进程正常退出（待补）

## Go / No-Go（当前）

- 指标读取失败排除：单元测试已钉住；实测无 FAIL 行（两段指标均读取成功），不阻塞。
- TUN 过滤与物理接口选取：**通过**（开启 TUN 时仍选中 Realtek，非 sing-tun）。
- 通知生命周期：待补测尾段输出后判定。
- 结论：暂定，补齐通知尾段后确认 Go 并进入 Task 3。
