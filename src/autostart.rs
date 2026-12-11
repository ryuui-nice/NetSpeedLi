//! 开机自启：当前用户 Run 项读写（不需要管理员权限）。
#![cfg_attr(not(windows), allow(dead_code))]

use std::path::Path;

pub fn run_value_for_path(path: &str) -> String {
    format!("\"{path}\"")
}

#[cfg(not(windows))]
pub fn set_enabled(_path: &Path, _enabled: bool) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "autostart registry is Windows-only",
    ))
}

#[cfg(windows)]
pub fn set_enabled(path: &Path, enabled: bool) -> std::io::Result<()> {
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR},
            System::Registry::*,
        },
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    fn win_err(e: WIN32_ERROR) -> std::io::Error {
        std::io::Error::from_raw_os_error(e.0 as i32)
    }

    unsafe {
        let subkey = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let value_name = wide("NetSpeedLite");
        let mut hkey = HKEY::default();
        let err = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        );
        if err.0 != 0 {
            return Err(win_err(err));
        }

        let result = if enabled {
            let value = run_value_for_path(&path.to_string_lossy());
            let wide_value = wide(&value);
            let bytes =
                std::slice::from_raw_parts(wide_value.as_ptr().cast::<u8>(), wide_value.len() * 2);
            let err = RegSetValueExW(
                hkey,
                PCWSTR(value_name.as_ptr()),
                0,
                REG_SZ,
                Some(bytes),
            );
            if err.0 == 0 { Ok(()) } else { Err(win_err(err)) }
        } else {
            let err = RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr()));
            // 值不存在视为已关闭。
            if err.0 == 0 || err == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                Err(win_err(err))
            }
        };

        let _ = RegCloseKey(hkey);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_value_quotes_plain_path() {
        assert_eq!(
            run_value_for_path(r"C:\Tools\NetSpeedLite\netspeedlite.exe"),
            "\"C:\\Tools\\NetSpeedLite\\netspeedlite.exe\""
        );
    }

    #[test]
    fn run_value_quotes_path_with_spaces() {
        assert_eq!(
            run_value_for_path(r"C:\Program Files\NetSpeedLite\netspeedlite.exe"),
            "\"C:\\Program Files\\NetSpeedLite\\netspeedlite.exe\""
        );
    }
}
