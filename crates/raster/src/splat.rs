//! Building blocks of Splat LE's Edges as measured in Fireworks MX (docs/behavior/plugins.md,
//! "Edges"): its random numbers, its noise and the distance it measures from the object's
//! half-opaque outline. Every rule here was checked pixel for pixel against Fireworks MX's
//! renders of probes; the code is FireCraft's own.

/// The "minimal standard" random numbers (Park and Miller): state × 16807 mod 2³¹ − 1,
/// started from the seed (at least 1). `below(n)` is the new state mod n.
#[derive(Clone, Debug)]
pub struct MinStd(i64);

impl MinStd {
    pub fn new(seed: i64) -> MinStd {
        MinStd(seed.max(1))
    }

    pub fn next_state(&mut self) -> i64 {
        self.0 = self.0 * 16807 % 0x7fff_ffff;
        self.0
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next_state() as usize) % n.max(1)
    }
}

/// Table size of the lattice hash.
const LATTICE: usize = 4096;
/// Distinct gradients.
const GRADIENTS: usize = 256;

/// Splat's gradient noise: smooth noise over a square lattice of `cell` pixels. Each lattice
/// corner k carries three numbers g0, g1, g2 (consecutive entries of a shuffled table of evenly
/// spaced values in ±1.2 × limit) and contributes g0/2 + g1·dx + g2·dy at offset (dx, dy) in
/// cells, blended with smoothstep weights; the sum is clamped to ±limit. Corners are hashed
/// through two shuffled 4096-entry tables, x then x-entry XOR y. `octaves` > 1 adds the noise at
/// doubled frequencies with fixed offsets (Rough).
pub struct GradientNoise {
    perm: Vec<u16>,
    grad_index: Vec<u16>,
    grads: Vec<f64>,
    inv_cell: (f64, f64),
    limit: f64,
    octaves: Vec<(f64, f64, f64)>,
    /// Torn Paper's turbulence: octaves summed as magnitudes, shifted and stretched.
    turbulent: bool,
    /// Lattice periods in cells (Eye Candy's Seamless Tile), doubling with each octave.
    period: Option<(i64, i64)>,
    /// Splat clamps the sum to ±limit; Eye Candy doesn't.
    clamped: bool,
}

/// Rough's octaves: offsets in cells, before the frequency doubles.
const OCTAVE_OFFSETS: [(f64, f64); 5] = [(0.0, 0.0), (23.1, 32.3), (57.5, 69.2), (117.4, 138.6), (202.2, 277.7)];

impl GradientNoise {
    /// Lumpy's noise: one octave.
    pub fn new(seed: i64, cell: f64, limit: f64) -> GradientNoise {
        GradientNoise::lattice_with(seed, cell, limit, 1.2)
    }

    fn lattice_with(seed: i64, cell: f64, limit: f64, grad_scale: f64) -> GradientNoise {
        let mut rng = MinStd::new(seed);
        let mut perm: Vec<u16> = (0..LATTICE as u16).collect();
        let mut grad_index: Vec<u16> = (0..LATTICE).map(|i| (i % GRADIENTS) as u16).collect();
        for i in 0..LATTICE {
            let j = rng.below(LATTICE);
            perm.swap(i, j);
            grad_index.swap(i, j);
        }
        let n = GRADIENTS + 2;
        let mut grads: Vec<f64> =
            (0..n).map(|i| (-limit + 2.0 * limit * i as f64 / (n - 1) as f64) * grad_scale).collect();
        // The same seed again for the gradients.
        let mut rng = MinStd::new(seed);
        for i in 0..n {
            let j = rng.below(n);
            grads.swap(i, j);
        }
        GradientNoise {
            perm,
            grad_index,
            grads,
            inv_cell: (1.0 / cell.max(1e-9), 1.0 / cell.max(1e-9)),
            limit,
            octaves: vec![(1.0, 0.0, 0.0)],
            turbulent: false,
            period: None,
            clamped: true,
        }
    }

    /// Eye Candy 4000's fractal noise (its FBMField): the same lattice, octaves weighted
    /// 1, p, p², p³, p⁴ normalised to sum 1 (any below 0.03 dropped and the rest renormalised)
    /// and scaled by 1.2, not clamped. `tile` (the image's size) makes it repeat across the
    /// image: the cell is stretched so a whole number of cells fits each way
    /// (round(size / cell), at least 1) and lattice corners wrap.
    pub fn eye_candy(seed: i64, cell: f64, persistence: f64, tile: Option<(f64, f64)>) -> GradientNoise {
        let mut n = GradientNoise::lattice_with(seed, cell, 1.0, 1.0);
        n.clamped = false;
        let amps: Vec<f64> = (0..5).map(|k| persistence.powi(k)).collect();
        let total: f64 = amps.iter().sum();
        let kept: Vec<f64> = amps.iter().map(|a| a / total).take_while(|a| *a >= 0.03).collect();
        let total: f64 = kept.iter().sum();
        n.octaves = kept.iter().zip(OCTAVE_OFFSETS).map(|(a, (ox, oy))| (a / total * 1.2, ox, oy)).collect();
        if let Some((w, h)) = tile {
            let cell = cell.max(1e-9);
            let nx = ((w / cell + 0.5) as i64).max(1);
            let ny = ((h / cell + 0.5) as i64).max(1);
            n.inv_cell = (nx as f64 / w.max(1.0), ny as f64 / h.max(1.0));
            n.period = Some((nx, ny));
        }
        n
    }

    /// One octave of the lattice only (Eye Candy's plain field).
    pub fn single(&self, x: f64, y: f64) -> f64 {
        self.lattice(x * self.inv_cell.0, y * self.inv_cell.1, self.period)
    }

    /// Rough's noise: five octaves, amplitudes 1, 1/2, 1/4, 1/8, 1/16 normalised to sum 1 (any
    /// below 0.03 dropped and the rest renormalised) and scaled by 1.33.
    pub fn fractal(seed: i64, cell: f64, limit: f64) -> GradientNoise {
        let mut n = GradientNoise::new(seed, cell, limit);
        let amps = [1.0, 0.5, 0.25, 0.125, 0.0625];
        let total: f64 = amps.iter().sum();
        let kept: Vec<f64> = amps.iter().map(|a| a / total).take_while(|a| *a >= 0.03).collect();
        let total: f64 = kept.iter().sum();
        n.octaves = kept
            .iter()
            .zip(OCTAVE_OFFSETS)
            .map(|(a, (ox, oy))| (a / total * 1.33, ox, oy))
            .collect();
        n
    }

    /// Torn Paper's noise: Rough's octaves with amplitudes × 1.13, each octave's magnitude
    /// summed, less 0.03 × limit, clamped to ±limit and mapped by v ↦ 2v − limit.
    pub fn turbulence(seed: i64, cell: f64, limit: f64) -> GradientNoise {
        let mut n = GradientNoise::fractal(seed, cell, limit);
        for o in &mut n.octaves {
            o.0 *= 1.13;
        }
        n.turbulent = true;
        n
    }

    fn lattice(&self, x: f64, y: f64, period: Option<(i64, i64)>) -> f64 {
        let (xf, yf) = (x.floor(), y.floor());
        let (fx, fy) = (x - xf, y - yf);
        let (sx, sy) = ((3.0 - 2.0 * fx) * fx * fx, (3.0 - 2.0 * fy) * fy * fy);
        let mask = LATTICE as i64 - 1;
        let (xi, yi) = (xf as i64, yf as i64);
        let wrap = |i: i64, n: Option<i64>| match n {
            Some(n) if n > 0 => i.rem_euclid(n),
            _ => i,
        };
        let (px, py) = (period.map(|p| p.0), period.map(|p| p.1));
        let p = |i: i64| self.perm.get((wrap(i, px) & mask) as usize).copied().unwrap_or(0) as usize;
        let (p0, p1) = (p(xi), p(xi + 1));
        let (y0, y1) = ((wrap(yi, py) & mask) as usize, (wrap(yi + 1, py) & mask) as usize);
        let g = |k: usize| self.grads.get(k).copied().unwrap_or(0.0);
        let corner = |px: usize, yy: usize, dx: f64, dy: f64| {
            let k = self.grad_index.get(px ^ yy).copied().unwrap_or(0) as usize;
            0.5 * g(k) + dx * g(k + 1) + dy * g(k + 2)
        };
        corner(p0, y0, fx, fy) * (1.0 - sx) * (1.0 - sy)
            + corner(p1, y0, fx - 1.0, fy) * sx * (1.0 - sy)
            + corner(p0, y1, fx, fy - 1.0) * (1.0 - sx) * sy
            + corner(p1, y1, fx - 1.0, fy - 1.0) * sx * sy
    }

    /// The noise at pixel (x, y) of the object's image.
    pub fn at(&self, x: f64, y: f64) -> f64 {
        let (mut u, mut v) = (x * self.inv_cell.0, y * self.inv_cell.1);
        let mut sum = 0.0;
        let mut period = self.period;
        for (a, ox, oy) in &self.octaves {
            let n = self.lattice(u + ox, v + oy, period);
            sum += a * if self.turbulent { n.abs() } else { n };
            u *= 2.0;
            v *= 2.0;
            period = period.map(|(px, py)| (px * 2, py * 2));
        }
        if !self.clamped {
            return sum;
        }
        if self.turbulent {
            let v = (sum - 0.03 * self.limit).clamp(-self.limit, self.limit);
            return 2.0 * v - self.limit;
        }
        sum.clamp(-self.limit, self.limit)
    }
}

/// Run `f(first index, chunk)` over `data` split into contiguous chunks of whole rows (`row`
/// items each), on several threads where the platform has them.
pub fn par_rows<T: Send>(data: &mut [T], row: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let row = row.max(1);
    let rows = data.len() / row;
    #[cfg(not(target_arch = "wasm32"))]
    {
        let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get).min(8);
        if threads > 1 && data.len() > 1 << 15 {
            let per = rows.div_ceil(threads).max(1) * row;
            let f = &f;
            std::thread::scope(|scope| {
                for (k, chunk) in data.chunks_mut(per).enumerate() {
                    scope.spawn(move || f(k * per, chunk));
                }
            });
            return;
        }
    }
    let _ = rows;
    f(0, data);
}

/// [`par_rows`] for work that differs from row to row (a slanted shape's): in bands of a few rows, each
/// taken by the next thread that is free.
pub fn par_bands<T: Send>(data: &mut [T], row: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let rows = data.len() / row.max(1);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get).min(16).min(rows);
        if threads > 1 && data.len() > 1 << 15 {
            let band = rows.div_ceil(threads * 8).max(1) * row.max(1);
            let bands = std::sync::Mutex::new(data.chunks_mut(band).enumerate());
            let work = || {
                loop {
                    // (Not held while drawing.)
                    let next = bands.lock().unwrap_or_else(std::sync::PoisonError::into_inner).next();
                    let Some((k, part)) = next else { return };
                    f(k * band, part);
                }
            };
            std::thread::scope(|scope| {
                for _ in 1..threads {
                    scope.spawn(work);
                }
                work();
            });
            return;
        }
    }
    let _ = rows;
    f(0, data);
}

/// A row of distances being filled: its y and its values (the threaded path; none on the web).
#[cfg(not(target_arch = "wasm32"))]
type DistanceRow<'a> = (usize, &'a mut [Option<f64>]);

/// Distances from the object's half-opaque outline. The outline is a set of points, one per
/// 2 × 2 block of pixels whose corners straddle half opacity (alpha above 127 or not): the mean
/// of the places along the block's sides where alpha, interpolated linearly, crosses 127.5.
/// Pixel centres sit at whole coordinates; outside the image counts as transparent.
pub struct OutlineDistance {
    w: i64,
    h: i64,
    /// Per pixel, the distance to the nearest pixel at most half opaque (or the image edge):
    /// outline points lie within 1.5 px of one, so this bounds the search from below.
    near_outside: Vec<f32>,
    bucket: i64,
    cols: i64,
    rows: i64,
    buckets: Vec<Vec<(f64, f64)>>,
}

impl OutlineDistance {
    pub fn new(alpha: &[u8], w: usize, h: usize) -> OutlineDistance {
        let (w, h) = (w as i64, h as i64);
        let a = |x: i64, y: i64| -> f64 {
            if x < 0 || y < 0 || x >= w || y >= h {
                0.0
            } else {
                alpha.get((y * w + x) as usize).copied().unwrap_or(0) as f64
            }
        };
        let bucket = 8i64;
        // Buckets cover -1..=w, -1..=h.
        let (cols, rows) = ((w + 2) / bucket + 1, (h + 2) / bucket + 1);
        let mut buckets = vec![Vec::new(); (cols * rows) as usize];
        let cross = |a0: f64, a1: f64| (127.5 - a0) / (a1 - a0);
        // Inside flags with a clear border of one pixel, so whole blocks can be skipped fast.
        let (pw, ph) = (w + 2, h + 2);
        let inside_flags: Vec<bool> = (0..ph)
            .flat_map(|y| (0..pw).map(move |x| (x - 1, y - 1)))
            .map(|(x, y)| a(x, y) > 127.0)
            .collect();
        let flag = |x: i64, y: i64| inside_flags.get(((y + 1) * pw + x + 1) as usize).copied().unwrap_or(false);
        for y in -1..h {
            for x in -1..w {
                let (i00, i10, i01, i11) = (flag(x, y), flag(x + 1, y), flag(x, y + 1), flag(x + 1, y + 1));
                if i00 == i10 && i00 == i01 && i00 == i11 {
                    continue;
                }
                let (a00, a10, a01, a11) = (a(x, y), a(x + 1, y), a(x, y + 1), a(x + 1, y + 1));
                let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
                if i00 != i10 {
                    sx += x as f64 + cross(a00, a10);
                    sy += y as f64;
                    n += 1.0;
                }
                if i01 != i11 {
                    sx += x as f64 + cross(a01, a11);
                    sy += (y + 1) as f64;
                    n += 1.0;
                }
                if i00 != i01 {
                    sx += x as f64;
                    sy += y as f64 + cross(a00, a01);
                    n += 1.0;
                }
                if i10 != i11 {
                    sx += (x + 1) as f64;
                    sy += y as f64 + cross(a10, a11);
                    n += 1.0;
                }
                if n > 0.0 {
                    let (px, py) = (sx / n, sy / n);
                    let (bx, by) = (((px + 1.0) as i64) / bucket, ((py + 1.0) as i64) / bucket);
                    if let Some(b) = buckets.get_mut((by.clamp(0, rows - 1) * cols + bx.clamp(0, cols - 1)) as usize) {
                        b.push((px, py));
                    }
                }
            }
        }
        let outside: Vec<bool> = inside_flags.iter().map(|f| !f).collect();
        let padded = crate::effects::distance_to_pub(&outside, pw as u32, ph as u32);
        let near_outside: Vec<f32> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| padded.get(((y + 1) * pw + x + 1) as usize).copied().unwrap_or(0.0))
            .collect();
        OutlineDistance {
            w,
            h,
            near_outside,
            bucket,
            cols,
            rows,
            buckets,
        }
    }

    /// [`within`](Self::within) for every pixel more than half opaque (`None` for the rest),
    /// on several threads where the platform has them.
    pub fn all_within(&self, alpha: &[u8], limit: f64) -> Vec<Option<f64>> {
        let w = self.w.max(1) as usize;
        let mut out = vec![None; alpha.len()];
        let row = |y: usize, dst: &mut [Option<f64>]| {
            for (x, d) in dst.iter_mut().enumerate() {
                if alpha.get(y * w + x).is_some_and(|a| *a > 127) {
                    *d = self.within(x as i64, y as i64, limit);
                }
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get).min(8);
            if threads > 1 && alpha.len() > 1 << 16 {
                let rows: Vec<DistanceRow<'_>> = out.chunks_mut(w).enumerate().collect();
                let mut parts: Vec<Vec<DistanceRow<'_>>> = (0..threads).map(|_| Vec::new()).collect();
                for (i, r) in rows.into_iter().enumerate() {
                    if let Some(p) = parts.get_mut(i % threads) {
                        p.push(r);
                    }
                }
                std::thread::scope(|scope| {
                    for part in parts {
                        let row = &row;
                        scope.spawn(move || {
                            for (y, dst) in part {
                                row(y, dst);
                            }
                        });
                    }
                });
                return out;
            }
        }
        for (y, dst) in out.chunks_mut(w).enumerate() {
            row(y, dst);
        }
        out
    }

    /// Distance from pixel (x, y)'s centre to the nearest outline point, if one is within
    /// `limit`.
    pub fn within(&self, x: i64, y: i64, limit: f64) -> Option<f64> {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            let far = self.near_outside.get((y * self.w + x) as usize).copied().unwrap_or(0.0) as f64;
            if far - 1.5 > limit {
                return None;
            }
        }
        let (bx, by) = ((x + 1) / self.bucket, (y + 1) / self.bucket);
        let mut best = f64::MAX;
        let mut ring = 0i64;
        loop {
            // Every point in ring r (Chebyshev, in buckets) is at least (r - 1) buckets away.
            let floor = ((ring - 1).max(0) * self.bucket) as f64;
            if floor * floor > best.min(limit * limit) || ring > self.cols.max(self.rows) {
                break;
            }
            for cy in by - ring..=by + ring {
                for cx in bx - ring..=bx + ring {
                    if (cy - by).abs() != ring && (cx - bx).abs() != ring {
                        continue;
                    }
                    if cx < 0 || cy < 0 || cx >= self.cols || cy >= self.rows {
                        continue;
                    }
                    for (px, py) in self.buckets.get((cy * self.cols + cx) as usize).into_iter().flatten() {
                        let d = (px - x as f64).powi(2) + (py - y as f64).powi(2);
                        if d < best {
                            best = d;
                        }
                    }
                }
            }
            ring += 1;
        }
        (best <= limit * limit).then(|| best.sqrt())
    }
}

/// The halftone grid of Halftone Dots and Lines: cells of `spacing` pixels turned by the
/// Direction and shifted by the seed (two numbers of [`MinStd`]: the second for x, the first for
/// y, each mapped to −1..1 and scaled by the spacing). Coordinates are in the object's image.
pub struct HalftoneGrid {
    pub spacing: f64,
    cos: f64,
    sin: f64,
    pub offset: (f64, f64),
}

impl HalftoneGrid {
    /// Spacing = Width × (1/15 + (1/4 − 1/15) × Feature Size / 100).
    pub fn new(width: f64, feature: f64, direction_deg: f64, seed: i64) -> HalftoneGrid {
        let spacing = width * (1.0 / 15.0 + (0.25 - 1.0 / 15.0) * feature / 100.0);
        let mut rng = MinStd::new(seed);
        let first = rng.next_state() as f64;
        let second = rng.next_state() as f64;
        let unit = |v: f64| 2.0 * v / 2_147_483_648.0 - 1.0;
        let a = direction_deg.to_radians();
        HalftoneGrid {
            spacing,
            cos: a.cos(),
            sin: a.sin(),
            offset: (spacing * unit(second), spacing * unit(first)),
        }
    }

    /// Image point to grid coordinates.
    pub fn to_grid(&self, x: f64, y: f64) -> (f64, f64) {
        let (xs, ys) = (x / self.spacing, y / self.spacing);
        (
            xs * self.cos - ys * self.sin + self.offset.0,
            xs * self.sin + ys * self.cos + self.offset.1,
        )
    }

    /// Grid coordinates to image point.
    pub fn to_image(&self, u: f64, v: f64) -> (f64, f64) {
        let (a, b) = (u - self.offset.0, v - self.offset.1);
        (
            (a * self.cos + b * self.sin) * self.spacing,
            (-a * self.sin + b * self.cos) * self.spacing,
        )
    }
}

/// Pixels' random values: the lattice hash of [`GradientNoise`] (both tables 0..4096, shuffled
/// together from the seed) giving each pixel position a value in 0..=1 (entry / 4095).
pub struct ProbabilityField {
    perm: Vec<u16>,
    index: Vec<u16>,
}

impl ProbabilityField {
    pub fn new(seed: i64) -> ProbabilityField {
        let mut rng = MinStd::new(seed);
        let mut perm: Vec<u16> = (0..LATTICE as u16).collect();
        let mut index: Vec<u16> = (0..LATTICE as u16).collect();
        for i in 0..LATTICE {
            let j = rng.below(LATTICE);
            perm.swap(i, j);
            index.swap(i, j);
        }
        ProbabilityField { perm, index }
    }

    pub fn at(&self, x: i64, y: i64) -> f64 {
        let mask = LATTICE as i64 - 1;
        let p = self.perm.get((x & mask) as usize).copied().unwrap_or(0) as usize;
        self.index.get(p ^ (y & mask) as usize).copied().unwrap_or(0) as f64 / (LATTICE - 1) as f64
    }
}

/// The outline points of [`OutlineDistance`] with the 2 × 2 block each came from (its top-left
/// pixel).
pub fn outline_points(alpha: &[u8], w: usize, h: usize) -> Vec<(i64, i64, f64, f64)> {
    let (w, h) = (w as i64, h as i64);
    let a = |x: i64, y: i64| -> f64 {
        if x < 0 || y < 0 || x >= w || y >= h {
            0.0
        } else {
            alpha.get((y * w + x) as usize).copied().unwrap_or(0) as f64
        }
    };
    let cross = |a0: f64, a1: f64| (127.5 - a0) / (a1 - a0);
    // Inside flags with a clear border, so whole blocks are skipped quickly.
    let pw = w + 2;
    let flags: Vec<bool> = (-1..=h)
        .flat_map(|y| (-1..=w).map(move |x| (x, y)))
        .map(|(x, y)| x >= 0 && y >= 0 && x < w && y < h && alpha.get((y * w + x) as usize).is_some_and(|v| *v > 127))
        .collect();
    let flag = |x: i64, y: i64| flags.get(((y + 1) * pw + x + 1) as usize).copied().unwrap_or(false);
    let mut out = Vec::new();
    for y in -1..h {
        for x in -1..w {
            let (i00, i10, i01, i11) = (flag(x, y), flag(x + 1, y), flag(x, y + 1), flag(x + 1, y + 1));
            if i00 == i10 && i00 == i01 && i00 == i11 {
                continue;
            }
            let (a00, a10, a01, a11) = (a(x, y), a(x + 1, y), a(x, y + 1), a(x + 1, y + 1));
            let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
            if i00 != i10 {
                sx += x as f64 + cross(a00, a10);
                sy += y as f64;
                n += 1.0;
            }
            if i01 != i11 {
                sx += x as f64 + cross(a01, a11);
                sy += (y + 1) as f64;
                n += 1.0;
            }
            if i00 != i01 {
                sx += x as f64;
                sy += y as f64 + cross(a00, a01);
                n += 1.0;
            }
            if i10 != i11 {
                sx += (x + 1) as f64;
                sy += y as f64 + cross(a10, a11);
                n += 1.0;
            }
            out.push((x, y, sx / n, sy / n));
        }
    }
    out
}

/// Distance from each pixel more than half opaque to the outline (infinite past `limit`, and
/// for the other pixels), found the way Alien Skin's bevels find it: each outline point is
/// offered to the four pixels of its block, and every pixel passes its nearest point on to its
/// neighbours, nearest first. Practically the exact nearest point, at any bevel width.
pub fn propagated_distance(alpha: &[u8], w: usize, h: usize, limit: f64) -> Vec<f64> {
    let d = propagated_distance_side(alpha, w, h, limit, false);
    d.iter().map(|&v| if v <= limit { v } else { f64::INFINITY }).collect()
}

/// [`propagated_distance`] over the pixels at most half opaque instead (`outside`): from each
/// to the outline (Eye Candy's outside bevels). Shared, and possibly measured further than
/// `limit` (a pixel beyond it may show a finite distance above `limit`): reused while the
/// object's alpha and the side stay the same and the limit doesn't grow, so dragging a bevel's
/// sliders (Width only when it shrinks) doesn't measure again.
pub fn propagated_distance_side(alpha: &[u8], w: usize, h: usize, limit: f64, outside: bool) -> std::sync::Arc<Vec<f64>> {
    let key = cache_key(alpha, w, h, outside);
    if let Ok(cache) = DISTANCE_CACHE.lock()
        && let Some((k, lim, d)) = cache.as_ref()
        && *k == key
        && *lim >= limit
    {
        return d.clone();
    }
    let d = std::sync::Arc::new(measure_distance(alpha, w, h, limit, outside));
    if let Ok(mut cache) = DISTANCE_CACHE.lock() {
        *cache = Some((key, limit, d.clone()));
    }
    d
}

/// The last measured distances: their key, how far they reach and the values.
type CachedDistances = Option<(u64, f64, std::sync::Arc<Vec<f64>>)>;

static DISTANCE_CACHE: std::sync::Mutex<CachedDistances> = std::sync::Mutex::new(None);

/// A hash of the alpha plane and its shape (FNV-1a over 8-byte words).
pub fn cache_key(alpha: &[u8], w: usize, h: usize, outside: bool) -> u64 {
    let mut z: u64 = 0xcbf2_9ce4_8422_2325 ^ (w as u64) ^ ((h as u64) << 32) ^ u64::from(outside);
    for c in alpha.chunks(8) {
        let mut v = 0u64;
        for (i, b) in c.iter().enumerate() {
            v |= (*b as u64) << (8 * i);
        }
        z = (z ^ v).wrapping_mul(0x0100_0000_01b3);
    }
    z
}

fn measure_distance(alpha: &[u8], w: usize, h: usize, limit: f64, outside: bool) -> Vec<f64> {
    let n = w * h;
    let points = outline_points(alpha, w, h);
    let mut best: Vec<(f64, u32)> = vec![(f64::INFINITY, u32::MAX); n];
    // Nearest first, a bucket per half pixel of distance; a pixel improved later is simply
    // queued again, so the order only matters for speed.
    let buckets_n = (limit.max(0.0) * 2.0) as usize + 2;
    let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); buckets_n];
    let limit2 = limit * limit;
    let inside = |x: i64, y: i64| -> Option<usize> {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            return None;
        }
        let i = y as usize * w + x as usize;
        alpha.get(i).is_some_and(|a| (*a > 127) != outside).then_some(i)
    };
    // Offer point k to pixel i; the bucket it was queued in, if it improved.
    let offer = |best: &mut Vec<(f64, u32)>, buckets: &mut Vec<Vec<usize>>, i: usize, k: u32| -> Option<usize> {
        let &(_, _, px, py) = points.get(k as usize)?;
        let (x, y) = ((i % w) as f64, (i / w) as f64);
        let d2 = (px - x).powi(2) + (py - y).powi(2);
        if d2 > limit2 {
            return None;
        }
        let b = best.get_mut(i)?;
        if d2 >= b.0 {
            return None;
        }
        *b = (d2, k);
        let q = (d2.sqrt() * 2.0) as usize;
        buckets.get_mut(q)?.push(i);
        Some(q)
    };
    for (k, &(bx, by, _, _)) in points.iter().enumerate() {
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            if let Some(i) = inside(bx + dx, by + dy) {
                let _ = offer(&mut best, &mut buckets, i, k as u32);
            }
        }
    }
    let mut b = 0;
    while b < buckets.len() {
        let Some(i) = buckets.get_mut(b).and_then(Vec::pop) else {
            b += 1;
            continue;
        };
        let Some(&(d2, k)) = best.get(i) else { continue };
        // Stale: improved since it was queued here.
        if (d2.sqrt() * 2.0) as usize != b {
            continue;
        }
        let (x, y) = ((i % w) as i64, (i / w) as i64);
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
            if let Some(j) = inside(x + dx, y + dy)
                && let Some(q) = offer(&mut best, &mut buckets, j, k)
            {
                // Rarely a neighbour lands nearer than the bucket being worked through.
                b = b.min(q);
            }
        }
    }
    best.iter().map(|b| b.0.sqrt()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minstd_matches_park_miller() {
        // The classic check: from seed 1, the 10000th number is 1043618065.
        let mut r = MinStd::new(1);
        let mut v = 0;
        for _ in 0..10_000 {
            v = r.next_state();
        }
        assert_eq!(v, 1_043_618_065);
        assert_eq!(MinStd::new(0).next_state(), 16807);
    }

    #[test]
    fn propagation_finds_the_nearest_outline_point() {
        // A 41 px opaque square: its centre is 20.5 px from the outline points beside it.
        let (w, h) = (61usize, 61usize);
        let mut a = vec![0u8; w * h];
        for y in 10..51 {
            for x in 10..51 {
                a[y * w + x] = 255;
            }
        }
        let d = propagated_distance(&a, w, h, 1000.0);
        assert!((d[30 * w + 30] - 20.5f64.hypot(0.5)).abs() < 1e-9, "{}", d[30 * w + 30]);
        assert!((d[30 * w + 12] - 2.5f64.hypot(0.5)).abs() < 1e-9);
        assert!(d[5 * w + 5].is_infinite());
    }

    #[test]
    fn straight_edge_points_sit_between_pixels() {
        // An opaque square: outline points along its top run half a pixel above the first row,
        // one per pixel gap (between centres), so the first row's centres are sqrt(0.5) from it.
        let (w, h) = (20usize, 20usize);
        let mut a = vec![0u8; w * h];
        for y in 5..15 {
            for x in 5..15 {
                a[y * w + x] = 255;
            }
        }
        let d = OutlineDistance::new(&a, w, h);
        let near = d.within(9, 5, 5.0).unwrap();
        assert!((near - 0.5f64.hypot(0.5)).abs() < 1e-9, "{near}");
        let deeper = d.within(9, 8, 5.0).unwrap();
        assert!((deeper - 3.5f64.hypot(0.5)).abs() < 1e-9, "{deeper}");
        assert!(d.within(9, 9, 1.0).is_none());
    }
}
