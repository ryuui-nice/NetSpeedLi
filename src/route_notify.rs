//! 路由变化通知：回调只向主窗口 PostMessage，不持有状态裸指针。
//! 通知范围定版为仅 NotifyRouteChange2；接口状态变化由每秒重新选路兜底。
//! 回调上下文采用进程生命周期稳定对象（有意泄漏）：不依赖
//! CancelMibChangeNotify2 的返回值释放内存，从构造上排除注销竞态 UAF。

use std::sync::atomic::{AtomicU32, Ordering};

#[cfg(windows)]
use std::sync::OnceLock;

#[cfg(windows)]
#[derive(Clone, Copy)]
pub struct NotificationHandle(windows::Win32::Foundation::HANDLE);

// HANDLE 底层为裸指针；句柄仅在 UI 线程经状态锁存取与注销，安全地视为 Send。
#[cfg(windows)]
unsafe impl Send for NotificationHandle {}

#[cfg(not(windows))]
pub struct NotificationHandle;

#[cfg(windows)]
struct RouteCtx {
    hwnd_value: usize,
    fired: AtomicU32,
}

#[cfg(windows)]
static MESSAGE_ID: OnceLock<u32> = OnceLock::new();

pub fn message_id() -> u32 {
    #[cfg(windows)]
    {
        *MESSAGE_ID.get_or_init(|| unsafe {
            let name: Vec<u16> = "NetSpeedLite.RouteChanged"
                .encode_utf16()
                .chain([0])
                .collect();
            windows::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(
                windows::core::PCWSTR(name.as_ptr()),
            )
        })
    }
    #[cfg(not(windows))]
    {
        0
    }
}

#[cfg(windows)]
unsafe extern "system" fn on_route_change(
    ctx: *const std::ffi::c_void,
    _row: *const windows::Win32::NetworkManagement::IpHelper::MIB_IPFORWARD_ROW2,
    _notification_type: windows::Win32::NetworkManagement::IpHelper::MIB_NOTIFICATION_TYPE,
) {
    if ctx.is_null() {
        return;
    }
    let c = &*(ctx as *const RouteCtx);
    c.fired.fetch_add(1, Ordering::Relaxed);
    let hwnd = windows::Win32::Foundation::HWND(c.hwnd_value as *mut std::ffi::c_void);
    let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
        hwnd,
        message_id(),
        windows::Win32::Foundation::WPARAM(0),
        windows::Win32::Foundation::LPARAM(0),
    );
}

#[cfg(windows)]
pub fn register(
    hwnd: windows::Win32::Foundation::HWND,
) -> Option<NotificationHandle> {
    use windows::Win32::{
        Foundation::HANDLE,
        NetworkManagement::IpHelper::NotifyRouteChange2,
        Networking::WinSock::AF_UNSPEC,
    };

    // 堆分配后有意泄漏：回调上下文进程内不释放（见模块文档）。
    let ctx: &'static RouteCtx = Box::leak(Box::new(RouteCtx {
        hwnd_value: hwnd.0 as usize,
        fired: AtomicU32::new(0),
    }));
    let mut handle = HANDLE::default();
    let err = unsafe {
        NotifyRouteChange2(
            AF_UNSPEC,
            Some(on_route_change),
            ctx as *const RouteCtx as *const std::ffi::c_void,
            false,
            &mut handle,
        )
    };
    if err.0 != 0 {
        eprintln!("NotifyRouteChange2 failed: WIN32_ERROR={}", err.0);
        return None;
    }
    Some(NotificationHandle(handle))
}

#[cfg(not(windows))]
pub fn register(_hwnd: usize) -> Option<NotificationHandle> {
    None
}

pub fn unregister(handle: &NotificationHandle) {
    #[cfg(windows)]
    {
        let _ = unsafe {
            windows::Win32::NetworkManagement::IpHelper::CancelMibChangeNotify2(handle.0)
        };
        // 注意：这里不释放回调上下文（RouteCtx 已泄漏），靠进程退出回收。
    }
    #[cfg(not(windows))]
    {
        let _ = handle;
    }
}
