//! 8-bit selection masks (0 = unselected, 255 = fully selected).

/// How a new selection combines with an existing one (Fireworks: replace/add/subtract/intersect).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Combine {
    #[default]
    Replace,
    Add,
    Subtract,
    Intersect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mask {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl Mask {
    pub fn new(width: u32, height: u32) -> Self {
        let n = (width as u64 * height as u64).min(crate::image::MAX_PIXELS) as usize;
        Self {
            width,
            height,
            data: vec![0; n],
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn data(&self) -> &[u8] {
        &self.data
    }
    pub fn data_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    fn index(&self, x: i64, y: i64) -> Option<usize> {
        (x >= 0 && y >= 0 && x < self.width as i64 && y < self.height as i64)
            .then(|| y as usize * self.width as usize + x as usize)
    }

    pub fn get(&self, x: i64, y: i64) -> u8 {
        self.index(x, y)
            .and_then(|i| self.data.get(i).copied())
            .unwrap_or(0)
    }

    pub fn set(&mut self, x: i64, y: i64, v: u8) {
        if let Some(i) = self.index(x, y)
            && let Some(d) = self.data.get_mut(i)
        {
            *d = v;
        }
    }

    pub fn is_empty(&self) -> bool {
        // (In pieces, each looked at without stopping in between, which is much faster.)
        self.data.chunks(1024).all(|c| c.iter().fold(0, |a, v| a | v) == 0)
    }

    /// Bounding box of selected pixels as (x, y, w, h).
    pub fn bounds(&self) -> Option<(u32, u32, u32, u32)> {
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for y in 0..self.height {
            for x in 0..self.width {
                if self.get(x as i64, y as i64) > 0 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
        }
        (x0 != u32::MAX).then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1))
    }

    /// Combine `other` into this mask.
    pub fn combine(&mut self, other: &Mask, mode: Combine) {
        if other.width != self.width || other.height != self.height {
            return;
        }
        for (d, &s) in self.data.iter_mut().zip(&other.data) {
            *d = match mode {
                Combine::Replace => s,
                Combine::Add => (*d).max(s),
                Combine::Subtract => ((*d as u32) * (255 - s as u32) / 255) as u8,
                Combine::Intersect => ((*d as u32) * (s as u32) / 255) as u8,
            };
        }
    }

    /// [`combine`](Self::combine) with `other` placed with its top-left pixel at (`x`, `y`), for the
    /// modes that leave everything around it as it is: Add and Subtract. Only its own area is
    /// touched, so a small one is quick on a large mask. `false`: another mode, nothing done.
    pub fn combine_at(&mut self, x: i64, y: i64, other: &Mask, mode: Combine) -> bool {
        if !matches!(mode, Combine::Add | Combine::Subtract) {
            return false;
        }
        let (w, h) = (i64::from(self.width), i64::from(self.height));
        let (l, r) = (x.clamp(0, w), (x + i64::from(other.width)).clamp(0, w));
        for ty in y.max(0)..(y + i64::from(other.height)).min(h) {
            let to = (ty * w + l) as usize..(ty * w + r) as usize;
            let from = (ty - y) * i64::from(other.width) - x;
            let from = (from + l) as usize..(from + r) as usize;
            let (Some(to), Some(from)) = (self.data.get_mut(to), other.data.get(from)) else { continue };
            for (d, &s) in to.iter_mut().zip(from) {
                *d = if mode == Combine::Add { (*d).max(s) } else { (u32::from(*d) * (255 - u32::from(s)) / 255) as u8 };
            }
        }
        true
    }

    /// Grow the selected area by `n` pixels all around, with round corners; what is added is
    /// fully selected, whatever it grew from ([`grow`](Self::grow) keeps soft edges).
    pub fn expand(&mut self, n: u32) {
        let (w, h) = (self.width as usize, self.height as usize);
        if n == 0 || w == 0 || self.data.len() < w * h {
            return;
        }
        let old = self.data.clone();
        let r = i64::from(n);
        // For each row's selected runs, the part of each nearby row they reach.
        for (y, row) in old.chunks_exact(w).enumerate() {
            let mut x = 0;
            while let Some(from) = row.iter().skip(x).position(|v| *v > 0).map(|k| x + k) {
                let to = row.iter().skip(from).position(|v| *v == 0).map_or(w, |k| from + k);
                for dy in -r..=r {
                    let reach = f64::from(n).powi(2) - (dy * dy) as f64;
                    let side = (reach + f64::from(n) * 0.5).max(0.0).sqrt() as usize;
                    let start = (y as i64 + dy) * w as i64;
                    if start < 0 || start >= (w * h) as i64 {
                        continue;
                    }
                    let (l, t) = (start as usize + from.saturating_sub(side), start as usize + (to + side).min(w));
                    if let Some(run) = self.data.get_mut(l..t) {
                        run.iter_mut().filter(|v| **v == 0).for_each(|v| *v = 255);
                    }
                }
                x = to;
            }
        }
    }

    /// Select > Expand Marquee: move the edge out by `n` pixels, with round corners. A soft edge
    /// stays as soft as it was. Nothing grows past the mask's own edge.
    pub fn grow(&mut self, n: u32) {
        let (w, h, n) = (self.width as usize, self.height as usize, n as usize);
        let Some((l, t, bw, bh)) = self.bounds() else { return };
        if n == 0 {
            return;
        }
        // Every pixel takes the strongest within a disc. Up to 4 the disc is Fireworks MX's,
        // squarer than round (3x3, 5x5, then 7x7 and 9x9 without their corners).
        let radius = n as f64 + if n <= 4 { 0.85 } else { 0.5 };
        let (from, to) = ((l as usize).saturating_sub(n), (l as usize + bw as usize + n).min(w));
        let mut out = vec![0u8; self.data.len()];
        // Row by row: the strongest of 1, 2, 4... pixels from each on, so that the strongest of any
        // width is that of two of them.
        let mut runs: Vec<Vec<u8>> = vec![Vec::new()];
        let mut strongest = vec![0u8; to - from];
        for y in t as usize..(t + bh) as usize {
            let Some(row) = self.data.get(y * w + from..y * w + to) else { continue };
            if let Some(first) = runs.first_mut() {
                first.clear();
                first.resize(n, 0);
                first.extend_from_slice(row);
                first.resize(row.len() + 2 * n, 0);
            }
            let mut len = 1;
            let mut k = 0;
            while 2 * len <= 2 * n + 1 {
                if runs.len() == k + 1 {
                    runs.push(Vec::new());
                }
                if let Some((shorter, longer)) = runs.split_at_mut_checked(k + 1)
                    && let (Some(shorter), Some(longer)) = (shorter.last(), longer.first_mut())
                {
                    longer.clear();
                    let next = shorter.get(len..).unwrap_or_default();
                    longer.extend(shorter.iter().zip(next).map(|(a, b)| *a.max(b)));
                }
                len *= 2;
                k += 1;
            }
            for dy in 0..=n {
                let side = ((radius * radius - (dy * dy) as f64).max(0.0).sqrt() as usize).min(n);
                let width = 2 * side + 1;
                let k = width.ilog2() as usize;
                let run = runs.get(k).map(Vec::as_slice).unwrap_or_default();
                let left = run.get(n - side..).unwrap_or_default();
                let right = run.get(n + side + 1 - (1 << k)..).unwrap_or_default();
                for ((s, a), b) in strongest.iter_mut().zip(left).zip(right) {
                    *s = *a.max(b);
                }
                let above = y.checked_sub(dy).filter(|_| dy > 0);
                for y in [Some(y + dy).filter(|y| *y < h), above].into_iter().flatten() {
                    if let Some(row) = out.get_mut(y * w + from..y * w + to) {
                        row.iter_mut().zip(&strongest).for_each(|(o, s)| *o = (*o).max(*s));
                    }
                }
            }
        }
        self.data = out;
    }

    /// Select > Contract Marquee: move the edge in by `n` pixels, also from the mask's own edge
    /// (beyond it nothing is selected). A soft edge stays as soft as it was.
    pub fn shrink(&mut self, n: u32) {
        let Some((l, t, w, h)) = self.bounds().filter(|_| n > 0) else { return };
        // What isn't selected grows, from a rim of one pixel around the selection too.
        let mut rest = Mask::new(w + 2, h + 2);
        for y in 0..i64::from(h) + 2 {
            for x in 0..i64::from(w) + 2 {
                rest.set(x, y, 255 - self.get(x - 1 + i64::from(l), y - 1 + i64::from(t)));
            }
        }
        rest.grow(n);
        for y in 0..i64::from(h) {
            for x in 0..i64::from(w) {
                self.set(x + i64::from(l), y + i64::from(t), 255 - rest.get(x + 1, y + 1));
            }
        }
    }

    /// How far [`border`](Self::border) reaches out from the edge (and in from it).
    pub fn border_reach(n: u32) -> u32 {
        2 * n.div_ceil(2)
    }

    /// Select > Border Marquee: a soft band `n` pixels wide along the edge, half of it on either
    /// side, instead of what was selected. Fireworks MX's band (measured 2026-12-30): what lies
    /// between the marquee grown and shrunk by half of `n`, rounded up, then softened over as much
    /// again. The mask's own edge counts as the marquee's edge where it touches it.
    pub fn border(&mut self, n: u32) {
        let Some((l, t, w, h)) = self.bounds().filter(|_| n > 0) else { return };
        let (half, pad) = (n.div_ceil(2), Self::border_reach(n));
        // With room around it, so that nothing is cut off before it is softened.
        let mut band = Mask::new(w + 2 * pad, h + 2 * pad);
        let (dx, dy) = (i64::from(l) - i64::from(pad), i64::from(t) - i64::from(pad));
        for y in i64::from(t)..i64::from(t + h) {
            for x in i64::from(l)..i64::from(l + w) {
                band.set(x - dx, y - dy, self.get(x, y));
            }
        }
        let mut inside = band.clone();
        band.grow(half);
        inside.shrink(half);
        band.data.iter_mut().zip(&inside.data).for_each(|(o, i)| *o = o.saturating_sub(*i));
        band.soften(half as usize + 1);
        for y in 0..i64::from(self.height) {
            for x in 0..i64::from(self.width) {
                self.set(x, y, band.get(x - dx, y - dy));
            }
        }
    }

    /// Select > Smooth Marquee: round corners off, and drop bumps, notches, and specks, over about
    /// `n` pixels. A pixel ends up as most of its surroundings are, the nearer ones counting more.
    /// For a hard edge that is Fireworks MX's, to the pixel (measured 2026-12-30: two box blurs
    /// 1.6 `n` + 1 wide, cut off at half). A soft edge, which Fireworks makes hard, stays as soft as it was: every
    /// strength's outline is smoothed by itself.
    pub fn smooth(&mut self, n: u32) {
        let Some((l, t, w, h)) = self.bounds().filter(|_| n > 0) else { return };
        // It never reaches beyond the box around it.
        let mut from = Mask::new(w, h);
        let mut present = [false; 256];
        for y in 0..i64::from(h) {
            for x in 0..i64::from(w) {
                let v = self.get(x + i64::from(l), y + i64::from(t));
                from.set(x, y, v);
                if let Some(p) = present.get_mut(usize::from(v)) {
                    *p = true;
                }
            }
        }
        let strengths: Vec<u8> = (1..=255).filter(|v| present.get(usize::from(*v)) == Some(&true)).collect();
        // All of them, or for a large soft marquee as many as don't take long, and what lies
        // between two is worked out from how close each came.
        let most = (48_000_000 / from.data.len().max(1)).clamp(16, 255);
        let all_used = strengths.len() <= most;
        let used: Vec<u8> = if all_used {
            strengths
        } else {
            (0..most).filter_map(|i| strengths.get(i * (strengths.len() - 1) / (most - 1)).copied()).collect()
        };
        let k = n as usize * 8 / 5 + 1;
        let whole = (k * k) as u32;
        let mut out = vec![0u8; from.data.len()];
        // By how much each pixel had the strength before.
        let mut had = vec![0f32; if all_used { 0 } else { out.len() }];
        let mut below = 0;
        for strength in used {
            from.tent(k, |v| if v >= strength { 255 } else { 0 }, |i, sum| {
                let Some(o) = out.get_mut(i) else { return };
                let enough = sum >= 128 * whole;
                if enough {
                    *o = strength;
                }
                if let Some(had) = had.get_mut(i) {
                    let by = (f64::from(sum) / f64::from(whole) - 128.0) as f32;
                    if !enough && below > 0 && *o == below {
                        let part = had.max(0.0) / (had.max(0.0) - by).max(f32::MIN_POSITIVE);
                        *o = below + (f32::from(strength - below) * part).min(f32::from(strength - below - 1)) as u8;
                    }
                    *had = by;
                }
            });
            below = strength;
        }
        for (y, row) in (i64::from(t)..).zip(out.chunks_exact(w as usize)) {
            for (x, v) in (i64::from(l)..).zip(row) {
                self.set(x, y, *v);
            }
        }
    }

    /// Average with weights falling off evenly to nothing `k` pixels away, across and down.
    fn soften(&mut self, k: usize) {
        let whole = (k * k) as u32;
        let mut out = vec![0u8; self.data.len()];
        self.tent(k, |v| v, |i, sum| {
            if let Some(o) = out.get_mut(i) {
                *o = (sum / whole) as u8;
            }
        });
        self.data = out;
    }

    /// Two box blurs `k` wide, across and then down, of what `value` makes of the pixels: `each`
    /// gets every pixel's index and its sum, `k` x `k` times the average. Beyond the mask is
    /// nothing. Fireworks' arithmetic: rounded down after going across, and (by the caller) again
    /// after going down, not in between.
    fn tent(&self, k: usize, value: impl Fn(u8) -> u8, mut each: impl FnMut(usize, u32)) {
        /// Running sums at one pixel: the weighted one, the `k` pixels after it, and the `k` up
        /// to and including it.
        #[derive(Clone, Copy, Default)]
        struct Sums(u32, u32, u32);
        impl Sums {
            /// On to the next pixel, `now`; `ahead` and `behind` are `k` pixels from it.
            fn step(&mut self, ahead: u32, now: u32, behind: u32) -> u32 {
                self.0 = self.0 + self.1 - self.2;
                self.1 = self.1 + ahead - now;
                self.2 = self.2 + now - behind;
                self.0
            }
        }
        let (w, h) = (self.width as usize, self.height as usize);
        if k == 0 || w == 0 || self.data.len() < w * h {
            return;
        }
        let whole = (k * k) as u32;
        let mut across = vec![0u32; w * h];
        for (row, out) in self.data.chunks_exact(w).zip(across.chunks_exact_mut(w)) {
            let at = |x: usize| row.get(x).map_or(0, |v| u32::from(value(*v)));
            let mut sums = Sums::default();
            // From `k` before the row, where only `ahead` is in it.
            (0..k).for_each(|x| {
                sums.step(at(x), 0, 0);
            });
            for (x, o) in out.iter_mut().enumerate() {
                *o = sums.step(at(x + k), at(x), x.checked_sub(k).map_or(0, at)) / whole;
            }
        }
        let none = vec![0u32; w];
        let row = |y: usize| across.get(y * w..(y + 1) * w).unwrap_or(&none);
        let mut sums = vec![Sums::default(); w];
        for y in 0..k {
            for (s, ahead) in sums.iter_mut().zip(row(y)) {
                s.step(*ahead, 0, 0);
            }
        }
        for y in 0..h {
            let behind = y.checked_sub(k).map_or(none.as_slice(), row);
            let rows = row(y + k).iter().zip(row(y)).zip(behind);
            for (i, (s, ((ahead, now), behind))) in (y * w..).zip(sums.iter_mut().zip(rows)) {
                each(i, s.step(*ahead, *now, *behind));
            }
        }
    }

    pub fn invert(&mut self) {
        self.data.iter_mut().for_each(|v| *v = 255 - *v);
    }

    /// Feather: soften the edge over `radius` pixels to either side, as Fireworks MX and CS6 do
    /// (measured 2026-12-30, every pixel the same): two box blurs `radius` + 1 wide. Fireworks
    /// clamps feather amounts to 0..=32000; we cap the radius at 250.
    pub fn feather(&mut self, radius: u32) {
        if radius > 0 {
            self.soften(radius.min(250) as usize + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Placed anywhere, also partly or wholly outside, as a mask of the same size with it drawn in.
    #[test]
    fn combining_a_part_equals_combining_all() {
        let mut base = Mask::new(20, 15);
        base.data_mut().iter_mut().enumerate().for_each(|(i, v)| *v = (i * 37 % 256) as u8);
        let mut part = Mask::new(7, 5);
        part.data_mut().iter_mut().enumerate().for_each(|(i, v)| *v = (i * 91 % 256) as u8);
        for (x, y) in [(3, 4), (0, 0), (-3, -2), (16, 12), (-7, 0), (20, 3), (-40, -40), (40, 40), (5, -5), (5, 15)] {
            let mut placed = Mask::new(20, 15);
            for py in 0..5 {
                for px in 0..7 {
                    placed.set(x + px, y + py, part.get(px, py));
                }
            }
            for mode in [Combine::Add, Combine::Subtract] {
                let (mut a, mut b) = (base.clone(), base.clone());
                a.combine(&placed, mode);
                assert!(b.combine_at(x, y, &part, mode));
                assert_eq!(a, b, "{x}, {y} {mode:?}");
            }
        }
        assert!(!base.combine_at(0, 0, &part, Combine::Intersect));
    }

    #[test]
    fn expanding_adds_a_round_rim() {
        let mut m = Mask::new(9, 9);
        m.set(4, 4, 200);
        m.expand(2);
        let rows: Vec<String> = m.data().chunks(9).map(|r| r.iter().map(|v| if *v > 0 { '#' } else { '.' }).collect()).collect();
        let want = [".........", ".........", "...###...", "..#####..", "..#####..", "..#####..", "...###...", ".........", "........."];
        assert_eq!(rows, want);
        assert_eq!(m.get(4, 4), 200);
        // At the edge, and more than the whole.
        let mut m = Mask::new(5, 3);
        m.set(0, 0, 255);
        m.expand(1);
        assert_eq!(m.data(), &[255, 255, 0, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        m.expand(50);
        assert!(m.data().iter().all(|v| *v == 255));
    }

    fn picture(m: &Mask) -> Vec<String> {
        let mark = |v: &u8| if *v > 0 { '#' } else { '.' };
        m.data().chunks(m.width() as usize).map(|r| r.iter().map(mark).collect()).collect()
    }

    /// Fireworks MX's Expand Marquee for 1 to 4 pixels (measured 2026-12-27: a one-pixel hole
    /// contracted by them, and a rectangle's corner expanded).
    #[test]
    fn grows_like_fireworks_by_a_few_pixels() {
        for (n, rows) in [(1, vec![3, 3, 3]), (2, vec![5; 5]), (3, vec![5, 7, 7, 7, 7, 7, 5]), (4, vec![5, 7, 9, 9, 9, 9, 9, 7, 5])] {
            let mut m = Mask::new(21, 21);
            m.set(10, 10, 255);
            m.grow(n);
            let got: Vec<usize> = picture(&m).iter().map(|r| r.matches('#').count()).filter(|c| *c > 0).collect();
            assert_eq!(got, rows, "by {n}");
        }
    }

    #[test]
    fn grows_and_shrinks_by_exactly_the_amount() {
        for n in [1u32, 2, 3, 4, 5, 6, 7, 8, 13, 25] {
            let size = 40 + 2 * n;
            let mut m = Mask::new(120, 120);
            for y in 30..70 {
                (30..70).for_each(|x| m.set(x, y, 255));
            }
            let before = m.clone();
            m.grow(n);
            assert_eq!(m.bounds(), Some((30 - n, 30 - n, size, size)), "by {n}");
            // Back in: a square is a square again.
            m.shrink(n);
            assert!(m == before, "by {n}");
            m.shrink(n);
            let left = (n < 20).then(|| (30 + n, 30 + n, 40 - 2 * n, 40 - 2 * n));
            assert_eq!(m.bounds(), left, "by {n}");
        }
    }

    /// Against the strongest (or weakest) of every pixel's disc, taken one by one.
    #[test]
    fn grows_and_shrinks_as_the_definition_says() {
        let (w, h) = (37, 29);
        let mut m = Mask::new(w, h);
        let mut seed = 7u32;
        for v in m.data_mut() {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            *v = if seed >> 28 == 0 { (seed >> 16) as u8 } else { 0 };
        }
        for (x, y) in [(0, 0), (36, 28), (20, 0)] {
            m.set(x, y, 180);
        }
        for n in [1i64, 3, 4, 5, 9, 40] {
            let r = n as f64 + if n <= 4 { 0.85 } else { 0.5 };
            let disc = |m: &Mask, x: i64, y: i64, f: fn(u8, u8) -> u8, start: u8| {
                let mut v = start;
                for dy in -n..=n {
                    for dx in -n..=n {
                        if ((dx * dx + dy * dy) as f64) < r * r {
                            v = f(v, m.get(x + dx, y + dy));
                        }
                    }
                }
                v
            };
            let mut grown = m.clone();
            grown.grow(n as u32);
            let mut full = m.clone();
            full.invert();
            let mut shrunk = full.clone();
            shrunk.shrink(n as u32);
            for y in 0..i64::from(h) {
                for x in 0..i64::from(w) {
                    assert_eq!(grown.get(x, y), disc(&m, x, y, u8::max, 0), "{n}: {x},{y}");
                    assert_eq!(shrunk.get(x, y), disc(&full, x, y, u8::min, 255), "{n}: {x},{y}");
                }
            }
        }
    }

    /// Fireworks MX's Border Marquee (measured 2026-12-30): across a straight edge, at a
    /// rectangle's corner, and around a single pixel.
    #[test]
    fn borders_like_fireworks() {
        let rect = |l: i64, t: i64, r: i64, b: i64| {
            let mut m = Mask::new(120, 100);
            (t..b).for_each(|y| (l..r).for_each(|x| m.set(x, y, 255)));
            m
        };
        // From the outermost pixel to the edge at 35; inside it is the same backwards.
        let edges: [(u32, &[u8]); 5] = [
            (1, &[63, 191]),
            (2, &[63, 191]),
            (4, &[28, 85, 170, 226]),
            (6, &[15, 47, 95, 159, 207, 239]),
            (8, &[10, 30, 61, 102, 153, 193, 224, 244]),
        ];
        for (n, want) in edges {
            let mut m = rect(35, 30, 85, 70);
            m.border(n);
            let reach = Mask::border_reach(n);
            assert_eq!(want.len(), reach as usize);
            assert_eq!(m.bounds(), Some((35 - reach, 30 - reach, 50 + 2 * reach, 40 + 2 * reach)), "by {n}");
            for (i, v) in want.iter().enumerate() {
                let i = i as i64 - i64::from(reach);
                assert_eq!((m.get(35 + i, 50), m.get(34 - i, 50)), (*v, *v), "by {n}, {i} across");
                assert_eq!((m.get(60, 30 + i), m.get(60, 29 - i)), (*v, *v), "by {n}, {i} down");
            }
            assert_eq!(m.get(60, 50), 0, "by {n}");
        }
        let mut m = rect(35, 30, 85, 70);
        m.border(1);
        let corner: Vec<Vec<u8>> = (28..32).map(|y| (33..37).map(|x| m.get(x, y)).collect()).collect();
        assert_eq!(corner, [[15, 47, 63, 63], [47, 143, 191, 191], [63, 191, 239, 207], [63, 191, 207, 111]]);
        let mut m = rect(60, 50, 61, 51);
        m.border(6);
        let row: Vec<u8> = (53..61).map(|x| m.get(x, 50)).collect();
        assert_eq!(row, [0, 13, 43, 89, 151, 201, 235, 251]);
        // At the canvas's edge the band runs along it, inside.
        let mut m = rect(0, 0, 120, 100);
        m.border(4);
        let row: Vec<u8> = (0..6).map(|x| m.get(x, 50)).collect();
        assert_eq!(row, [226, 170, 85, 28, 0, 0]);
    }

    /// Any amount is a band that wide: half strength exactly half of it from the edge.
    #[test]
    fn borders_are_as_wide_as_asked() {
        for n in [2u32, 10, 16, 26, 60, 250] {
            let mut m = Mask::new(700, 700);
            (300..700).for_each(|y| (0..700).for_each(|x| m.set(x, y, 255)));
            m.border(n);
            let half = i64::from(n / 2);
            let (out, inner) = (300 - half, 299 + half);
            assert!(m.get(350, out) >= 127 && m.get(350, out - 1) < 128, "by {n}");
            assert!(m.get(350, inner) >= 127 && m.get(350, inner + 1) < 128, "by {n}");
            assert_eq!(m.get(350, 299 - i64::from(n)), 0, "by {n}");
        }
        // A half-selected area has a half-selected border, and none inside it.
        let mut m = Mask::new(60, 60);
        (10..50).for_each(|y| (10..50).for_each(|x| m.set(x, y, 128)));
        m.border(4);
        assert_eq!((m.get(10, 30), m.get(30, 30)), (113, 0));
        let mut none = Mask::new(9, 9);
        none.border(3);
        assert!(none.is_empty());
    }

    /// Fireworks MX's Smooth Marquee (measured 2026-12-30): where each row of a rectangle's corner
    /// starts, and what is left of small squares.
    #[test]
    fn smooths_like_fireworks() {
        let square = |size: i64| {
            let mut m = Mask::new(80, 80);
            (20..20 + size).for_each(|y| (20..20 + size).for_each(|x| m.set(x, y, 255)));
            m
        };
        let corners: [(u32, &[i64]); 5] = [
            (1, &[0, 0]),
            (2, &[1, 0, 0]),
            (3, &[2, 1, 0, 0]),
            (5, &[5, 3, 2, 1, 1, 0, 0]),
            (8, &[8, 5, 4, 3, 2, 1, 1, 1, 0, 0]),
        ];
        for (n, want) in corners {
            let mut m = square(40);
            m.smooth(n);
            let starts: Vec<i64> =
                (20..).take(want.len()).filter_map(|y| (0..40).find(|x| m.get(20 + x, y) > 0)).collect();
            assert_eq!(starts, want, "by {n}");
            assert!(m.data().iter().all(|v| [0, 255].contains(v)), "by {n}");
        }
        let left = |size: i64, n: u32| {
            let mut m = square(size);
            m.smooth(n);
            picture(&m).iter().map(|r| r.matches('#').count()).filter(|c| *c > 0).collect::<Vec<_>>()
        };
        assert!(left(1, 1).is_empty() && left(3, 2).is_empty() && left(7, 5).is_empty());
        assert_eq!(left(3, 1), [3, 3, 3]);
        assert_eq!(left(7, 2), [5, 7, 7, 7, 7, 7, 5]);
        assert_eq!(left(7, 3), [3, 5, 7, 7, 7, 5, 3]);
    }

    /// Every strength's outline is smoothed as a hard marquee's, so softness stays; a large
    /// marquee, for which only some are, comes out nearly the same.
    #[test]
    fn smoothing_keeps_soft_edges() {
        let mut soft = Mask::new(90, 90);
        for y in 0..90i64 {
            for x in 0..90i64 {
                let d = ((x - 45).pow(2) as f64 + (y - 45).pow(2) as f64).sqrt();
                let bump = if (40..46).contains(&x) && y < 45 { 6.0 } else { 0.0 };
                soft.set(x, y, ((30.0 + bump - d) * 25.0 + 128.0).clamp(0.0, 255.0) as u8);
            }
        }
        let mut m = soft.clone();
        m.smooth(6);
        for at in [1u8, 60, 128, 200, 255] {
            let mut hard = soft.clone();
            hard.data_mut().iter_mut().for_each(|v| *v = if *v >= at { 255 } else { 0 });
            hard.smooth(6);
            assert!(m.data().iter().zip(hard.data()).all(|(a, b)| (*a >= at) == (*b > 0)), "at {at}");
        }
        // A straight soft edge doesn't change, and neither does an even area.
        let mut edge = Mask::new(200, 200);
        for y in 0..200 {
            (0..200).for_each(|x| edge.set(x, y, (x * 9 - 700).clamp(0, 180) as u8));
        }
        let before = edge.clone();
        edge.smooth(4);
        assert!((70..130).all(|x| edge.get(x, 100) == before.get(x, 100)));
        // Too large for every strength: the same picture on a canvas with a far corner.
        let mut large = Mask::new(2400, 1500);
        for y in 0..90 {
            (0..90).for_each(|x| large.set(x, y, soft.get(x, y)));
        }
        (1460..1500).for_each(|y| (2360..2400).for_each(|x| large.set(x, y, 255)));
        large.smooth(6);
        let off = (0..90 * 90).map(|i| large.get(i % 90, i / 90).abs_diff(m.get(i % 90, i / 90))).max();
        assert!(off <= Some(10), "{off:?}");
    }

    #[test]
    fn combine_modes() {
        let mut a = Mask::new(2, 1);
        a.set(0, 0, 255);
        let mut b = Mask::new(2, 1);
        b.set(1, 0, 255);
        let mut add = a.clone();
        add.combine(&b, Combine::Add);
        assert_eq!(add.data(), &[255, 255]);
        let mut sub = add.clone();
        sub.combine(&b, Combine::Subtract);
        assert_eq!(sub.data(), &[255, 0]);
        let mut int = add.clone();
        int.combine(&a, Combine::Intersect);
        assert_eq!(int.data(), &[255, 0]);
    }

    /// Fireworks MX's and CS6's Feather (measured 2026-12-30): from outside a straight edge in,
    /// around a single pixel, and at a corner by 4.
    #[test]
    fn feathers_like_fireworks() {
        let edges: [(u32, &[u8]); 5] = [
            (1, &[63, 191]),
            (2, &[28, 85, 170, 226]),
            (4, &[10, 30, 61, 102, 153, 193, 224, 244]),
            (6, &[5, 15, 31, 52, 78, 109, 145, 176, 202, 223, 239, 249]),
            (10, &[2, 6, 12, 21, 31, 44, 59, 75, 94, 115, 139, 160, 179, 195, 210, 223, 233, 242, 248, 252]),
        ];
        for (n, want) in edges {
            let mut m = Mask::new(100, 90);
            (30..70).for_each(|y| (30..80).for_each(|x| m.set(x, y, 255)));
            m.feather(n);
            let r = i64::from(n);
            let across: Vec<u8> = (30 - r..30 + r).map(|x| m.get(x, 50)).collect();
            let down: Vec<u8> = (30 - r..30 + r).map(|y| m.get(55, y)).collect();
            assert_eq!((across.as_slice(), down.as_slice()), (want, want), "by {n}");
            assert_eq!(m.bounds(), Some((30 - n, 30 - n, 50 + 2 * n, 40 + 2 * n)), "by {n}");
        }
        for (n, want) in [(1, &[31u8, 63, 31][..]), (4, &[2, 4, 6, 8, 10, 8, 6, 4, 2])] {
            let mut m = Mask::new(40, 40);
            m.set(20, 20, 255);
            m.feather(n);
            let row: Vec<u8> = (0..40).map(|x| m.get(x, 20)).filter(|v| *v > 0).collect();
            assert_eq!(row, want, "by {n}");
        }
        // As far as it goes, without running over.
        let mut m = Mask::new(900, 900);
        m.data_mut().fill(255);
        m.feather(9999);
        assert_eq!((m.get(450, 450), m.get(0, 450)), (255, 128));
    }

    #[test]
    fn feather_softens_but_keeps_mass_centered() {
        let mut m = Mask::new(21, 21);
        for y in 5..16 {
            for x in 5..16 {
                m.set(x, y, 255);
            }
        }
        m.feather(4);
        assert!(m.get(10, 10) > 200);
        assert!(m.get(5, 10) > 60 && m.get(5, 10) < 200);
        assert_eq!(m.get(0, 0), 0);
        assert_eq!(m.bounds().map(|b| b.0 < 5), Some(true));
    }
}
