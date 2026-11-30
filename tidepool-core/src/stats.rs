//! Headless runs, summary statistics and the state digest.

use crate::genome::{Genome, Guild};
use crate::world::World;

#[derive(Clone, Debug)]
pub struct HeadlessStats {
    pub seed: u64,
    pub days: u64,
    pub final_tick: u64,
    pub final_population: usize,
    pub peak_population: usize,
    pub min_population: usize,
    pub mean_population: f64,
    pub alive_species: usize,
    pub total_species: usize,
    pub extinctions: usize,
    pub births: u64,
    pub deaths: u64,
    pub kills: u64,
    pub migrants: u64,
    pub matter_error: f64,
    pub energy_error: f64,
    pub population_history: Vec<usize>,
    pub species_history: Vec<usize>,
    /// Daily counts per guild, in [`Guild`] order.
    pub guild_history: Vec<[usize; 4]>,
}

impl HeadlessStats {
    /// Daily counts of one guild.
    pub fn guild(&self, guild: Guild) -> Vec<f64> {
        self.guild_history
            .iter()
            .map(|g| g[guild.index()] as f64)
            .collect()
    }

    /// Daily counts of everything a predator might eat.
    pub fn prey(&self) -> Vec<f64> {
        self.guild_history
            .iter()
            .map(|g| (g[0] + g[1] + g[2]) as f64)
            .collect()
    }
}

/// Predator and prey dynamics of one run, measured on daily counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oscillation {
    /// Coefficient of variation of the prey count.
    pub prey_cv: f64,
    /// Coefficient of variation of the predator count.
    pub predator_cv: f64,
    /// Days by which predators trail prey at the strongest positive
    /// cross-correlation, searched over 0 to `max_lag`.
    pub lag: usize,
    /// The cross-correlation at that lag.
    pub correlation: f64,
}

/// Cross-correlate predators with earlier prey.
pub fn oscillation(prey: &[f64], predators: &[f64], max_lag: usize) -> Oscillation {
    let n = prey.len().min(predators.len());
    let mut best = (0, f64::MIN);
    for lag in 0..=max_lag.min(n.saturating_sub(3)) {
        let r = pearson(&prey[..n - lag], &predators[lag..n]);
        if r > best.1 {
            best = (lag, r);
        }
    }
    Oscillation {
        prey_cv: variation(prey),
        predator_cv: variation(predators),
        lag: best.0,
        correlation: best.1.max(-1.0),
    }
}

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len().max(1) as f64
}

fn variation(v: &[f64]) -> f64 {
    let m = mean(v);
    if m == 0.0 {
        return 0.0;
    }
    (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt() / m
}

fn pearson(a: &[f64], b: &[f64]) -> f64 {
    let (ma, mb) = (mean(a), mean(b));
    let (mut sab, mut saa, mut sbb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        sab += (x - ma) * (y - mb);
        saa += (x - ma).powi(2);
        sbb += (y - mb).powi(2);
    }
    if saa == 0.0 || sbb == 0.0 {
        0.0
    } else {
        sab / (saa * sbb).sqrt()
    }
}

impl World {
    /// Run for a number of days, recording one sample per day.
    pub fn run_headless(&mut self, days: u64) -> HeadlessStats {
        let mut population_history = Vec::with_capacity(days as usize);
        let mut species_history = Vec::with_capacity(days as usize);
        let mut guild_history = Vec::with_capacity(days as usize);
        for _ in 0..days {
            for _ in 0..self.config.day_length.max(1) {
                self.tick();
            }
            population_history.push(self.alive_count());
            species_history.push(self.phylogeny.alive_species_count());
            guild_history.push(self.guild_counts());
        }
        let alive = self.alive_count();
        let sum: usize = population_history.iter().sum();
        let alive_species = self.phylogeny.alive_species_count();
        HeadlessStats {
            seed: self.seed,
            days,
            final_tick: self.tick,
            final_population: alive,
            peak_population: population_history.iter().copied().max().unwrap_or(alive),
            min_population: population_history.iter().copied().min().unwrap_or(alive),
            mean_population: if days == 0 {
                alive as f64
            } else {
                sum as f64 / days as f64
            },
            alive_species,
            total_species: self.phylogeny.species_count(),
            extinctions: self.phylogeny.species_count() - alive_species,
            births: self.births,
            deaths: self.deaths,
            kills: self.kills,
            migrants: self.migrants,
            matter_error: self.relative_matter_error(),
            energy_error: self.relative_energy_error(),
            population_history,
            species_history,
            guild_history,
        }
    }

    /// Stable digest of all simulation state, used by tests.
    pub fn state_digest(&self) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        hash_u64(&mut h, self.seed);
        hash_u64(&mut h, self.tick);
        hash_u64(&mut h, self.rng.state());
        hash_u64(&mut h, self.rng.increment());
        for v in [
            self.light,
            self.water_level,
            self.water_line,
            self.season,
            self.solar_in,
            self.heat_out,
            self.injected_matter,
            self.injected_energy,
            self.initial_matter,
            self.initial_energy,
        ] {
            hash_u64(&mut h, v.to_bits());
        }
        hash_u64(&mut h, self.next_creature_id);
        hash_u64(&mut h, self.births);
        hash_u64(&mut h, self.deaths);
        hash_u64(&mut h, self.kills);
        hash_u64(&mut h, self.migrants);
        for day in &self.guild_history {
            for &v in day {
                hash_u64(&mut h, u64::from(v));
            }
        }
        for &v in &self.plankton {
            hash_u64(&mut h, v.to_bits());
        }
        for &v in &self.detritus {
            hash_u64(&mut h, v.to_bits());
        }
        for &v in &self.nutrient {
            hash_u64(&mut h, v.to_bits());
        }
        hash_u64(&mut h, self.creatures.len() as u64);
        for c in &self.creatures {
            hash_u64(&mut h, c.id);
            hash_u64(&mut h, c.species_id as u64);
            for v in [c.x, c.y, c.heading, c.energy] {
                hash_u64(&mut h, v.to_bits());
            }
            hash_u64(&mut h, c.age);
            hash_u64(&mut h, u64::from(c.digesting));
            hash_genome(&mut h, &c.genome);
            for &v in c.brain.hidden() {
                hash_u64(&mut h, v.to_bits());
            }
            for &v in c.brain.outputs() {
                hash_u64(&mut h, v.to_bits());
            }
        }
        hash_u64(&mut h, self.phylogeny.speciation_threshold.to_bits());
        hash_u64(&mut h, self.phylogeny.species_count() as u64);
        for s in self.phylogeny.species_list() {
            hash_u64(&mut h, s.id as u64);
            hash_str(&mut h, &s.name);
            hash_u64(&mut h, s.parent.map_or(u64::MAX, |p| p as u64));
            hash_u64(&mut h, s.birth_tick);
            for v in s.colour {
                hash_u64(&mut h, v.to_bits());
            }
            hash_genome(&mut h, &s.exemplar);
            hash_u64(&mut h, s.death_tick.unwrap_or(u64::MAX));
            hash_u64(&mut h, s.population as u64);
            hash_u64(&mut h, s.peak_population as u64);
            for &v in &s.population_history {
                hash_u64(&mut h, u64::from(v));
            }
        }
        hash_u64(&mut h, self.events.len() as u64);
        for e in &self.events {
            hash_u64(&mut h, e.tick);
            hash_u64(&mut h, e.kind as u64);
            hash_str(&mut h, &e.message);
        }
        h
    }
}

fn hash_u64(h: &mut u64, value: u64) {
    *h ^= value;
    *h = h.wrapping_mul(0x0000_0100_0000_01b3);
}

fn hash_str(h: &mut u64, value: &str) {
    for byte in value.as_bytes() {
        hash_u64(h, u64::from(*byte));
    }
    hash_u64(h, 0xff);
}

fn hash_genome(h: &mut u64, g: &Genome) {
    for v in [
        g.body_size,
        g.colour[0],
        g.colour[1],
        g.colour[2],
        g.speed,
        g.vision_range,
        g.vision_angle,
        g.diet,
        g.benthic,
        g.mutation_rate,
    ] {
        hash_u64(h, v.to_bits());
    }
    for &w in &g.brain_weights {
        hash_u64(h, w.to_bits());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lag_of_a_shifted_sine_is_recovered() {
        let period = 40.0;
        let wave = |t: f64| 10.0 + 5.0 * (std::f64::consts::TAU * t / period).sin();
        let prey: Vec<f64> = (0..400).map(|t| wave(f64::from(t))).collect();
        let predators: Vec<f64> = (0..400).map(|t| wave(f64::from(t) - 7.0)).collect();
        let o = oscillation(&prey, &predators, 19);
        assert_eq!(o.lag, 7);
        assert!(o.correlation > 0.999);
        // sd of a sine is amplitude / sqrt 2.
        assert!((o.prey_cv - 0.5 / 2f64.sqrt()).abs() < 1e-3);
    }

    #[test]
    fn digest_sees_every_store() {
        let config = crate::Config::default();
        let digest = |change: fn(&mut World)| {
            let mut w = World::new(config.clone(), 5);
            change(&mut w);
            w.state_digest()
        };
        let base = digest(|_| {});
        assert_eq!(base, digest(|_| {}));
        assert_ne!(base, digest(|w| w.detritus[7] += 1e-9));
        assert_ne!(base, digest(|w| w.creatures[0].genome.benthic += 1e-9));
        assert_ne!(base, digest(|w| w.migrants += 1));
    }
}
