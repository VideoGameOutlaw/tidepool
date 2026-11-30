//! Environment clocks and the three matter fields.
//!
//! Plankton, detritus and dissolved nutrient live on a unit grid.  Every flow
//! subtracts from one store exactly what it adds to another:
//!
//! ```text
//! nutrient --photosynthesis--> plankton --senescence--> detritus
//!    ^                            |                        |
//!    +-------- respiration -------+------ mineralisation --+
//! ```

use std::f64::consts::TAU;

use crate::world::{Config, World};

/// Plankton respired back to dissolved nutrient, per tick.
const PLANKTON_RESPIRATION: f64 = 0.0022;
/// Detritus mineralised back to dissolved nutrient, per tick.
const MINERALISATION: f64 = 0.0058;
/// Fraction of suspended detritus that falls one cell per tick.
const SINKING: f64 = 0.16;
/// Light absorbed over the full depth of the pool (Beer-Lambert exponent).
pub const ABSORPTION: f64 = 1.35;
/// Days in a spring-neap cycle.
const SPRING_NEAP_DAYS: f64 = 14.0;

/// The state of the sky and the sea at one instant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Environment {
    /// Surface light in `[0, 1]`.
    pub light: f64,
    /// Tide height in `[0, 1]`.
    pub water_level: f64,
    /// World-space y of the waterline.
    pub water_line: f64,
    /// Warmth of the season in `[0, 1]`.
    pub season: f64,
    /// Fraction of the day elapsed: 0 is midnight and 0.5 is noon.
    pub time_of_day: f64,
}

impl Environment {
    /// The clocks are closed-form, so a renderer may also ask for an instant
    /// between two ticks.
    pub fn at(config: &Config, t: f64) -> Self {
        let day = config.day_length.max(1) as f64;
        let tide = config.tide_length.max(1) as f64;
        let year = day * config.season_length_days.max(1) as f64;
        let season = 0.5 + 0.5 * (TAU * t / year).sin();
        let diurnal = 0.5 * (1.0 - (TAU * t / day).cos());
        let light = (diurnal * (0.82 + 0.18 * season)).clamp(0.0, 1.0);
        let spring = (TAU * t / (day * SPRING_NEAP_DAYS)).sin();
        let water_level = 0.5 + (0.28 + 0.07 * spring) * (TAU * t / tide).sin();
        Self {
            light,
            water_level,
            water_line: config.world_height * (0.035 + 0.15 * (1.0 - water_level)),
            season,
            time_of_day: (t / day).fract(),
        }
    }
}

impl World {
    pub(crate) fn update_environment(&mut self) {
        let env = Environment::at(&self.config, self.tick as f64);
        self.light = env.light;
        self.water_level = env.water_level;
        self.water_line = env.water_line;
        self.season = env.season;
    }

    /// Light reaching world depth `y`, including water absorption.
    pub fn light_at(&self, y: f64) -> f64 {
        let depth =
            ((y - self.water_line) / (self.config.world_height - self.water_line)).clamp(0.0, 1.0);
        self.light * (-ABSORPTION * depth).exp()
    }

    pub(crate) fn update_fields(&mut self) {
        self.grow_and_decay();
        self.sink_detritus();
        let (cols, rows) = (self.cols, self.rows);
        let scratch = &mut self.scratch;
        diffuse(
            &mut self.plankton,
            scratch,
            cols,
            rows,
            self.config.plankton_diffusion,
        );
        diffuse(
            &mut self.nutrient,
            scratch,
            cols,
            rows,
            self.config.nutrient_diffusion,
        );
    }

    fn grow_and_decay(&mut self) {
        let capacity = self.config.plankton_capacity.max(1e-6);
        let half_saturation = self.config.nutrient_half_saturation.max(1e-6);
        // Warm water speeds up both growth and decomposition.
        let warmth = 0.94 + 0.12 * self.season;
        let mineralisation = (MINERALISATION * warmth).min(1.0);

        for y in 0..self.rows {
            let wy = y as f64 + 0.5;
            let submerged = smoothstep(self.water_line - 0.5, self.water_line + 1.5, wy);
            let light = self.light_at(wy) * submerged;
            for x in 0..self.cols {
                let i = y * self.cols + x;
                let p = self.plankton[i];
                let n = self.nutrient[i];
                let d = self.detritus[i];

                let monod = n / (n + half_saturation);
                let room = (1.0 - p / capacity).max(0.0);
                let growth = (self.config.plankton_growth * warmth * light * monod * room * p)
                    .clamp(0.0, n.max(0.0));
                let respired = PLANKTON_RESPIRATION * p;
                // Stranded cells above the tide line die quickly.
                let shed = (self.config.plankton_maintenance * p + 0.03 * p * (1.0 - submerged))
                    .min(p - respired);
                let mineralised = mineralisation * d;

                self.plankton[i] = p + growth - respired - shed;
                self.detritus[i] = d + shed - mineralised;
                self.nutrient[i] = n - growth + respired + mineralised;
                self.solar_in += growth;
                self.heat_out += respired + mineralised;
            }
        }
    }

    fn sink_detritus(&mut self) {
        for x in 0..self.cols {
            let floor = (self.terrain.floor_y(x as f64 + 0.5) as usize).min(self.rows - 1);
            // Bottom-up so that matter falls at most one cell per tick.
            for y in (0..floor).rev() {
                let i = y * self.cols + x;
                let flux = SINKING * self.detritus[i];
                self.detritus[i] -= flux;
                self.detritus[i + self.cols] += flux;
            }
        }
    }
}

pub(crate) fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Explicit five-point diffusion with closed walls.  Fluxes are antisymmetric
/// between neighbours, so the total is unchanged up to rounding.
pub(crate) fn diffuse(
    field: &mut Vec<f64>,
    scratch: &mut Vec<f64>,
    cols: usize,
    rows: usize,
    rate: f64,
) {
    if rate <= 0.0 {
        return;
    }
    // Stable for k <= 1/4.
    let k = (rate * 0.25).min(0.2);
    scratch.clear();
    scratch.extend_from_slice(field);
    for y in 0..rows {
        let row = y * cols;
        for x in 0..cols {
            let i = row + x;
            let here = field[i];
            let mut sum = 0.0;
            if x > 0 {
                sum += field[i - 1] - here;
            }
            if x + 1 < cols {
                sum += field[i + 1] - here;
            }
            if y > 0 {
                sum += field[i - cols] - here;
            }
            if y + 1 < rows {
                sum += field[i + cols] - here;
            }
            scratch[i] += k * sum;
        }
    }
    std::mem::swap(field, scratch);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diffusion_is_conservative_symmetric_and_flattens() {
        let (cols, rows) = (21, 21);
        let mut field = vec![0.0; cols * rows];
        field[10 * cols + 10] = 7.0;
        let mut scratch = Vec::new();
        for _ in 0..40 {
            diffuse(&mut field, &mut scratch, cols, rows, 0.6);
        }
        assert!((field.iter().sum::<f64>() - 7.0).abs() < 1e-12);
        for d in 1..=10 {
            let east = field[10 * cols + 10 + d];
            let west = field[10 * cols + 10 - d];
            let north = field[(10 - d) * cols + 10];
            assert!((east - west).abs() < 1e-14 && (east - north).abs() < 1e-14);
            assert!(east < field[10 * cols + 10 + d - 1]);
        }
    }

    #[test]
    fn point_source_variance_grows_as_2dt() {
        // With D = k per tick the one-axis variance of a point source is 2kt.
        let (cols, rows) = (101, 101);
        let mut field = vec![0.0; cols * rows];
        field[50 * cols + 50] = 1.0;
        let mut scratch = Vec::new();
        for _ in 0..100 {
            diffuse(&mut field, &mut scratch, cols, rows, 0.4);
        }
        let variance: f64 = field
            .iter()
            .enumerate()
            .map(|(i, v)| v * ((i % cols) as f64 - 50.0).powi(2))
            .sum();
        assert!((variance - 2.0 * 0.1 * 100.0).abs() < 1e-6, "{variance}");
    }

    #[test]
    fn clocks_have_the_stated_periods() {
        let config = Config::default();
        let day = config.day_length as f64;
        assert!(Environment::at(&config, 0.0).light < 1e-12);
        assert!(Environment::at(&config, day * 0.5).light > 0.8);
        assert!(Environment::at(&config, day).light < 1e-12);
        let quarter = config.tide_length as f64 * 0.25;
        let high = Environment::at(&config, quarter);
        let low = Environment::at(&config, 3.0 * quarter);
        assert!(high.water_level > 0.75 && low.water_level < 0.25);
        assert!(high.water_line < low.water_line);
    }

    #[test]
    fn shore_takes_little_of_the_picture() {
        let config = Config::default();
        let mut shallowest = f64::MAX;
        let mut deepest = 0.0_f64;
        for t in 0..20_000 {
            let line = Environment::at(&config, f64::from(t)).water_line / config.world_height;
            shallowest = shallowest.min(line);
            deepest = deepest.max(line);
        }
        assert!(shallowest < 0.07, "highest tide leaves {shallowest}");
        assert!(deepest < 0.18, "lowest tide leaves {deepest}");
    }
}
