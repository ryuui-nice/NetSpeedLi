#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod config;
mod autostart;
mod fullscreen;
mod network;
mod route_notify;
mod placement;
mod sampler;
mod text_format;
mod window;

#[cfg(not(windows))]
fn main() {
    println!("netspeedlite 仅在 Windows 上运行窗口；本机请用 cargo test 验证纯逻辑。");
}

#[cfg(windows)]
fn config_path() -> std::path::PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    base.join("NetSpeedLite").join("config.toml")
}

#[cfg(windows)]
fn main() {
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::GetLastError,
            System::Threading::CreateMutexW,
            UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
        },
    };

    unsafe {
        // 必须在任何窗口创建前声明 Per-Monitor V2（见设计 §10）。
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let mutex_name: Vec<u16> = "NetSpeedLiteSingleInstance"
            .encode_utf16()
            .chain([0])
            .collect();
        let _mutex = match CreateMutexW(None, true, PCWSTR(mutex_name.as_ptr())) {
            Ok(handle) => handle,
            Err(e) => {
                eprintln!("CreateMutexW failed: {e}");
                return;
            }
        };
        if GetLastError()
            == windows::Win32::Foundation::ERROR_ALREADY_EXISTS
        {
            return; // 已有实例在运行，二次启动直接退出。
        }

        let cfg = config::load(&config_path());
        if let Err(e) = window::run(cfg) {
            eprintln!("netspeedlite failed: {e}");
            std::process::exit(1);
        }
    }
}
