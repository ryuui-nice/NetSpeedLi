# NetSpeedLite

轻量极简的 Windows 桌面悬浮网速工具：一个小窗实时显示当前下载/上传速度，
置顶不抢焦点，可拖动、全屏时自动隐藏，后台常驻几乎不占资源。

- 单个 exe，**无需安装、无需管理员权限、无第三方运行时**；
- 只读取系统网卡计数器统计物理链路流量，不抓包、不联网、不遥测；
- 右键菜单：透明度、锁定位置、开机启动、退出；位置与设置自动记忆。

## 系统要求

Windows 11 x64（开发与验收环境）。当前 Rust 工具链最低支持 Windows 10 /
Server 2016，本工具的目标系统为 Windows 11。

## 构建

需要 Visual Studio Build Tools（C++ 桌面开发工作负载）与 Rust MSVC 工具链：

```bat
cargo build --release
target\release\netspeedlite.exe
```

一键打包脚本（测试 + Release 构建 + 生成 `dist\netspeedlite-v1.0.0-win-x64.zip`，
内含 exe 与本 README）：

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build.ps1
```

在 Linux/macOS 交叉构建机上可用 `scripts/build-package.sh`
（默认目标 `x86_64-pc-windows-gnu`，可用环境变量 `TARGET`/`VERSION` 覆盖）。

## 运行与配置

把 `netspeedlite.exe` 放到一个稳定目录后双击运行。若要使用开机启动，
把文件放在最终位置后再在右键菜单中打开“开机启动”（路径会写入
`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 的 `NetSpeedLite` 值）；
之后移动或删除 exe 会使开机启动失效。

配置文件在 `%LOCALAPPDATA%\NetSpeedLite\config.toml`（窗口位置、透明度、
锁定与自启状态），损坏时会自动备份为 `.bak` 并使用默认值。

卸载：先在菜单中关闭“开机启动”（或删除上述注册表值），退出程序，
再删除 exe 与配置目录即可。

## 已知限制

- **IPv4 优先、只看一个接口**：显示的是按默认路由选定的一块物理网卡的流量，
  不是全机流量之和。IPv4、IPv6 默认路由分属不同网卡时，以 IPv4 为准；
  非默认路由的局域网流量不计入。
- **无法识别所有虚拟网卡**：只按 Windows 接口类型（Loopback/Tunnel/
  PropVirtual）与隧道属性过滤，Wintun/sing-tun 可靠排除；注册为普通以太网
  类型的第三方虚拟网卡不做名称猜测，可能被当作物理网卡选中。
- **多物理网卡时 TUN 出口为近似**：TUN 开启时显示的是过滤后默认指标最低的
  物理接口，通常即隧道底层出口，但不保证在多默认路由场景下恰好正确。
- 显示的流量是物理链路字节数（含协议与隧道封装开销），与应用层净流量略有差异。
- 多显示器测试环境有限：副屏全屏隔离与跨屏 DPI 变化有逻辑覆盖，
  实机双屏补验待完善。

## 开发文档

- 设计：`docs/superpowers/specs/2026-12-11-netspeedlite-v1-design.md`
- 实施计划：`docs/superpowers/plans/2026-12-11-netspeedlite-v1.md`
- 验证记录：`docs/verification/`（Spike 1/2、Task 6–9）
