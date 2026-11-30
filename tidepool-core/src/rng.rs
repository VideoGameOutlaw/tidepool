//! A small, seedable PCG-XSH-RR generator.
//!
//! The generator is deliberately self-contained so that simulations are
//! reproducible on every platform.  It keeps both the 64-bit state and the
//! stream increment in the struct; serialising both is enough to resume a run
//! exactly where it stopped.

/// A PCG-XSH-RR 64/32 generator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rng {
    state: u64,
    inc: u64,
}

impl Rng {
    /// Create a generator.  Two generators made with the same seed produce the
    /// same stream forever.
    pub fn new(seed: u64) -> Self {
        let mut rng = Self {
            state: 0,
            inc: (seed << 1) | 1,
        };
        rng.next_u32();
        rng.state = rng.state.wrapping_add(seed ^ 0x9e37_79b9_7f4a_7c15);
        rng.next_u32();
        rng
    }

    /// Restore a generator from its serialised state.
    pub fn from_state(state: u64, inc: u64) -> Self {
        Self { state, inc }
    }

    pub fn state(&self) -> u64 {
        self.state
    }

    pub fn increment(&self) -> u64 {
        self.inc
    }

    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(self.inc);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        let rot = (old >> 59) as u32;
        xorshifted.rotate_right(rot)
    }

    pub fn next_u64(&mut self) -> u64 {
        (u64::from(self.next_u32()) << 32) | u64::from(self.next_u32())
    }

    /// Uniform in `[0, 1)` with 53 bits of precision.
    pub fn next_f64(&mut self) -> f64 {
        const SCALE: f64 = 1.0 / 9_007_199_254_740_992.0; // 2^-53
        ((self.next_u64() >> 11) as f64) * SCALE
    }

    /// Uniform in `[0, n)`, without modulo bias.
    pub fn below(&mut self, n: u64) -> u64 {
        assert!(n > 0, "below(0) is undefined");
        let threshold = n.wrapping_neg() % n;
        loop {
            let r = self.next_u64();
            if r >= threshold {
                return r % n;
            }
        }
    }

    pub fn range(&mut self, min: f64, max: f64) -> f64 {
        min + self.next_f64() * (max - min)
    }

    pub fn range_usize(&mut self, min: usize, max: usize) -> usize {
        assert!(max > min, "range_usize requires max > min");
        min + self.below((max - min) as u64) as usize
    }

    /// A standard normal deviate (Box-Muller).
    pub fn gaussian(&mut self, mean: f64, stddev: f64) -> f64 {
        // u1 is never zero because next_f64 can return 0.0 only with
        // probability 2^-53, and we nudge it away from the logarithm's pole.
        let u1 = self.next_f64().max(f64::MIN_POSITIVE);
        let u2 = self.next_f64();
        let z = (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos();
        mean + z * stddev
    }

    pub fn chance(&mut self, probability: f64) -> bool {
        self.next_f64() < probability
    }

    pub fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = self.below((i + 1) as u64) as usize;
            slice.swap(i, j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_stream() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        for _ in 0..10_000 {
            assert_eq!(a.next_u32(), b.next_u32());
        }
        assert_eq!(a.state(), b.state());
    }

    #[test]
    fn different_seeds_diverge() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(43);
        let va: Vec<u32> = (0..32).map(|_| a.next_u32()).collect();
        let vb: Vec<u32> = (0..32).map(|_| b.next_u32()).collect();
        assert_ne!(va, vb);
    }

    #[test]
    fn resume_from_saved_state() {
        let mut original = Rng::new(7);
        for _ in 0..17 {
            original.next_u32();
        }
        let mut resumed = Rng::from_state(original.state(), original.increment());
        for _ in 0..100 {
            assert_eq!(original.next_u32(), resumed.next_u32());
        }
    }

    #[test]
    fn f64_is_in_unit_interval() {
        let mut rng = Rng::new(0);
        for _ in 0..100_000 {
            let v = rng.next_f64();
            assert!((0.0..1.0).contains(&v), "value {v} outside [0, 1)");
        }
    }

    #[test]
    fn f64_mean_is_close_to_half() {
        let mut rng = Rng::new(99);
        let n = 200_000;
        let sum: f64 = (0..n).map(|_| rng.next_f64()).sum();
        let mean = sum / f64::from(n);
        assert!((mean - 0.5).abs() < 0.005, "mean was {mean}");
    }

    #[test]
    fn f64_buckets_are_roughly_uniform() {
        let mut rng = Rng::new(1234);
        let mut buckets = [0u32; 10];
        let n = 100_000;
        for _ in 0..n {
            let b = (rng.next_f64() * 10.0) as usize;
            buckets[b.min(9)] += 1;
        }
        for &count in &buckets {
            let expected = n / 10;
            let delta = (count as i64 - expected as i64).unsigned_abs();
            assert!(delta < 1500, "bucket counts {buckets:?}");
        }
    }

    #[test]
    fn gaussian_moments() {
        let mut rng = Rng::new(5);
        let n = 200_000;
        let mut sum = 0.0;
        let mut sum_sq = 0.0;
        for _ in 0..n {
            let v = rng.gaussian(2.0, 3.0);
            sum += v;
            sum_sq += v * v;
        }
        let mean = sum / f64::from(n);
        let var = sum_sq / f64::from(n) - mean * mean;
        assert!((mean - 2.0).abs() < 0.05, "mean {mean}");
        assert!((var.sqrt() - 3.0).abs() < 0.05, "sd {}", var.sqrt());
    }

    #[test]
    fn below_is_in_range() {
        let mut rng = Rng::new(8);
        for n in 1..64u64 {
            for _ in 0..50 {
                assert!(rng.below(n) < n);
            }
        }
    }

    #[test]
    fn chance_edges() {
        let mut rng = Rng::new(1);
        assert!(!rng.chance(0.0));
        assert!(rng.chance(1.0));
    }
}
