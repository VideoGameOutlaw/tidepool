//! Founding lineages and arrivals from the open sea.

use crate::brain;
use crate::creature::Creature;
use crate::genome::{Genome, Guild};
use crate::rng::Rng;
use crate::world::{EventKind, World};

/// Days between checks for a guild that has vanished.
const ARRIVAL_INTERVAL_DAYS: u64 = 10;
/// Larvae per arrival.
const ARRIVAL_SIZE: usize = 5;

struct Founder {
    diet: f64,
    benthic: f64,
    body: f64,
    speed: f64,
    vision: f64,
    colour: [f64; 3],
    share: f64,
}

#[rustfmt::skip]
const FOUNDERS: [Founder; 7] = [
    Founder { diet: 0.95, benthic: 0.05, body: 0.55, speed: 0.70, vision: 8.0, colour: [0.85, 0.72, 0.35], share: 0.30 },
    Founder { diet: 0.90, benthic: 0.12, body: 1.15, speed: 0.80, vision: 10.0, colour: [0.45, 0.70, 0.80], share: 0.18 },
    Founder { diet: 0.95, benthic: 0.92, body: 0.75, speed: 0.50, vision: 7.0, colour: [0.80, 0.55, 0.42], share: 0.18 },
    Founder { diet: 0.85, benthic: 0.85, body: 1.45, speed: 0.45, vision: 8.0, colour: [0.62, 0.50, 0.74], share: 0.12 },
    Founder { diet: 0.45, benthic: 0.45, body: 0.95, speed: 0.75, vision: 9.0, colour: [0.60, 0.76, 0.45], share: 0.08 },
    Founder { diet: -0.80, benthic: 0.30, body: 1.60, speed: 1.00, vision: 13.0, colour: [0.90, 0.40, 0.30], share: 0.08 },
    Founder { diet: -0.95, benthic: 0.50, body: 2.40, speed: 0.95, vision: 15.0, colour: [0.86, 0.36, 0.55], share: 0.05 },
];

impl Founder {
    fn genome(&self, rng: &mut Rng) -> Genome {
        let mut g = Genome::random(rng);
        g.diet = self.diet;
        g.benthic = self.benthic;
        g.body_size = self.body;
        g.speed = self.speed;
        g.vision_range = self.vision;
        g.vision_angle = 2.6;
        g.colour = self.colour;
        g.mutation_rate = 0.05;
        brain::add_reflexes(&mut g.brain_weights, self.diet < 0.0);
        g
    }
}

impl World {
    pub(crate) fn spawn_founders(&mut self) {
        let mut rng = self.rng.clone();
        for founder in &FOUNDERS {
            let count = (founder.share * self.config.initial_creatures as f64).round() as usize;
            if count == 0 {
                continue;
            }
            let base = founder.genome(&mut rng);
            let species = self.phylogeny.found(&base, 0, None, &mut rng);
            for n in 0..count {
                let genome = if n == 0 {
                    base.clone()
                } else {
                    base.mutate(&mut rng)
                };
                let (x, y) = self.random_position(founder.benthic, &mut rng);
                let heading = rng.range(-std::f64::consts::PI, std::f64::consts::PI);
                let energy = 2.4 * genome.body_size;
                let mut creature = Creature::new(
                    self.next_creature_id,
                    species,
                    x,
                    y,
                    heading,
                    genome,
                    energy,
                );
                // Mixed ages keep the founders from dying of old age together.
                creature.age = rng.range_usize(0, creature.max_age() as usize * 2 / 3) as u64;
                self.next_creature_id += 1;
                self.creatures.push(creature);
            }
        }
        self.rng = rng;
    }

    fn random_position(&self, benthic: f64, rng: &mut Rng) -> (f64, f64) {
        let (left, right) = self.water_span();
        let x = rng.range(left, right);
        let top = self.water_line + 1.5;
        let floor = self.terrain.floor_y(x) - 0.5;
        let top = if benthic > 0.5 { floor - 6.0 } else { top };
        (x, rng.range(top.min(floor - 0.1), floor))
    }

    /// The pool is open at the rim.  If plankton feeders, bottom feeders or
    /// hunters have died out, larvae of the most recent such species drift back
    /// in; their matter is booked as external input.
    pub(crate) fn immigrate(&mut self) {
        let interval = ARRIVAL_INTERVAL_DAYS * self.config.day_length.max(1);
        if !self.tick.is_multiple_of(interval) || self.config.initial_creatures == 0 {
            return;
        }
        let counts = self.guild_counts();
        for guild in [Guild::Grazer, Guild::Scavenger, Guild::Predator] {
            if counts[guild.index()] > 0 {
                continue;
            }
            let Some(species) = self
                .phylogeny
                .species_list()
                .iter()
                .filter(|s| s.exemplar.guild() == guild && !s.is_alive())
                .max_by_key(|s| (s.death_tick, s.id))
            else {
                continue;
            };
            let (id, base) = (species.id, species.exemplar.clone());
            for _ in 0..ARRIVAL_SIZE {
                let mut rng = self.rng.clone();
                let genome = base.mutate(&mut rng);
                let (x, y) = self.random_position(genome.benthic, &mut rng);
                self.rng = rng;
                let energy = 2.0 * genome.body_size;
                self.inject(genome, id, x, y, energy);
                self.migrants += 1;
            }
            let name = self.species_name(id);
            self.push_event(
                EventKind::Arrival,
                format!("{name} returned from the open sea"),
            );
        }
    }

    /// Release one adult hunter in open water: a relative of the commonest
    /// living hunters, or a fresh lineage if there are none.
    pub fn drop_predator(&mut self) {
        let native = self
            .phylogeny
            .alive_species()
            .filter(|s| s.exemplar.guild() == Guild::Predator)
            .max_by_key(|s| (s.population, s.id))
            .map(|s| (s.id, s.exemplar.clone()));
        let mut rng = self.rng.clone();
        let (id, genome) = match native {
            Some((id, base)) => (id, base.mutate(&mut rng)),
            None => {
                let genome = FOUNDERS[6].genome(&mut rng);
                let id = self.phylogeny.found(&genome, self.tick, None, &mut rng);
                (id, genome)
            }
        };
        let x = rng.range(0.3, 0.7) * self.config.world_width;
        self.rng = rng;
        let y = (self.water_line + self.terrain.floor_y(x)) * 0.5;
        let energy = 3.0 * genome.body_size;
        self.inject(genome, id, x, y, energy);
        self.sync_phylogeny();
        self.rebuild_spatial_hash();
        let name = self.species_name(id);
        self.push_event(
            EventKind::Action,
            format!("a hunting {name} was dropped in"),
        );
    }
}
