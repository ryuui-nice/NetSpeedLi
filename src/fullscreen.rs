//! 全屏检测：纯矩形判定 + 平台取值层。
use crate::placement::Rect;

pub fn is_fullscreen_rect(win: Rect, monitor: Rect) -> bool {
    // 矩形必须以 2 物理像素容差覆盖目标显示器完整显示区（rcMonitor）。
    win.left <= monitor.left + 2
        && win.top <= monitor.top + 2
        && win.right >= monitor.right - 2
        && win.bottom >= monitor.bottom - 2
}

#[cfg(windows)]
pub fn foreground_is_fullscreen(
    own: windows::Win32::Foundation::HWND,
) -> bool {
    use windows::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        },
        UI::WindowsAndMessaging::{
            GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GWL_STYLE,
        },
    };

    fn to_prep(r: RECT) -> Rect {
        Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }

    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg == own {
            return false;
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(fg, &mut class);
        if len > 0 {
            let class_name = String::from_utf16_lossy(&class[..len as usize]);
            // 菜单窗口与桌面外壳（Win+D/点桌面后前台）覆盖整屏但不是全屏应用。
            if class_name == "#32768" || is_desktop_class(&class_name) {
                return false;
            }
        }
        let mut rect = RECT::default();
        if GetWindowRect(fg, &mut rect).is_err() {
            return false;
        }
        let mon = MonitorFromWindow(own, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut info).as_bool() {
            return false;
        }
        let win_prep = to_prep(rect);
        let mon_prep = to_prep(info.rcMonitor);
        // 最大化样式的普通窗口仅在任务栏自动隐藏且矩形外溢时放行（见纯函数注释）；
        // 精确整屏的全屏窗口（哪怕带 WS_MAXIMIZE，如 Chrome F11）仍判全屏。
        let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
        if maximized_is_normal_window(style, taskbar_autohide_active(), win_prep, mon_prep) {
            return false;
        }
        is_fullscreen_rect(win_prep, mon_prep)
    }
}

pub fn is_maximized_style(style: u32) -> bool {
    // WS_MAXIMIZE = 0x0100_0000。最大化普通窗口（任务栏自动隐藏时覆盖整屏）
    // 不是全屏应用；真全屏视频/游戏通常为 WS_POPUP，不带此位。
    style & 0x0100_0000 != 0
}

pub fn is_desktop_class(class_name: &str) -> bool {
    matches!(class_name, "Progman" | "WorkerW")
}

pub fn rect_overshoots_monitor(win: Rect, monitor: Rect) -> bool {
    win.left < monitor.left - 2
        || win.top < monitor.top - 2
        || win.right > monitor.right + 2
        || win.bottom > monitor.bottom + 2
}

/// 最大化样式窗口何时应视作普通窗口而非全屏：
/// 仅当任务栏处于自动隐藏（此时最大化窗口无任务栏预留、矩形外溢覆盖整屏）
/// 且其矩形外溢出显示器时。精确整屏的 F11 窗口即使带 WS_MAXIMIZE 也仍算全屏。
pub fn maximized_is_normal_window(
    style: u32,
    taskbar_autohide: bool,
    win: Rect,
    monitor: Rect,
) -> bool {
    is_maximized_style(style) && taskbar_autohide && rect_overshoots_monitor(win, monitor)
}

#[cfg(windows)]
fn taskbar_autohide_active() -> bool {
    use windows::{
        core::PCWSTR,
        Win32::UI::{
            Shell::{ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage},
            WindowsAndMessaging::FindWindowW,
        },
    };
    unsafe {
        let class: Vec<u16> = "Shell_TrayWnd".encode_utf16().chain([0]).collect();
        let Ok(hwnd) = FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) else {
            return false;
        };
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            ..Default::default()
        };
        let state = SHAppBarMessage(ABM_GETSTATE, &mut abd);
        state & (ABS_AUTOHIDE as usize) != 0
    }
}

#[cfg(not(windows))]
pub fn foreground_is_fullscreen(_own: usize) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }

    #[test]
    fn exact_monitor_rect_is_fullscreen() {
        let mon = r(0, 0, 1920, 1080);
        assert!(is_fullscreen_rect(mon, mon));
    }

    #[test]
    fn maximized_work_area_is_not_fullscreen() {
        // 最大化窗口只覆盖工作区，底部少了任务栏高度，不应触发隐藏。
        let mon = r(0, 0, 1920, 1080);
        assert!(!is_fullscreen_rect(r(0, 0, 1920, 1040), mon));
    }

    #[test]
    fn tolerance_two_pixels() {
        let mon = r(0, 0, 1920, 1080);
        assert!(is_fullscreen_rect(r(1, 0, 1919, 1080), mon), "差 1px 应判全屏");
        assert!(!is_fullscreen_rect(r(3, 0, 1917, 1080), mon), "差 3px 不应判全屏");
    }

    #[test]
    fn maximized_style_detected() {
        // WS_MAXIMIZE = 0x0100_0000；普通/全屏 popup 样式不带该位。
        assert!(is_maximized_style(0x0100_0000 | 0x00CF_0000));
        assert!(!is_maximized_style(0x8000_0000 | 0x00CF_0000));
        assert!(!is_maximized_style(0));
    }

    #[test]
    fn desktop_classes_detected() {
        // 桌面外壳类名覆盖整屏但不是全屏应用：Win+D/点桌面时不得误隐藏。
        assert!(is_desktop_class("Progman"));
        assert!(is_desktop_class("WorkerW"));
        assert!(!is_desktop_class("Chrome_WidgetWin_1"));
        assert!(!is_desktop_class("#32768"));
        assert!(!is_desktop_class(""));
    }

    #[test]
    fn maximized_normal_window_only_with_autohide_and_overshoot() {
        let mon = r(0, 0, 1920, 1080);
        let maximized_autohide = r(-8, -8, 1928, 1088); // 自动隐藏时 Chrome 最大化外溢
        let f11_exact = r(0, 0, 1920, 1080);
        // 自动隐藏 + 最大化样式 + 外溢 => 普通最大化窗口，不算全屏
        assert!(maximized_is_normal_window(0x0100_0000, true, maximized_autohide, mon));
        // F11 精确整屏（状态仍可能带 WS_MAXIMIZE）=> 全屏
        assert!(!maximized_is_normal_window(0x0100_0000, false, f11_exact, mon));
        assert!(!maximized_is_normal_window(0x0100_0000, true, f11_exact, mon));
        // 非最大化样式永不由此规则放行
        assert!(!maximized_is_normal_window(0x8000_0000, true, maximized_autohide, mon));
        assert!(rect_overshoots_monitor(maximized_autohide, mon));
        assert!(!rect_overshoots_monitor(f11_exact, mon));
    }

    #[test]
    fn other_monitor_rect_not_fullscreen() {
        let win_on_second = r(1920, 0, 3840, 1080);
        let mon = r(0, 0, 1920, 1080);
        assert!(!is_fullscreen_rect(win_on_second, mon));
        assert!(is_fullscreen_rect(win_on_second, r(1920, 0, 3840, 1080)));
    }
}
