//! 速度格式化：二进制进位（1024），KB 以上保留 1 位小数，GB/s 封顶。

pub fn format_speed(bytes_per_sec: u64) -> String {
    const UNITS: [&str; 4] = ["B/s", "KB/s", "MB/s", "GB/s"];
    let mut value = bytes_per_sec as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} B/s", bytes_per_sec)
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_as_integer() {
        assert_eq!(format_speed(0), "0 B/s");
        assert_eq!(format_speed(512), "512 B/s");
        assert_eq!(format_speed(1023), "1023 B/s");
    }

    #[test]
    fn formats_kibibytes_one_decimal() {
        assert_eq!(format_speed(1536), "1.5 KB/s");
        assert_eq!(format_speed(1024), "1.0 KB/s");
    }

    #[test]
    fn formats_mebibytes_one_decimal() {
        assert_eq!(format_speed(13_000_000), "12.4 MB/s");
    }

    #[test]
    fn caps_at_gibibytes() {
        // 2 TiB/s 应封顶显示为 GB/s 量级而不进位到 TB。
        assert!(format_speed(2 * 1024 * 1024 * 1024 * 1024).ends_with("GB/s"));
    }
}
