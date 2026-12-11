//! 悬浮窗口：样式、拖动、1 秒采样刷新、GDI 双缓冲绘制、DPI 重排。
//! 菜单与持久化（Task 7）、全屏/通知接线（Task 8）不在此模块。

use crate::config::AppConfig;

/// 启动尺寸决策（纯函数）：有已保存尺寸且 DPI 与当前一致时沿用保存值；
/// DPI 变化后按当前 DPI 重新测量，避免旧像素尺寸装新字号导致裁剪。
pub fn startup_window_size(
    cfg: &AppConfig,
    current_dpi: u32,
    measured: (i32, i32),
) -> (i32, i32) {
    let has_saved = cfg.width > 0 && cfg.height > 0;
    let dpi_mismatch = cfg.dpi != 0 && cfg.dpi != current_dpi;
    if has_saved && !dpi_mismatch {
        (cfg.width as i32, cfg.height as i32)
    } else {
        measured
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_size_kept_when_dpi_matches() {
        let mut cfg = AppConfig::default();
        cfg.width = 260;
        cfg.height = 120;
        cfg.dpi = 96;
        assert_eq!(startup_window_size(&cfg, 96, (320, 140)), (260, 120));
    }

    #[test]
    fn dpi_mismatch_remeasures() {
        let mut cfg = AppConfig::default();
        cfg.width = 260;
        cfg.height = 120;
        cfg.dpi = 96;
        assert_eq!(startup_window_size(&cfg, 144, (390, 180)), (390, 180));
    }

    #[test]
    fn legacy_zero_dpi_keeps_saved_size() {
        let mut cfg = AppConfig::default();
        cfg.width = 260;
        cfg.height = 120;
        // cfg.dpi == 0 表示旧配置从未记录 DPI
        assert_eq!(startup_window_size(&cfg, 144, (390, 180)), (260, 120));
    }

    #[test]
    fn no_saved_size_uses_measured() {
        let cfg = AppConfig::default();
        assert_eq!(startup_window_size(&cfg, 96, (300, 130)), (300, 130));
    }
}

#[cfg(not(windows))]
pub fn run(_config: AppConfig) -> std::io::Result<()> {
    Ok(())
}

#[cfg(windows)]
mod imp {
    use super::AppConfig;
    use std::{
        path::PathBuf,
        sync::{Mutex, OnceLock},
        time::Instant,
    };
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::{
                COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
            },
            Graphics::Gdi::{
                BeginPaint, BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC,
                CreateFontW, CreateRoundRectRgn, CreateSolidBrush, DeleteDC, DeleteObject,
                EndPaint, EnumDisplayMonitors, FillRgn, GetDC, GetMonitorInfoW,
                InvalidateRect,
                GetTextExtentPoint32W, GetTextMetricsW, MONITOR_DEFAULTTONEAREST,
                MONITOR_DEFAULTTOPRIMARY, MONITORINFOEXW,
                MonitorFromPoint, MonitorFromWindow, ReleaseDC, SelectObject,
                SetBkMode, SetTextColor, TextOutW, HDC, HFONT, MONITORINFO, PAINTSTRUCT,
                SRCCOPY, TEXTMETRICW, TRANSPARENT,
            },
            System::LibraryLoader::GetModuleHandleW,
            UI::{
                HiDpi::{GetDpiForMonitor, GetDpiForSystem, GetDpiForWindow, MDT_EFFECTIVE_DPI},
                WindowsAndMessaging::*,
            },
        },
    };
    use crate::{
        autostart,
        config::{self, clamp_opacity},
        fullscreen,
        network,
        route_notify,
        placement::{clamp_whole_window, Rect as PrepRect},
        sampler::{CounterSample, RateSampler},
        text_format::format_speed,
    };

    /// HFONT 本身非 Send；句柄只在 UI 线程经 Mutex 访问，包装为 Send 的新类型。
    #[derive(Clone, Copy)]
    struct FontHandle(HFONT);
    unsafe impl Send for FontHandle {}

    struct AppState {
        cfg: AppConfig,
        config_path: PathBuf,
        sampler: RateSampler,
        down_text: String,
        up_text: String,
        font: Option<FontHandle>,
        dpi: u32,
        route_handle: Option<route_notify::NotificationHandle>,
    }

    static STATE: OnceLock<Mutex<AppState>> = OnceLock::new();

    fn state() -> &'static Mutex<AppState> {
        STATE.get_or_init(|| {
            Mutex::new(AppState {
                cfg: AppConfig::default(),
                config_path: PathBuf::new(),
                sampler: RateSampler::new(),
                down_text: "0 B/s".to_string(),
                up_text: "0 B/s".to_string(),
                font: None,
                dpi: 96,
                route_handle: None,
            })
        })
    }

    fn lock_state() -> std::sync::MutexGuard<'static, AppState> {
        state().lock().expect("AppState mutex poisoned")
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn leak_wide(s: &str) -> &'static [u16] {
        Box::leak(wide(s).into_boxed_slice())
    }

    unsafe fn create_font(dpi: u32) -> HFONT {
        let height = (((dpi as i32) * 14) / 96).max(8);
        let name = wide("Segoe UI");
        CreateFontW(
            -height, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, PCWSTR(name.as_ptr()),
        )
    }

    unsafe fn measure_default_size(dpi: u32) -> (i32, i32) {
        let font = create_font(dpi);
        let dc = GetDC(None);
        let old = SelectObject(dc, font);
        let text = wide("↓ 999.9 MB/s");
        let mut size = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &text, &mut size);
        let mut tm = TEXTMETRICW::default();
        let _ = GetTextMetricsW(dc, &mut tm);
        let _ = SelectObject(dc, old);
        let _ = DeleteObject(font);
        let _ = ReleaseDC(None, dc);
        let pad_x = (((dpi as i32) * 12) / 96).max(6);
        let pad_y = (((dpi as i32) * 8) / 96).max(4);
        let line_gap = (((dpi as i32) * 6) / 96).max(2);
        (size.cx + 2 * pad_x, tm.tmHeight * 2 + line_gap + 2 * pad_y)
    }

    fn to_prep(r: RECT) -> PrepRect {
        PrepRect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }

    unsafe fn primary_work_area() -> PrepRect {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut info).as_bool() {
            to_prep(info.rcWork)
        } else {
            PrepRect { left: 0, top: 0, right: 1920, bottom: 1040 }
        }
    }

    unsafe fn work_areas() -> Vec<PrepRect> {
        unsafe extern "system" fn enum_proc(
            monitor: windows::Win32::Graphics::Gdi::HMONITOR,
            _dc: HDC,
            _clip: *mut RECT,
            lp: LPARAM,
        ) -> windows::Win32::Foundation::BOOL {
            let areas = &mut *(lp.0 as *mut Vec<PrepRect>);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut info).as_bool() {
                let r = info.rcWork;
                areas.push(PrepRect { left: r.left, top: r.top, right: r.right, bottom: r.bottom });
            }
            windows::Win32::Foundation::TRUE
        }
        let mut areas: Vec<PrepRect> = Vec::new();
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_proc),
            LPARAM(&mut areas as *mut Vec<PrepRect> as isize),
        );
        areas
    }

    fn sample_tick() {
        let mut rate: Option<(u64, u64)> = None;
        let candidates = network::load_candidates();
        if let Some(sel) = network::select_interface(&candidates) {
            if let Some((inn, out)) = network::load_counter(sel.interface_luid) {
                let mut st = lock_state();
                rate = st.sampler.rate(
                    sel.interface_luid,
                    CounterSample { in_octets: inn, out_octets: out, at: Instant::now() },
                );
            }
        }
        let (down, up) = rate.unwrap_or((0, 0));
        let mut st = lock_state();
        st.down_text = format_speed(down);
        st.up_text = format_speed(up);
    }

    unsafe fn paint(hwnd: HWND) {
        let mut ps = PAINTSTRUCT::default();
        let screen_dc = BeginPaint(hwnd, &mut ps);
        let mut crect = RECT::default();
        let _ = GetClientRect(hwnd, &mut crect);
        let (w, h) = (crect.right - crect.left, crect.bottom - crect.top);
        if w > 0 && h > 0 {
            let (down, up, font, dpi) = {
                let st = lock_state();
                (st.down_text.clone(), st.up_text.clone(), st.font, st.dpi)
            };
            let mem = CreateCompatibleDC(screen_dc);
            let bmp = CreateCompatibleBitmap(screen_dc, w, h);
            let old_bmp = SelectObject(mem, bmp);

            let brush = CreateSolidBrush(COLORREF(0x0020_2124));
            let radius = (((dpi as i32) * 10) / 96).clamp(4, 24);
            let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, radius, radius);
            let _ = FillRgn(mem, rgn, brush);
            let _ = DeleteObject(rgn);
            let _ = DeleteObject(brush);

            if let Some(f) = font {
                let _ = SelectObject(mem, f.0);
            }
            let _ = SetBkMode(mem, TRANSPARENT);
            let _ = SetTextColor(mem, COLORREF(0x00FF_FFFF));
            let pad_x = (((dpi as i32) * 12) / 96).max(6);
            let pad_y = (((dpi as i32) * 8) / 96).max(4);
            let line_h = (((dpi as i32) * 20) / 96).max(14);
            let line1 = wide(&format!("↓ {down}"));
            let line2 = wide(&format!("↑ {up}"));
            let _ = TextOutW(mem, pad_x, pad_y, &line1);
            let _ = TextOutW(mem, pad_x, pad_y + line_h, &line2);

            let _ = BitBlt(screen_dc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
            let _ = SelectObject(mem, old_bmp);
            let _ = DeleteObject(bmp);
            let _ = DeleteDC(mem);
        }
        let _ = EndPaint(hwnd, &ps);
    }

    const ID_LOCK: usize = 1101;
    const ID_AUTOSTART: usize = 1102;
    const ID_EXIT: usize = 1103;
    const OPACITY_IDS: [usize; 4] = [1201, 1202, 1203, 1204];
    const OPACITY_VALUES: [u8; 4] = [50, 70, 85, 100];

    fn current_config_path() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("NetSpeedLite").join("config.toml")
    }

    fn try_save(cfg: &AppConfig, path: &std::path::Path) -> bool {
        match config::save_atomic(path, cfg) {
            Ok(()) => true,
            Err(e) => {
                eprintln!("netspeedlite: save config failed: {e}");
                false
            }
        }
    }

    fn screen_point_from_lparam(lparam: LPARAM) -> POINT {
        POINT {
            x: ((lparam.0 & 0xffff) as u16) as i16 as i32,
            y: (((lparam.0 >> 16) & 0xffff) as u16) as i16 as i32,
        }
    }

    unsafe fn show_menu(hwnd: HWND, pt: POINT) {
        let previous_foreground = GetForegroundWindow();
        let (locked, opacity, autostart_on) = {
            let st = lock_state();
            (st.cfg.locked, st.cfg.opacity_percent, st.cfg.autostart)
        };

        let Ok(menu) = CreatePopupMenu() else { return };
        let Ok(submenu) = CreatePopupMenu() else {
            let _ = DestroyMenu(menu);
            return;
        };

        for (i, value) in OPACITY_VALUES.iter().enumerate() {
            let label = wide(&format!("{value}%"));
            let flags = if opacity == *value { MF_STRING | MF_CHECKED } else { MF_STRING };
            let _ = AppendMenuW(submenu, flags, OPACITY_IDS[i], PCWSTR(label.as_ptr()));
        }
        let opacity_label = wide("透明度");
        let _ = AppendMenuW(menu, MF_POPUP, submenu.0 as usize, PCWSTR(opacity_label.as_ptr()));

        let lock_flags = if locked { MF_STRING | MF_CHECKED } else { MF_STRING };
        let lock_label = wide("锁定位置");
        let _ = AppendMenuW(menu, lock_flags, ID_LOCK, PCWSTR(lock_label.as_ptr()));

        let start_flags = if autostart_on { MF_STRING | MF_CHECKED } else { MF_STRING };
        let start_label = wide("开机启动");
        let _ = AppendMenuW(menu, start_flags, ID_AUTOSTART, PCWSTR(start_label.as_ptr()));

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let exit_label = wide("退出");
        let _ = AppendMenuW(menu, MF_STRING, ID_EXIT, PCWSTR(exit_label.as_ptr()));

        // 菜单弹出期间临时成为前台；关闭后尝试恢复（受系统前台规则限制，
        // 行为验收见设计 §13 第 4 条：不持续抢占、输入不中断）。
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenuEx(
            menu,
            (TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RIGHTBUTTON).0,
            pt.x,
            pt.y,
            hwnd,
            None,
        );
        if !previous_foreground.0.is_null() {
            let _ = SetForegroundWindow(previous_foreground);
        }
        let _ = DestroyMenu(menu);
        let _ = DestroyMenu(submenu);
    }

    unsafe fn handle_command(hwnd: HWND, id: usize) {
        // 先快照，释放锁后做文件/注册表 IO，避免持锁跨越慢操作。
        let (old_cfg, path) = {
            let st = lock_state();
            (st.cfg.clone(), st.config_path.clone())
        };

        if id == ID_EXIT {
            let _ = try_save(&old_cfg, &path);
            let _ = DestroyWindow(hwnd);
            return;
        }

        if id == ID_LOCK || OPACITY_IDS.contains(&id) {
            let mut new_cfg = old_cfg.clone();
            let mut new_opacity: Option<u8> = None;
            if id == ID_LOCK {
                new_cfg.locked = !new_cfg.locked;
            } else {
                let idx = OPACITY_IDS.iter().position(|&x| x == id).unwrap();
                new_cfg.opacity_percent = OPACITY_VALUES[idx];
                new_opacity = Some(new_cfg.opacity_percent);
            }
            if try_save(&new_cfg, &path) {
                let mut st = lock_state();
                st.cfg = new_cfg;
                drop(st);
                if let Some(v) = new_opacity {
                    let alpha = ((clamp_opacity(v) as u32 * 255) / 100) as u8;
                    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
                }
            }
            // 保存失败：内存状态保持不变即回滚，菜单下次弹出状态自洽。
            return;
        }

        if id == ID_AUTOSTART {
            let want = !old_cfg.autostart;
            let exe_path = std::env::current_exe().unwrap_or_default();
            match autostart::set_enabled(&exe_path, want) {
                Ok(()) => {
                    let mut new_cfg = old_cfg.clone();
                    new_cfg.autostart = want;
                    if try_save(&new_cfg, &path) {
                        lock_state().cfg = new_cfg;
                    } else {
                        // 配置落盘失败：回滚注册表，保持一致。
                        let _ = autostart::set_enabled(&exe_path, old_cfg.autostart);
                    }
                }
                Err(e) => {
                    // 注册表失败：不改勾选状态，仅记日志（V1 不弹错误框）。
                    eprintln!("netspeedlite: set autostart={want} failed: {e}");
                }
            }
        }
    }

    unsafe fn monitor_device_name(hwnd: HWND) -> String {
        // 必须用 W 版扩展结构体（104 字节）配 GetMonitorInfoW；
        // 误用 A 版（72 字节）会校验失败或栈溢出（终审复核发现并修复）。
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFOEXW {
            monitorInfo: MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFOEXW>() as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut info.monitorInfo).as_bool() {
            let end = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
            String::from_utf16_lossy(&info.szDevice[..end])
        } else {
            String::new()
        }
    }

    /// 指定点所在显示器的有效 DPI（用于启动定尺寸；取不到时回退系统 DPI）。
    unsafe fn dpi_at_point(x: i32, y: i32, fallback: u32) -> u32 {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (0u32, 0u32);
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx > 0 {
            dx
        } else {
            fallback
        }
    }

    /// 把当前窗体矩形按当前工作区重新钳制（运行期显示器变化时调用）。
    unsafe fn reclamp_window(hwnd: HWND) {
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_err() {
            return;
        }
        let areas = work_areas();
        if areas.is_empty() {
            return;
        }
        let cur = to_prep(r);
        let clamped = clamp_whole_window(cur, &areas);
        if clamped != cur {
            let _ = SetWindowPos(
                hwnd,
                None,
                clamped.left,
                clamped.top,
                clamped.width(),
                clamped.height(),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    unsafe extern "system" fn wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_DESTROY => {
                // 退出顺序：停定时器 -> 注销路由通知 -> 释放字体等状态。
                let _ = KillTimer(hwnd, 1);
                let handle = { lock_state().route_handle.take() };
                if let Some(h) = &handle {
                    route_notify::unregister(h);
                }
                {
                    let mut st = lock_state();
                    if let Some(f) = st.font.take() {
                        let _ = DeleteObject(f.0);
                    }
                }
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_POWERBROADCAST => {
                let ev = wparam.0 as u32;
                if ev == PBT_APMRESUMEAUTOMATIC || ev == PBT_APMRESUMESUSPEND {
                    let mut st = lock_state();
                    st.sampler.reset();
                    st.down_text = "0 B/s".to_string();
                    st.up_text = "0 B/s".to_string();
                    drop(st);
                    let _ = InvalidateRect(hwnd, None, true);
                }
                LRESULT(1)
            }
            WM_TIMER => {
                if fullscreen::foreground_is_fullscreen(hwnd) {
                    if IsWindowVisible(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                } else {
                    if !IsWindowVisible(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    }
                    sample_tick();
                    let _ = InvalidateRect(hwnd, None, true);
                }
                LRESULT(0)
            }
            WM_NCHITTEST => {
                let locked = lock_state().cfg.locked;
                LRESULT(if locked { HTCLIENT } else { HTCAPTION } as isize)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            // 三条右键路径全覆盖（Spike 1 发现：全窗 HTCAPTION 时右键走非客户区）：
            WM_RBUTTONUP => {
                let mut pt = screen_point_from_lparam(lparam);
                let _ = ClientToScreen(hwnd, &mut pt);
                show_menu(hwnd, pt);
                LRESULT(0)
            }
            WM_NCRBUTTONUP => {
                show_menu(hwnd, screen_point_from_lparam(lparam));
                LRESULT(0)
            }
            WM_CONTEXTMENU => {
                let mut pt = screen_point_from_lparam(lparam);
                if pt.x == -1 && pt.y == -1 {
                    let _ = GetCursorPos(&mut pt);
                }
                show_menu(hwnd, pt);
                LRESULT(0)
            }
            WM_COMMAND => {
                handle_command(hwnd, (wparam.0 & 0xffff) as usize);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                paint(hwnd);
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let dpi = ((wparam.0 >> 16) & 0xffff) as u32;
                let suggested = *(lparam.0 as *const RECT);
                let devname = monitor_device_name(hwnd);
                {
                    let mut st = lock_state();
                    if let Some(old) = st.font.take() {
                        let _ = DeleteObject(old.0);
                    }
                    st.font = Some(FontHandle(create_font(dpi)));
                    st.dpi = dpi;
                    st.cfg.dpi = dpi;
                    st.cfg.monitor_id = devname;
                }
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                reclamp_window(hwnd);
                // 落盘新 DPI/几何，避免下个会话用旧像素尺寸装新字号。
                let mut r2 = RECT::default();
                let _ = GetWindowRect(hwnd, &mut r2);
                let snapshot = {
                    let mut st = lock_state();
                    st.cfg.x = r2.left;
                    st.cfg.y = r2.top;
                    st.cfg.width = (r2.right - r2.left).max(0) as u32;
                    st.cfg.height = (r2.bottom - r2.top).max(0) as u32;
                    (st.cfg.clone(), st.config_path.clone())
                };
                let _ = try_save(&snapshot.0, &snapshot.1);
                LRESULT(0)
            }
            WM_DISPLAYCHANGE => {
                // 分辨率变化/显示器热插拔：运行期重新钳制整窗可见。
                reclamp_window(hwnd);
                LRESULT(0)
            }
            WM_EXITSIZEMOVE => {
                let mut r = RECT::default();
                let _ = GetWindowRect(hwnd, &mut r);
                let devname = monitor_device_name(hwnd);
                let snapshot = {
                    let mut st = lock_state();
                    st.cfg.x = r.left;
                    st.cfg.y = r.top;
                    st.cfg.width = (r.right - r.left).max(0) as u32;
                    st.cfg.height = (r.bottom - r.top).max(0) as u32;
                    st.cfg.dpi = st.dpi;
                    st.cfg.monitor_id = devname;
                    (st.cfg.clone(), st.config_path.clone())
                };
                let _ = try_save(&snapshot.0, &snapshot.1);
                LRESULT(0)
            }
            _ if route_notify::message_id() != 0 && msg == route_notify::message_id() => {
                // 路由已变更：立即重选并采样；接口变化时 sampler 按 LUID 变化自动重置基线。
                sample_tick();
                let _ = InvalidateRect(hwnd, None, true);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub fn run(cfg: AppConfig) -> std::io::Result<()> {
        unsafe {
            let system_dpi = {
                let d = GetDpiForSystem();
                if d == 0 { 96 } else { d }
            };
            let measured = measure_default_size(system_dpi);
            // 定尺寸用窗口落点所在显示器的 DPI，而不是主屏系统 DPI：
            // 副屏缩放不同时按主屏定尺寸会与副屏字号不匹配而裁字。
            let target_dpi = if cfg.width > 0 && cfg.height > 0 {
                dpi_at_point(cfg.x, cfg.y, system_dpi)
            } else {
                system_dpi
            };
            let measured = if target_dpi != system_dpi {
                measure_default_size(target_dpi)
            } else {
                measured
            };
            let (width, height) = super::startup_window_size(&cfg, target_dpi, measured);
            let mut rect = if cfg.width > 0 && cfg.height > 0 {
                PrepRect { left: cfg.x, top: cfg.y, right: cfg.x + width, bottom: cfg.y + height }
            } else {
                let work = primary_work_area();
                let margin = (((system_dpi as i32) * 16) / 96).max(4);
                let right = work.right - margin;
                let bottom = work.bottom - margin;
                PrepRect {
                    left: right - width,
                    top: bottom - height,
                    right,
                    bottom,
                }
            };
            let areas = work_areas();
            if !areas.is_empty() {
                rect = clamp_whole_window(rect, &areas);
            }

            {
                let mut st = lock_state();
                st.cfg = cfg.clone();
                st.config_path = current_config_path();
                st.dpi = system_dpi;
            }

            let instance: HINSTANCE =
                GetModuleHandleW(None).expect("GetModuleHandleW failed").into();
            let class_name = leak_wide("NetSpeedLiteWindow");
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                hInstance: instance,
                lpfnWndProc: Some(wndproc),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            if RegisterClassW(&wc) == 0 {
                return Err(std::io::Error::last_os_error());
            }

            let title = leak_wide("NetSpeedLite");
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                PCWSTR(class_name.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                rect.left,
                rect.top,
                width,
                height,
                None,
                None,
                instance,
                None,
            )
            .map_err(|_| std::io::Error::last_os_error())?;

            let alpha = ((clamp_opacity(cfg.opacity_percent) as u32 * 255) / 100) as u8;
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);

            {
                let dpi = GetDpiForWindow(hwnd);
                let mut st = lock_state();
                st.dpi = if dpi == 0 { system_dpi } else { dpi };
                st.font = Some(FontHandle(create_font(st.dpi)));
                st.cfg.dpi = st.dpi;
                st.cfg.monitor_id = monitor_device_name(hwnd);
            }

            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetTimer(hwnd, 1, 1000, None);
            if let Some(h) = route_notify::register(hwnd) {
                lock_state().route_handle = Some(h);
            }
            sample_tick();
            let _ = InvalidateRect(hwnd, None, true);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            Ok(())
        }
    }
}

#[cfg(windows)]
pub use imp::run;
