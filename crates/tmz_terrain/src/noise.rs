//! Hashing and smooth value noise, all deterministic.

/// A well-mixed 64-bit hash of a few integers and a seed.
pub(crate) fn hash(seed: u64, a: i64, b: i64) -> u64 {
    let mut z = seed ^ (a as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (b as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Hash as a float in `0..1`.
pub(crate) fn hash01(seed: u64, a: i64, b: i64) -> f32 {
    (hash(seed, a, b) >> 40) as f32 / (1u64 << 24) as f32
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Value noise in `0..1` with a feature size of `scale` units.
pub(crate) fn value(seed: u64, x: f32, y: f32, scale: f32) -> f32 {
    let (fx, fy) = (x / scale, y / scale);
    let (ix, iy) = (fx.floor(), fy.floor());
    let (tx, ty) = (smooth(fx - ix), smooth(fy - iy));
    let (ix, iy) = (ix as i64, iy as i64);
    let a = hash01(seed, ix, iy);
    let b = hash01(seed, ix + 1, iy);
    let c = hash01(seed, ix, iy + 1);
    let d = hash01(seed, ix + 1, iy + 1);
    let top = a + (b - a) * tx;
    let bottom = c + (d - c) * tx;
    top + (bottom - top) * ty
}

/// Fractal noise: a few octaves of [`value`], in `0..1`.
pub(crate) fn fbm(seed: u64, x: f32, y: f32, scale: f32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut s = scale;
    let mut norm = 0.0;
    for octave in 0..4 {
        sum += amp * value(seed.wrapping_add(octave), x, y, s);
        norm += amp;
        amp *= 0.5;
        s *= 0.5;
    }
    sum / norm
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_deterministic_and_in_range() {
        for i in 0..500 {
            let (x, y) = (i as f32 * 7.3, i as f32 * 3.1);
            let v = fbm(1, x, y, 40.0);
            assert!((0.0..=1.0).contains(&v));
            assert_eq!(v, fbm(1, x, y, 40.0));
        }
    }
}

/// 0 below `lo`, 1 above `hi`, a smooth S-curve between.
pub(crate) fn smoothstep(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
