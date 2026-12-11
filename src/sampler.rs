//! 速率采样：相邻计数差值 / 实际 elapsed；基线重置规则集中在此。
use std::time::{Duration, Instant};

pub const LONG_GAP_RESET: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug)]
pub struct CounterSample {
    pub in_octets: u64,
    pub out_octets: u64,
    pub at: Instant,
}

pub struct RateSampler {
    baseline: Option<(u64, CounterSample)>,
}

impl RateSampler {
    pub fn new() -> Self {
        Self { baseline: None }
    }

    #[allow(dead_code)] // Task 8 电源恢复时接入
    pub fn reset(&mut self) {
        self.baseline = None;
    }

    /// 返回 (下行 B/s, 上行 B/s)；None 表示无基线或本区间已重置（上层显示 0）。
    /// 方向映射：下行 = InOctets 增量，上行 = OutOctets 增量。
    pub fn rate(&mut self, luid: u64, s: CounterSample) -> Option<(u64, u64)> {
        let Some((base_luid, base)) = self.baseline else {
            self.baseline = Some((luid, s));
            return None;
        };
        if base_luid != luid || s.at < base.at {
            self.baseline = Some((luid, s));
            return None;
        }
        let elapsed = s.at.duration_since(base.at);
        if elapsed.is_zero() || elapsed > LONG_GAP_RESET {
            self.baseline = Some((luid, s));
            return None;
        }
        let (Some(d_in), Some(d_out)) = (
            s.in_octets.checked_sub(base.in_octets),
            s.out_octets.checked_sub(base.out_octets),
        ) else {
            self.baseline = Some((luid, s));
            return None;
        };
        self.baseline = Some((luid, s));
        let secs = elapsed.as_secs_f64();
        Some((
            (d_in as f64 / secs).round() as u64,
            (d_out as f64 / secs).round() as u64,
        ))
    }
}

impl Default for RateSampler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(in_octets: u64, out_octets: u64, at: Instant) -> CounterSample {
        CounterSample { in_octets, out_octets, at }
    }

    #[test]
    fn first_sample_baselines() {
        let mut s = RateSampler::new();
        let t0 = Instant::now();
        assert_eq!(s.rate(7, sample(100, 50, t0)), None);
    }

    #[test]
    fn rate_uses_actual_elapsed() {
        let mut s = RateSampler::new();
        let t0 = Instant::now();
        assert_eq!(s.rate(7, sample(1_000_000, 2_000_000, t0)), None);
        // 间隔 2.0s：下行增量 2_000_000 B -> 1_000_000 B/s；上行 1_000_000 -> 500_000
        let r = s.rate(7, sample(3_000_000, 3_000_000, t0 + Duration::from_secs(2)));
        assert_eq!(r, Some((1_000_000, 500_000)));
    }

    #[test]
    fn counter_rollback_resets() {
        let mut s = RateSampler::new();
        let t0 = Instant::now();
        s.rate(7, sample(5_000, 5_000, t0));
        // 任一方向计数回退 => 重置，下一次重新建基线并返回 None
        assert_eq!(s.rate(7, sample(4_999, 6_000, t0 + Duration::from_secs(1))), None);
        // 重置后的样本已成为新基线，下一区间可正常算速率
        let r = s.rate(7, sample(6_999, 6_000, t0 + Duration::from_secs(2)));
        assert_eq!(r, Some((2_000, 0)));
    }

    #[test]
    fn luid_change_resets() {
        let mut s = RateSampler::new();
        let t0 = Instant::now();
        s.rate(7, sample(1_000, 1_000, t0));
        assert_eq!(s.rate(8, sample(9_999, 9_999, t0 + Duration::from_secs(1))), None);
    }

    #[test]
    fn long_gap_resets() {
        let mut s = RateSampler::new();
        let t0 = Instant::now();
        s.rate(7, sample(1_000, 1_000, t0));
        assert_eq!(
            s.rate(7, sample(2_000, 2_000, t0 + Duration::from_secs(11))),
            None,
            "超过 LONG_GAP_RESET 的间隔应重置基线"
        );
    }

    #[test]
    fn zero_elapsed_no_divide() {
        let mut s = RateSampler::new();
        let t0 = Instant::now();
        s.rate(7, sample(1_000, 1_000, t0));
        assert_eq!(s.rate(7, sample(2_000, 2_000, t0)), None);
    }

    #[test]
    fn explicit_reset_clears_baseline() {
        let mut s = RateSampler::new();
        let t0 = Instant::now();
        s.rate(7, sample(1_000, 1_000, t0));
        s.reset();
        assert_eq!(s.rate(7, sample(2_000, 2_000, t0 + Duration::from_secs(1))), None);
    }
}
