//! Hình chữ nhật và vị trí thanh công cụ (không gọi Win32, test được).

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl Rect {
    pub fn new(l: i32, t: i32, w: i32, h: i32) -> Self {
        Self { l, t, r: l + w, b: t + h }
    }
    /// Vùng gồm cả hai điểm ảnh ở hai góc.
    pub fn from_points(a: (i32, i32), b: (i32, i32)) -> Self {
        Self { l: a.0.min(b.0), t: a.1.min(b.1), r: a.0.max(b.0) + 1, b: a.1.max(b.1) + 1 }
    }
    pub fn w(&self) -> i32 {
        self.r - self.l
    }
    pub fn h(&self) -> i32 {
        self.b - self.t
    }
    pub fn is_empty(&self) -> bool {
        self.w() <= 0 || self.h() <= 0
    }
    pub fn contains(&self, p: (i32, i32)) -> bool {
        p.0 >= self.l && p.0 < self.r && p.1 >= self.t && p.1 < self.b
    }
    pub fn inflate(&self, n: i32) -> Self {
        Self { l: self.l - n, t: self.t - n, r: self.r + n, b: self.b + n }
    }
    pub fn intersect(&self, o: &Self) -> Self {
        Self { l: self.l.max(o.l), t: self.t.max(o.t), r: self.r.min(o.r), b: self.b.min(o.b) }
    }
    pub fn union(&self, o: &Self) -> Self {
        Self { l: self.l.min(o.l), t: self.t.min(o.t), r: self.r.max(o.r), b: self.b.max(o.b) }
    }
    /// Dời đi (dx, dy) nhưng không ra khỏi `area`.
    pub fn moved(&self, dx: i32, dy: i32, area: &Self) -> Self {
        let l = (self.l + dx).min(area.r - self.w()).max(area.l);
        let t = (self.t + dy).min(area.b - self.h()).max(area.t);
        Self::new(l, t, self.w(), self.h())
    }
    /// Kéo cạnh / góc (hx, hy ∈ -1, 0, 1) tới `p`; kéo quá cạnh đối diện thì lật.
    pub fn resized(&self, hx: i32, hy: i32, p: (i32, i32)) -> Self {
        let axis = |h: i32, lo: i32, hi: i32, v: i32| match h {
            0 => (lo, hi),
            _ => {
                let fixed = if h < 0 { hi - 1 } else { lo };
                (fixed.min(v), fixed.max(v) + 1)
            }
        };
        let ((l, r), (t, b)) = (axis(hx, self.l, self.r, p.0), axis(hy, self.t, self.b, p.1));
        Self { l, t, r, b }
    }
    /// Như `resized` nhưng không lật và không nhỏ hơn `min`.
    pub fn resized_min(&self, hx: i32, hy: i32, p: (i32, i32), min: (i32, i32)) -> Self {
        let keep = |h: i32, lo: i32, hi: i32, v: i32, min: i32| if h < 0 { v.min(hi - min) } else { v.max(lo + min - 1) };
        self.resized(hx, hy, (keep(hx, self.l, self.r, p.0, min.0), keep(hy, self.t, self.b, p.1, min.1)))
    }
    /// 8 ô vuông để kéo giãn, kèm hướng (hx, hy).
    pub fn handles(&self, size: i32) -> impl Iterator<Item = (i32, i32, Self)> + use<> {
        let s = *self;
        (-1..=1).flat_map(move |hy| (-1..=1).map(move |hx| (hx, hy))).filter(|h| *h != (0, 0)).map(move |(hx, hy)| {
            let at = |h: i32, lo: i32, hi: i32| [lo, (lo + hi) / 2, hi - 1][(h + 1) as usize] - size / 2;
            (hx, hy, Self::new(at(hx, s.l, s.r), at(hy, s.t, s.b), size, size))
        })
    }
}

/// Đặt thanh dọc (`ns` nút) và thanh ngang (`nb` nút) quanh vùng chọn:
/// ưu tiên bên phải / bên dưới, hết chỗ thì bên trái / bên trên, rồi mới vào trong vùng.
pub fn place_bars(sel: Rect, mon: Rect, btn: i32, gap: i32, ns: i32, nb: i32) -> (Rect, Rect) {
    let pick = |hi: i32, lo: i32, max: i32, min: i32| {
        if hi + gap + btn <= max {
            hi + gap
        } else if lo - gap - btn >= min {
            lo - gap - btn
        } else {
            (hi.min(max) - gap - btn).max(min)
        }
    };
    let (sh, bw) = (ns * btn, nb * btn);
    let side_y = (sel.b - sh).min(mon.b - sh).max(mon.t);
    let side = Rect::new(pick(sel.r, sel.l, mon.r, mon.l), side_y, btn, sh);
    let bar_y = pick(sel.b, sel.t, mon.b, mon.t);
    let mut bar = Rect::new((sel.r - bw).min(mon.r - bw).max(mon.l), bar_y, bw, btn);
    if !bar.intersect(&side).is_empty() {
        let left = side.l - gap - bw;
        let x = if left >= mon.l { left } else { side.r + gap };
        bar = Rect::new(x, bar_y, bw, btn);
    }
    (side, bar)
}

/// Đặt thanh chỉnh chữ cỡ `w` x `h`: ưu tiên ngay dưới thanh ngang, không đè lên hai thanh kia.
pub fn place_text_bar(sel: Rect, side: Rect, bar: Rect, mon: Rect, w: i32, h: i32, gap: i32) -> Rect {
    let xs = [bar.r - w, side.l - gap - w, side.r + gap];
    let ys = [bar.b + gap, bar.t - gap - h, sel.t - gap - h, side.b + gap, side.t - gap - h];
    let fit = |x: i32| x.min(mon.r - w).max(mon.l);
    ys.iter()
        .flat_map(|&y| xs.map(|x| Rect::new(fit(x), y, w, h)))
        .find(|r| r.t >= mon.t && r.b <= mon.b && r.intersect(&side).is_empty() && r.intersect(&bar).is_empty())
        .unwrap_or(Rect::new(fit(xs[0]), mon.t, w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_includes_both_corners_in_any_direction() {
        let r = Rect { l: 10, t: 20, r: 31, b: 41 };
        assert_eq!(Rect::from_points((10, 20), (30, 40)), r);
        assert_eq!(Rect::from_points((30, 40), (10, 20)), r);
    }

    #[test]
    fn resize_flips_past_the_opposite_edge() {
        let r = Rect::new(10, 10, 20, 20);
        assert_eq!(r.resized(1, 0, (49, 99)), Rect { l: 10, t: 10, r: 50, b: 30 });
        assert_eq!(r.resized(-1, -1, (5, 6)), Rect { l: 5, t: 6, r: 30, b: 30 });
        assert_eq!(r.resized(1, 0, (4, 0)), Rect { l: 4, t: 10, r: 11, b: 30 });
    }

    #[test]
    fn resize_with_minimum_stops_instead_of_flipping() {
        let r = Rect::new(10, 10, 200, 100);
        assert_eq!(r.resized_min(-1, 0, (999, 0), (50, 40)), Rect { l: 160, t: 10, r: 210, b: 110 });
        assert_eq!(r.resized_min(1, 1, (0, 0), (50, 40)), Rect::new(10, 10, 50, 40));
        assert_eq!(r.resized_min(0, -1, (0, 5), (50, 40)), Rect { l: 10, t: 5, r: 210, b: 110 });
    }

    #[test]
    fn move_stays_inside() {
        let area = Rect::new(0, 0, 100, 100);
        assert_eq!(Rect::new(10, 10, 20, 20).moved(500, -500, &area), Rect::new(80, 0, 20, 20));
    }

    #[test]
    fn bars_stay_on_monitor_and_never_overlap() {
        // màn hình phụ bên trái nên toạ độ âm
        let mon = Rect::new(-1366, 0, 1366, 768);
        let xs: Vec<i32> = (mon.l..=mon.r).step_by(61).chain([mon.r]).collect();
        let ys: Vec<i32> = (mon.t..=mon.b).step_by(53).chain([mon.b]).collect();
        for (i, &l) in xs.iter().enumerate() {
            for &r in &xs[i + 1..] {
                for (j, &t) in ys.iter().enumerate() {
                    for &b in ys[j + 1..].iter().filter(|&&b| b > t) {
                        if r <= l {
                            continue;
                        }
                        let (side, bar) = place_bars(Rect { l, t, r, b }, mon, 28, 6, 8, 4);
                        for x in [side, bar] {
                            assert_eq!(x.intersect(&mon), x, "{l},{t},{r},{b}");
                        }
                        assert!(side.intersect(&bar).is_empty(), "{l},{t},{r},{b}: {side:?} {bar:?}");
                        let text = place_text_bar(Rect { l, t, r, b }, side, bar, mon, 28 * 12, 28, 6);
                        assert_eq!(text.intersect(&mon), text, "{l},{t},{r},{b}");
                        assert!(text.intersect(&side).is_empty() && text.intersect(&bar).is_empty(), "{l},{t},{r},{b}: {text:?}");
                    }
                }
            }
        }
    }
}
