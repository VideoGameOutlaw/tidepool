//! Small deterministic noise functions for textures.

pub fn hash2(x: i32, y: i32, seed: u32) -> f64 {
    let mut h = (x as u32)
        .wrapping_mul(0x9e37_79b1)
        .wrapping_add((y as u32).wrapping_mul(0x85eb_ca77))
        .wrapping_add(seed.wrapping_mul(0xc2b2_ae35));
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    f64::from(h & 0xffff) / 65535.0
}

pub fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn value_noise(x: f64, y: f64, seed: u32) -> f64 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash2(xi, yi, seed);
    let b = hash2(xi + 1, yi, seed);
    let c = hash2(xi, yi + 1, seed);
    let d = hash2(xi + 1, yi + 1, seed);
    let top = a + (b - a) * sx;
    let bottom = c + (d - c) * sx;
    top + (bottom - top) * sy
}

/// Four octaves of value noise, normalised to `[0, 1]`.
pub fn fbm(mut x: f64, mut y: f64, seed: u32) -> f64 {
    let mut sum = 0.0;
    let mut amplitude = 0.5;
    for octave in 0..4 {
        sum += amplitude * value_noise(x, y, seed + octave);
        x = x * 2.03 + 11.7;
        y = y * 2.03 + 5.3;
        amplitude *= 0.5;
    }
    sum / 0.9375
}

/// Refracted-light caustics: an iterated domain warp whose folds pile up into
/// bright filaments.  Returns roughly `[0, 1]`, with thin peaks.
pub fn caustic(x: f64, y: f64, time: f64) -> f64 {
    const INTENSITY: f64 = 0.0055;
    let (px, py) = (x - 250.0, y - 250.0);
    let (mut ix, mut iy) = (px, py);
    let mut sum = 1.0;
    for n in 0..4 {
        let t = time * (1.0 - 3.5 / f64::from(n + 1));
        let nx = px + (t - ix).cos() + (t + iy).sin();
        let ny = py + (t - iy).sin() + (t + ix).cos();
        (ix, iy) = (nx, ny);
        let a = px * INTENSITY / (ix + t).sin();
        let b = py * INTENSITY / (iy + t).cos();
        sum += 1.0 / a.hypot(b).max(1e-9);
    }
    let c = 1.17 - (sum / 4.0).powf(1.4);
    c.abs().powi(8).min(1.0)
}

/// Ordered 4x4 Bayer threshold in `[-0.5, 0.5)`.
pub fn bayer(x: usize, y: usize) -> f64 {
    const M: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    (f64::from(M[y % 4][x % 4]) + 0.5) / 16.0 - 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_bounded_and_continuous() {
        for i in 0..2_000 {
            let x = f64::from(i) * 0.037;
            let y = f64::from(i) * 0.051;
            let v = fbm(x, y, 3);
            assert!((0.0..=1.0).contains(&v));
            assert!((value_noise(x + 1e-5, y, 3) - value_noise(x, y, 3)).abs() < 1e-3);
            assert!((0.0..=1.0).contains(&caustic(x, y, 1.3)));
        }
    }

    #[test]
    fn bayer_levels_are_evenly_spread() {
        let mut levels: Vec<i32> = (0..16)
            .map(|i| ((bayer(i % 4, i / 4) + 0.5) * 16.0 - 0.5).round() as i32)
            .collect();
        levels.sort_unstable();
        assert_eq!(levels, (0..16).collect::<Vec<_>>());
    }
}
