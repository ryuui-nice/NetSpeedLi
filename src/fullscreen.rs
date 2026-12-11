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
        // 最大化普通窗口不是全屏应用（任务栏自动隐藏时它会覆盖整屏，
        // 只按矩形判定会误隐藏悬浮窗）。
        let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
        if is_maximized_style(style) {
            return false;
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
        is_fullscreen_rect(to_prep(rect), to_prep(info.rcMonitor))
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
    fn other_monitor_rect_not_fullscreen() {
        let win_on_second = r(1920, 0, 3840, 1080);
        let mon = r(0, 0, 1920, 1080);
        assert!(!is_fullscreen_rect(win_on_second, mon));
        assert!(is_fullscreen_rect(win_on_second, r(1920, 0, 3840, 1080)));
    }
}
