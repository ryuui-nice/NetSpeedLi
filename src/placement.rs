//! 窗口位置合法化（纯函数，物理像素坐标）。
//! 合同：窗口尺寸不大于目标工作区时，保证整窗位于该工作区内；
//! 窗口大于工作区时按定义左上对齐（合同外情形，见测试）。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(self) -> i32 {
        self.right - self.left
    }
    pub fn height(self) -> i32 {
        self.bottom - self.top
    }
}

fn overlap_area(win: Rect, area: Rect) -> i64 {
    let w = (win.right.min(area.right) - win.left.max(area.left)).max(0) as i64;
    let h = (win.bottom.min(area.bottom) - win.top.max(area.top)).max(0) as i64;
    w * h
}

fn center_dist2(a: Rect, b: Rect) -> i64 {
    let ax = (a.left + a.right) as i64;
    let ay = (a.top + a.bottom) as i64;
    let bx = (b.left + b.right) as i64;
    let by = (b.top + b.bottom) as i64;
    (ax - bx) * (ax - bx) + (ay - by) * (ay - by)
}

pub fn clamp_whole_window(win: Rect, work_areas: &[Rect]) -> Rect {
    let Some(first) = work_areas.first() else {
        return win;
    };
    // 目标工作区：重叠面积最大者；无重叠时取中心距离最近者。
    let mut target = *first;
    let mut best_overlap = overlap_area(win, target);
    let mut best_dist = center_dist2(win, target);
    for area in &work_areas[1..] {
        let ov = overlap_area(win, *area);
        let d = center_dist2(win, *area);
        if ov > best_overlap || (ov == best_overlap && d < best_dist) {
            target = *area;
            best_overlap = ov;
            best_dist = d;
        }
    }

    let (w, h) = (win.width(), win.height());
    if w <= target.width() && h <= target.height() {
        let left = win.left.clamp(target.left, target.right - w);
        let top = win.top.clamp(target.top, target.bottom - h);
        Rect { left, top, right: left + w, bottom: top + h }
    } else {
        // 窗口大于工作区：合同外回退，左上对齐（尺寸不变）。
        Rect { left: target.left, top: target.top, right: target.left + w, bottom: target.top + h }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }

    #[test]
    fn inside_unchanged() {
        let win = r(100, 100, 300, 200);
        assert_eq!(clamp_whole_window(win, &[r(0, 0, 800, 600)]), win);
    }

    #[test]
    fn right_bottom_overflow_shifts_whole_window() {
        let win = r(700, 550, 900, 650); // 200x100，工作区 800x600
        assert_eq!(clamp_whole_window(win, &[r(0, 0, 800, 600)]), r(600, 500, 800, 600));
    }

    #[test]
    fn saved_monitor_gone_falls_to_remaining_area() {
        // 保存位置在已拔除的副屏上，只剩主屏工作区时应整窗钳入主屏。
        let win = r(1900, 100, 2100, 200);
        assert_eq!(clamp_whole_window(win, &[r(0, 0, 1920, 1080)]), r(1720, 100, 1920, 200));
    }

    #[test]
    fn picks_max_overlap_area() {
        // 横跨两块工作区时落入重叠更多的一侧并整窗钳入。
        let win = r(950, 100, 1150, 200); // 左侧重叠 50，右侧重叠 150
        let areas = [r(0, 0, 1000, 600), r(1000, 0, 3000, 600)];
        assert_eq!(clamp_whole_window(win, &areas), r(1000, 100, 1200, 200));
    }

    #[test]
    fn larger_than_work_area_aligns_top_left() {
        // 合同外回退：窗口大于工作区时左上对齐，不保证整窗可见。
        let win = r(50, 50, 900, 700);
        assert_eq!(clamp_whole_window(win, &[r(0, 0, 800, 600)]), r(0, 0, 850, 650));
    }

    #[test]
    fn empty_work_areas_unchanged() {
        let win = r(10, 20, 210, 120);
        assert_eq!(clamp_whole_window(win, &[]), win);
    }
}
