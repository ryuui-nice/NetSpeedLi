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
        UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowRect},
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
        if len > 0 && String::from_utf16_lossy(&class[..len as usize]) == "#32768" {
            return false; // 菜单窗口本身不算全屏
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
    fn other_monitor_rect_not_fullscreen() {
        let win_on_second = r(1920, 0, 3840, 1080);
        let mon = r(0, 0, 1920, 1080);
        assert!(!is_fullscreen_rect(win_on_second, mon));
        assert!(is_fullscreen_rect(win_on_second, r(1920, 0, 3840, 1080)));
    }
}
