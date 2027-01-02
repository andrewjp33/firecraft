//! The faster copy of zopfli in `vendor/` must make the same files as the original, byte for byte: PNG level 7 is for
//! the smallest file. The checksums are the original's (zopfli 0.8.4).

/// Runs, patterns, noise, and copies, in `size` bytes.
fn data(seed: u64, size: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut random = move |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as usize % n
    };
    let colors = 1 + random(256);
    let mut d = Vec::with_capacity(size);
    while d.len() < size {
        let left = size - d.len();
        match random(4) {
            0 => {
                let (byte, length) = (random(colors) as u8, 1 + [5, 600, 5000, 140_000][random(4)]);
                d.extend(vec![byte; (1 + random(length)).min(left)]);
            }
            1 => {
                let pattern: Vec<u8> = (0..1 + random(9)).map(|_| random(colors) as u8).collect();
                d.extend(pattern.iter().cycle().take((1 + random(4000)).min(left)));
            }
            2 => d.extend((0..(1 + random(900)).min(left)).map(|_| random(colors) as u8)),
            _ if d.is_empty() => d.push(7),
            _ => {
                let from = d.len() - 1 - random(d.len().min(40_000));
                for k in from..from + (1 + random(700)).min(left) {
                    d.push(d[k]);
                }
            }
        }
    }
    d
}

/// The length and an FNV-1a hash of what comes out.
fn compressed(data: &[u8]) -> (usize, u64) {
    let mut out = Vec::new();
    zopfli::compress(zopfli::Options::default(), zopfli::Format::Zlib, data, &mut out).unwrap();
    (out.len(), out.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)))
}

#[test]
fn the_faster_zopfli_makes_the_same_files() {
    let expected: [(u64, usize, usize, u64); 11] = [
        (1, 0, 8, 0xccd39c3429af6317),
        (2, 1, 9, 0x544d0f8040d99483),
        (3, 3, 11, 0x4c45e7c6c03bf9fa),
        (4, 40, 50, 0x8f995cf3ba405962),
        (5, 300, 198, 0x4726a8640a1e2b56),
        (6, 2500, 640, 0x1309276ca927337f),
        (7, 20000, 1199, 0xdde2b0bb84add157),
        (8, 70000, 414, 0xe797d96f3dc93a37),
        (9, 150000, 1816, 0x9f9f6c90237c844d),
        (10, 300000, 11457, 0x5fc007a067f0d3a9),
        (11, 1100000, 17424, 0x37bad994a580ed2b),
    ];
    for (seed, size, length, hash) in expected {
        let (l, h) = compressed(&data(seed, size));
        assert_eq!((l, h), (length, hash), "{size} bytes");
    }
}
