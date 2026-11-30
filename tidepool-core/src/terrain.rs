//! Fixed scenery generated from the seed: sand floor, rocks and kelp.
//!
//! Terrain never changes during a run, so it is regenerated on load instead of
//! being written to the save file.  It is not only decoration: animals cannot
//! swim below the floor and kelp hides small prey from predators.

use crate::rng::Rng;

#[derive(Clone, Debug, PartialEq)]
pub struct Kelp {
    pub x: f64,
    /// Height above the floor, in world units.
    pub height: f64,
    /// Horizontal drift of the tip from the root.
    pub lean: f64,
    pub phase: f64,
    /// Frond tone in `[0, 1]`, from olive to bright green.
    pub tone: f64,
    /// Stands in front of the animals' plane rather than behind it.
    pub near: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rock {
    pub x: f64,
    pub radius_x: f64,
    pub radius_y: f64,
    pub tone: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Anemone {
    pub x: f64,
    pub size: f64,
    pub phase: f64,
    pub tone: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Terrain {
    pub kelp: Vec<Kelp>,
    pub rocks: Vec<Rock>,
    pub anemones: Vec<Anemone>,
    width: f64,
    height: f64,
    waves: [(f64, f64, f64); 3],
    shelter: Vec<f64>,
    cols: usize,
    rows: usize,
}

impl Terrain {
    pub fn generate(width: f64, height: f64, cols: usize, rows: usize, seed: u64) -> Self {
        // A separate stream keeps the scenery independent of the ecology.
        let mut rng = Rng::new(seed ^ 0x7e44_a117_5ea0_0001);
        let tau = std::f64::consts::TAU;
        let waves = [
            (
                tau / (width * 0.9),
                rng.range(0.0, tau),
                height * rng.range(0.016, 0.026),
            ),
            (
                tau / (width * 0.31),
                rng.range(0.0, tau),
                height * rng.range(0.008, 0.014),
            ),
            (
                tau / (width * 0.11),
                rng.range(0.0, tau),
                height * rng.range(0.002, 0.004),
            ),
        ];

        let mut kelp = Vec::new();
        let groves = (width / 19.0).round().max(2.0) as usize;
        for g in 0..groves {
            let centre = (g as f64 + rng.range(0.25, 0.75)) / groves as f64 * width;
            let stems = 3 + (rng.next_f64() * 3.0) as usize;
            let grove_height = rng.range(0.34, 0.66);
            let lean = rng.range(-0.05, 0.05) * width;
            for s in 0..stems {
                let offset = (s as f64 - (stems - 1) as f64 * 0.5) * rng.range(2.0, 3.0);
                kelp.push(Kelp {
                    x: (centre + offset).clamp(width * 0.05, width * 0.95),
                    height: height * grove_height * rng.range(0.62, 1.12),
                    lean: lean + rng.range(-3.0, 3.0),
                    phase: rng.range(0.0, tau),
                    tone: rng.next_f64(),
                    near: rng.chance(0.28),
                });
            }
        }

        let rock_count = (width / 13.0).round().max(2.0) as usize;
        let rocks = (0..rock_count)
            .map(|i| {
                let big = rng.chance(0.4);
                let radius_x = if big {
                    rng.range(3.8, 6.8)
                } else {
                    rng.range(1.2, 2.6)
                };
                Rock {
                    x: (i as f64 + rng.range(0.05, 0.95)) / rock_count as f64 * width,
                    radius_x,
                    radius_y: radius_x * rng.range(0.55, 0.85),
                    tone: rng.next_f64(),
                }
            })
            .collect();

        let anemone_count = (width / 11.0).round().max(2.0) as usize;
        let anemones = (0..anemone_count)
            .map(|_| Anemone {
                x: rng.range(2.0, width - 2.0),
                size: rng.range(1.2, 2.6),
                phase: rng.range(0.0, tau),
                tone: rng.next_f64(),
            })
            .collect();

        let mut terrain = Self {
            kelp,
            rocks,
            anemones,
            width,
            height,
            waves,
            shelter: Vec::new(),
            cols,
            rows,
        };
        terrain.shelter = terrain.compute_shelter();
        terrain
    }

    /// World-space y of the sand surface below `x`.
    pub fn floor_y(&self, x: f64) -> f64 {
        let wave: f64 = self
            .waves
            .iter()
            .map(|&(k, phase, amplitude)| amplitude * (k * x + phase).sin())
            .sum();
        self.height * 0.885 + wave
    }

    /// Width of the rocky rim on either side, which animals do not enter.
    pub fn rim(&self) -> f64 {
        self.width * 0.025
    }

    /// Horizontal offset of a frond's still centre line at `t` in `[0, 1]`.
    pub fn frond_x(kelp: &Kelp, t: f64) -> f64 {
        kelp.x + kelp.lean * t * t + (t * 4.2 + kelp.phase).sin() * 1.7 * t
    }

    /// How well a small animal is hidden at a position, in `[0, 1]`.
    pub fn shelter_at(&self, x: f64, y: f64) -> f64 {
        let cx = (x.max(0.0) as usize).min(self.cols - 1);
        let cy = (y.max(0.0) as usize).min(self.rows - 1);
        self.shelter[cy * self.cols + cx]
    }

    fn compute_shelter(&self) -> Vec<f64> {
        let mut grid = vec![0.0_f64; self.cols * self.rows];
        for (i, value) in grid.iter_mut().enumerate() {
            let x = (i % self.cols) as f64 + 0.5;
            let y = (i / self.cols) as f64 + 0.5;
            for kelp in &self.kelp {
                let floor = self.floor_y(kelp.x);
                let t = (floor - y) / kelp.height;
                if !(0.0..=1.0).contains(&t) {
                    continue;
                }
                let gap = (x - Self::frond_x(kelp, t)).abs();
                *value += (1.0 - gap / 2.6).max(0.0) * 0.6;
            }
            *value = value.min(1.0);
        }
        grid
    }

    pub fn width(&self) -> f64 {
        self.width
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terrain(seed: u64) -> Terrain {
        Terrain::generate(96.0, 48.0, 96, 48, seed)
    }

    #[test]
    fn terrain_depends_only_on_its_seed() {
        assert_eq!(terrain(4), terrain(4));
        assert_ne!(terrain(4), terrain(5));
    }

    #[test]
    fn floor_is_low_and_gently_sloped() {
        for seed in 0..20 {
            let t = terrain(seed);
            for i in 0..960 {
                let x = f64::from(i) * 0.1;
                let y = t.floor_y(x);
                assert!((48.0 * 0.82..48.0 * 0.95).contains(&y), "floor {y}");
                assert!((t.floor_y(x + 0.1) - y).abs() < 0.08);
            }
        }
    }

    #[test]
    fn shelter_exists_only_around_kelp() {
        let t = terrain(9);
        let k = &t.kelp[0];
        let mid = t.floor_y(k.x) - k.height * 0.5;
        assert!(t.shelter_at(Terrain::frond_x(k, 0.5), mid) > 0.3);
        // Every frond ends well below the surface, so the top row is open.
        assert!((0..96).all(|x| t.shelter_at(f64::from(x), 0.5) == 0.0));
        let open = t.shelter.iter().filter(|&&s| s == 0.0).count();
        assert!(open > t.shelter.len() / 3, "pool is overgrown");
    }
}
