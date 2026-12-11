//! Spike 1: Win32 置顶不激活窗口验证原型（一次性，不进正式二进制）。
//!
//! 验证对象：WS_EX_TOPMOST|NOACTIVATE|TOOLWINDOW|LAYERED 窗口的
//! 拖动不激活、右键菜单显示/关闭、菜单后焦点恢复行为。
//! 验收流程见 docs/verification/spike1-report.md。

use std::sync::atomic::{AtomicU16, Ordering};

use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, ClientToScreen, CreateSolidBrush, EndPaint, FillRect, InvalidateRect,
            TextOutW, PAINTSTRUCT,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};

static SELECTED: AtomicU16 = AtomicU16::new(0);

fn leak_wide(s: &str) -> &'static [u16] {
    Box::leak(s.encode_utf16().chain([0]).collect::<Vec<u16>>().into_boxed_slice())
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

unsafe fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut ps);

    let mut rect = RECT::default();
    let _ = GetClientRect(hwnd, &mut rect);
    let brush = CreateSolidBrush(COLORREF(0x0020_2020));
    FillRect(dc, &rect, brush);

    let text = match SELECTED.load(Ordering::Relaxed) {
        1001 => "Spike1: 菜单项 A 已选择",
        1002 => "Spike1: 菜单项 B 已选择",
        _ => "Spike1: 拖动此窗 / 右键菜单",
    };
    let line1 = wide(text);
    let _ = TextOutW(dc, 12, 12, &line1);
    let line2 = wide("记事本输入不应受影响");
    let _ = TextOutW(dc, 12, 34, &line2);

    let _ = EndPaint(hwnd, &ps);
}

unsafe fn show_menu(hwnd: HWND, lparam: LPARAM) {
    let previous_foreground = GetForegroundWindow();

    let mut pt = POINT {
        x: ((lparam.0 & 0xffff) as u16) as i16 as i32,
        y: (((lparam.0 >> 16) & 0xffff) as u16) as i16 as i32,
    };
    let _ = ClientToScreen(hwnd, &mut pt);

    let Ok(menu) = CreatePopupMenu() else {
        return;
    };
    let item_a = wide("菜单项 A");
    let item_b = wide("菜单项 B");
    let _ = AppendMenuW(menu, MF_STRING, 1001, PCWSTR(item_a.as_ptr()));
    let _ = AppendMenuW(menu, MF_STRING, 1002, PCWSTR(item_b.as_ptr()));

    // 菜单唯一例外：先成为前台窗口，菜单才能在外部点击时关闭；
    // 关闭后尝试恢复原前台窗口（受系统前台规则限制，不保证成功）。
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
}

unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_NCHITTEST => LRESULT(HTCAPTION as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_RBUTTONUP => {
            show_menu(hwnd, lparam);
            LRESULT(0)
        }
        WM_COMMAND => {
            SELECTED.store((wparam.0 & 0xffff) as u16, Ordering::Relaxed);
            let _ = InvalidateRect(hwnd, None, true);
            LRESULT(0)
        }
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn main() {
    unsafe {
        let instance: HINSTANCE =
            GetModuleHandleW(None).expect("GetModuleHandleW failed").into();
        let class_name = leak_wide("NetSpeedLiteSpike1Window");
        let wc = WNDCLASSW {
            hInstance: instance,
            lpfnWndProc: Some(wndproc),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        let atom = RegisterClassW(&wc);
        assert!(atom != 0, "RegisterClassW failed");

        let title = leak_wide("NetSpeedLite Spike1");
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            100,
            100,
            260,
            120,
            None,
            None,
            instance,
            None,
        )
        .expect("CreateWindowExW failed");

        // 85% 不透明（alpha = 217），与正式设计默认一致。
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 217, LWA_ALPHA);

        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
