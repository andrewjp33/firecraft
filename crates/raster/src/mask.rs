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
        self.data.iter().all(|&v| v == 0)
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

    pub fn invert(&mut self) {
        self.data.iter_mut().for_each(|v| *v = 255 - *v);
    }

    /// Feather: soften the edge by `radius` pixels (three box-blur passes approximate a
    /// Gaussian). Fireworks clamps feather amounts to 0..=32000; we cap the radius at 250.
    pub fn feather(&mut self, radius: u32) {
        let r = radius.min(250) as i64;
        if r == 0 {
            return;
        }
        let r = (r / 2).max(1);
        for _ in 0..3 {
            self.box_blur(r, true);
            self.box_blur(r, false);
        }
    }

    fn box_blur(&mut self, r: i64, horizontal: bool) {
        let (w, h) = (self.width as i64, self.height as i64);
        let src = self.data.clone();
        let at = |x: i64, y: i64| -> u32 {
            if x < 0 || y < 0 || x >= w || y >= h {
                return 0;
            }
            src.get((y * w + x) as usize).copied().unwrap_or(0) as u32
        };
        let n = (2 * r + 1) as u32;
        let (outer, inner) = if horizontal { (h, w) } else { (w, h) };
        for o in 0..outer {
            let mut sum: u32 = 0;
            for k in -r..=r {
                sum += if horizontal { at(k, o) } else { at(o, k) };
            }
            for i in 0..inner {
                let (x, y) = if horizontal { (i, o) } else { (o, i) };
                if let Some(d) = self.data.get_mut((y * w + x) as usize) {
                    *d = (sum / n) as u8;
                }
                let (add, sub) = if horizontal {
                    (at(i + r + 1, o), at(i - r, o))
                } else {
                    (at(o, i + r + 1), at(o, i - r))
                };
                sum = sum + add - sub;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
