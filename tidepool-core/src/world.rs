//! The world: state, the tick and the matter and energy ledgers.
//!
//! One unit of matter is one unit of organic carbon.  Plankton, detritus,
//! dissolved nutrient and an animal's body plus stored energy all share that
//! unit, so matter can be audited exactly.  Sunlight is the only energy source:
//! photosynthesis moves carbon from nutrient to plankton and records the
//! captured energy in `solar_in`.  Respiration and mineralisation turn organic
//! carbon back into nutrient and record the same amount in `heat_out`.
//!
//! ```text
//! plankton + detritus + nutrient + animals = initial_matter + injected_matter
//! plankton + detritus + animals + heat_out = initial_energy + solar_in + injected_energy
//! ```

use crate::creature::Creature;
use crate::genome::{Genome, Guild};
use crate::grid::SpatialHash;
use crate::rng::Rng;
use crate::species::{find_split, Phylogeny, Species};
use crate::terrain::Terrain;

pub use crate::config::Config;

/// Days between examinations of each species for speciation.
const SPECIATION_INTERVAL_DAYS: u64 = 2;
/// Days of guild counts kept for the population chart.
const MAX_GUILD_HISTORY: usize = 1_500;
const MAX_EVENTS: usize = 240;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    Speciation,
    Extinction,
    Arrival,
    Action,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub tick: u64,
    pub kind: EventKind,
    pub message: String,
}

#[derive(Debug)]
pub struct World {
    pub config: Config,
    pub seed: u64,
    pub rng: Rng,
    pub tick: u64,

    /// Row-major fields, `rows * cols` unit cells.
    pub plankton: Vec<f64>,
    pub detritus: Vec<f64>,
    pub nutrient: Vec<f64>,
    pub cols: usize,
    pub rows: usize,
    pub terrain: Terrain,

    pub light: f64,
    pub water_level: f64,
    /// World-space y of the waterline; water lies below it.
    pub water_line: f64,
    /// Warmth of the season in `[0, 1]`.
    pub season: f64,

    pub creatures: Vec<Creature>,
    pub spatial: SpatialHash,
    pub phylogeny: Phylogeny,
    pub events: Vec<Event>,
    pub next_creature_id: u64,
    /// Animals per guild (in [`Guild`] order), once per day.
    pub guild_history: Vec<[u32; 4]>,

    pub solar_in: f64,
    pub heat_out: f64,
    pub injected_matter: f64,
    pub injected_energy: f64,
    pub initial_matter: f64,
    pub initial_energy: f64,

    pub births: u64,
    /// Deaths from starvation and age; kills are counted separately.
    pub deaths: u64,
    pub kills: u64,
    /// Animals that arrived from the open sea, excluding manual drops.
    pub migrants: u64,

    pub(crate) scratch: Vec<f64>,
}

impl World {
    pub fn new(config: Config, seed: u64) -> Self {
        let cols = config.world_width.round().max(1.0) as usize;
        let rows = config.world_height.round().max(1.0) as usize;
        let terrain = Terrain::generate(config.world_width, config.world_height, cols, rows, seed);

        let mut plankton = vec![0.0; cols * rows];
        let mut detritus = vec![0.0; cols * rows];
        let mut nutrient = vec![0.0; cols * rows];
        for y in 0..rows {
            for x in 0..cols {
                let i = y * cols + x;
                let fx = x as f64 / cols as f64;
                let fy = y as f64 / rows as f64;
                let patch = 0.75
                    + 0.18 * (fx * 19.0).sin() * (fy * 11.0).cos()
                    + 0.07 * (fx * 47.0 + fy * 29.0).sin();
                plankton[i] = (config.initial_plankton * patch).max(0.0);
                nutrient[i] = (config.initial_nutrient * (1.35 - patch)).max(0.0);
                if (y as f64) > terrain.floor_y(x as f64 + 0.5) - 3.0 {
                    detritus[i] = config.initial_plankton * 0.6;
                }
            }
        }

        let mut world = Self {
            spatial: SpatialHash::new(config.world_width, config.world_height, config.spatial_cell),
            phylogeny: Phylogeny::new(config.speciation_threshold),
            config,
            seed,
            rng: Rng::new(seed),
            tick: 0,
            plankton,
            detritus,
            nutrient,
            cols,
            rows,
            terrain,
            light: 0.0,
            water_level: 0.5,
            water_line: 0.0,
            season: 0.0,
            creatures: Vec::new(),
            events: Vec::new(),
            next_creature_id: 0,
            guild_history: Vec::new(),
            solar_in: 0.0,
            heat_out: 0.0,
            injected_matter: 0.0,
            injected_energy: 0.0,
            initial_matter: 0.0,
            initial_energy: 0.0,
            births: 0,
            deaths: 0,
            kills: 0,
            migrants: 0,
            scratch: Vec::new(),
        };

        world.update_environment();
        world.spawn_founders();
        world.rebuild_spatial_hash();
        world.initial_matter = world.matter();
        world.initial_energy = world.stored_energy();
        world.sync_phylogeny();
        world.record_day();
        world
    }

    pub fn tick(&mut self) {
        self.tick += 1;
        self.update_environment();
        self.update_fields();
        self.rebuild_spatial_hash();

        let mut fate = vec![None; self.creatures.len()];
        for i in 0..self.creatures.len() {
            if fate[i].is_none() {
                self.act(i, &mut fate);
            }
        }
        let births = self.reproduce(&fate);
        self.bury(&fate, births);
        self.immigrate();

        let day = self.config.day_length.max(1);
        if self.tick.is_multiple_of(day * SPECIATION_INTERVAL_DAYS) {
            self.speciate();
        }
        self.sync_phylogeny();
        if self.tick.is_multiple_of(day) {
            self.record_day();
        }
        // Leave the index matching the survivors for anyone who looks between
        // ticks, such as the inspector.
        self.rebuild_spatial_hash();
    }

    fn record_day(&mut self) {
        self.phylogeny.record_history();
        let counts = self.guild_counts();
        self.guild_history.push(counts.map(|c| c as u32));
        if self.guild_history.len() > MAX_GUILD_HISTORY {
            self.guild_history.remove(0);
        }
    }

    /// Look for species that have come apart and name the new lineages.
    fn speciate(&mut self) {
        let living: Vec<usize> = self.phylogeny.alive_species().map(|s| s.id).collect();
        for id in living {
            let members: Vec<usize> = (0..self.creatures.len())
                .filter(|&i| self.creatures[i].species_id == id)
                .collect();
            let points: Vec<_> = members
                .iter()
                .map(|&i| self.creatures[i].genome.traits())
                .collect();
            let Some(split) = find_split(&points, self.config.speciation_threshold) else {
                continue;
            };
            let exemplar = self.creatures[members[split.exemplar]].genome.clone();
            let daughter = self
                .phylogeny
                .found(&exemplar, self.tick, Some(id), &mut self.rng);
            for &m in &split.members {
                self.creatures[members[m]].species_id = daughter;
            }
            let name = self.species_name(daughter);
            let parent = self.species_name(id);
            self.push_event(
                EventKind::Speciation,
                format!("{name} branched from {parent}"),
            );
        }
    }

    pub(crate) fn sync_phylogeny(&mut self) {
        let mut counts = std::collections::BTreeMap::new();
        for c in &self.creatures {
            *counts.entry(c.species_id).or_insert(0usize) += 1;
        }
        let extinct = self
            .phylogeny
            .update_populations(|id| counts.get(&id).copied().unwrap_or(0), self.tick);
        let day = self.config.day_length.max(1);
        for (name, birth_tick) in extinct {
            let days = (self.tick - birth_tick.min(self.tick)) / day;
            self.push_event(
                EventKind::Extinction,
                format!("{name} went extinct after {days} days"),
            );
        }
    }

    pub(crate) fn push_event(&mut self, kind: EventKind, message: String) {
        self.events.push(Event {
            tick: self.tick,
            kind,
            message,
        });
        if self.events.len() > MAX_EVENTS {
            self.events.remove(0);
        }
    }

    pub fn species_name(&self, id: usize) -> String {
        self.phylogeny
            .get(id)
            .map_or_else(|| "an unknown lineage".to_string(), |s| s.name.clone())
    }

    pub fn rebuild_spatial_hash(&mut self) {
        self.spatial.clear();
        for (i, c) in self.creatures.iter().enumerate() {
            self.spatial.insert(c.x, c.y, i);
        }
    }

    pub(crate) fn cell(&self, x: f64, y: f64) -> usize {
        let cx = (x.max(0.0) as usize).min(self.cols - 1);
        let cy = (y.max(0.0) as usize).min(self.rows - 1);
        cy * self.cols + cx
    }

    pub fn plankton_at(&self, x: f64, y: f64) -> f64 {
        self.plankton[self.cell(x, y)]
    }

    pub fn detritus_at(&self, x: f64, y: f64) -> f64 {
        self.detritus[self.cell(x, y)]
    }

    pub fn alive_count(&self) -> usize {
        self.creatures.len()
    }

    pub fn guild_counts(&self) -> [usize; 4] {
        let mut counts = [0; 4];
        for c in &self.creatures {
            counts[c.genome.guild().index()] += 1;
        }
        counts
    }

    pub fn guild_count(&self, guild: Guild) -> usize {
        self.guild_counts()[guild.index()]
    }

    pub fn species_for(&self, id: usize) -> Option<&Species> {
        self.phylogeny.get(id)
    }

    pub fn day(&self) -> u64 {
        self.tick / self.config.day_length.max(1)
    }

    fn animal_matter(&self) -> f64 {
        self.creatures.iter().map(Creature::matter).sum()
    }

    pub fn total_plankton(&self) -> f64 {
        self.plankton.iter().sum()
    }

    pub fn total_detritus(&self) -> f64 {
        self.detritus.iter().sum()
    }

    pub fn total_nutrient(&self) -> f64 {
        self.nutrient.iter().sum()
    }

    /// All carbon in the world.
    pub fn matter(&self) -> f64 {
        self.stored_energy() + self.total_nutrient()
    }

    /// Chemical energy held in organic matter; dissolved nutrient holds none.
    pub fn stored_energy(&self) -> f64 {
        self.total_plankton() + self.total_detritus() + self.animal_matter()
    }

    pub fn relative_matter_error(&self) -> f64 {
        let expected = self.initial_matter + self.injected_matter;
        (self.matter() - expected).abs() / expected.max(1.0)
    }

    pub fn relative_energy_error(&self) -> f64 {
        let expected = self.initial_energy + self.solar_in + self.injected_energy;
        (self.stored_energy() + self.heat_out - expected).abs() / expected.max(1.0)
    }

    /// Scatter dissolved nutrient in three patches.
    pub fn sprinkle_nutrients(&mut self, amount: f64) {
        if amount <= 0.0 {
            return;
        }
        const PATCHES: usize = 3;
        const RADIUS: f64 = 3.5;
        for _ in 0..PATCHES {
            let cx = self.rng.range(2.0, self.config.world_width - 2.0);
            let cy = self
                .rng
                .range(self.water_line + 1.0, self.config.world_height - 5.0);
            let cells: Vec<usize> = (0..self.cols * self.rows)
                .filter(|i| {
                    let dx = (i % self.cols) as f64 + 0.5 - cx;
                    let dy = (i / self.cols) as f64 + 0.5 - cy;
                    dx * dx + dy * dy <= RADIUS * RADIUS
                })
                .collect();
            let cells = if cells.is_empty() {
                vec![self.cell(cx, cy)]
            } else {
                cells
            };
            let each = amount / (PATCHES * cells.len()) as f64;
            for cell in cells {
                self.nutrient[cell] += each;
            }
        }
        self.injected_matter += amount;
        self.push_event(
            EventKind::Action,
            format!("{amount:.0} units of nutrient were sprinkled in"),
        );
    }

    /// Add an animal from outside, recording its matter as external input.
    pub(crate) fn inject(
        &mut self,
        genome: Genome,
        species_id: usize,
        x: f64,
        y: f64,
        energy: f64,
    ) {
        let heading = self.rng.range(-std::f64::consts::PI, std::f64::consts::PI);
        let creature = Creature::new(
            self.next_creature_id,
            species_id,
            x,
            y,
            heading,
            genome,
            energy,
        );
        self.next_creature_id += 1;
        self.injected_matter += creature.matter();
        self.injected_energy += creature.matter();
        self.creatures.push(creature);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ledgers_start_exactly_closed() {
        let world = World::new(Config::default(), 9);
        assert_eq!(world.matter(), world.initial_matter);
        assert_eq!(world.stored_energy(), world.initial_energy);
        assert!(world.phylogeny.alive_species().all(|s| s.population > 0));
    }

    #[test]
    fn sprinkling_adds_matter_but_no_energy() {
        let mut world = World::new(Config::default(), 9);
        let (matter, energy) = (world.matter(), world.stored_energy());
        world.sprinkle_nutrients(5.0);
        assert!((world.matter() - matter - 5.0).abs() < 1e-9);
        assert_eq!(world.stored_energy(), energy);
        assert!(world.relative_matter_error() < 1e-12);
    }

    #[test]
    fn dropped_predators_are_accounted_as_input() {
        let mut world = World::new(Config::default(), 9);
        let before = world.guild_count(Guild::Predator);
        world.drop_predator();
        assert_eq!(world.guild_count(Guild::Predator), before + 1);
        assert!(world.relative_matter_error() < 1e-12);
        assert!(world.relative_energy_error() < 1e-12);
    }

    #[test]
    fn animals_stay_in_the_water() {
        let mut world = World::new(Config::default(), 3);
        for _ in 0..600 {
            world.tick();
            for c in &world.creatures {
                assert!(c.x > 0.0 && c.x < world.config.world_width);
                assert!(c.y > world.water_line, "stranded at {}", c.y);
                assert!(c.y < world.terrain.floor_y(c.x), "buried at {}", c.y);
            }
        }
    }

    #[test]
    fn sensors_can_be_read_between_ticks() {
        let mut world = World::new(Config::default(), 2);
        for _ in 0..500 {
            world.tick();
            assert_eq!(world.spatial.len(), world.creatures.len());
        }
        for i in 0..world.creatures.len() {
            assert!(world.sensors(i).iter().all(|v| v.abs() <= 1.0 + 1e-9));
        }
    }

    #[test]
    fn different_seeds_diverge() {
        let mut a = World::new(Config::default(), 1);
        let mut b = World::new(Config::default(), 2);
        for _ in 0..100 {
            a.tick();
            b.tick();
        }
        assert_ne!(a.state_digest(), b.state_digest());
    }
}
