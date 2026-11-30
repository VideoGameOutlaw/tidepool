//! What animals do: sense, swim, eat, hunt, breed and die.

use std::f64::consts::{PI, TAU};

use crate::brain::INPUTS;
use crate::creature::{Creature, MAX_TURN, MOVE_COST};
use crate::genome::Genome;
use crate::world::World;

/// Maximum intake per tick and unit `mass^0.75`.
const MAX_GRAZE: f64 = 0.088;
const FILTER_HALF_SATURATION: f64 = 0.22;
const PICK_HALF_SATURATION: f64 = 0.30;
/// Share of grazed food that is assimilated; the rest is shed as detritus.
const GRAZE_ASSIMILATION: f64 = 0.70;
/// Plankton and detritus in crevices, out of reach of any mouth.
const REFUGE: f64 = 0.11;
const HUNT_ASSIMILATION: f64 = 0.75;
/// Prey must be lighter than this share of the hunter's mass.
const PREY_MASS_RATIO: f64 = 0.80;
/// Success of one strike by a pure hunter on prey in open water.
const STRIKE_SUCCESS: f64 = 0.11;
/// Prey-to-hunter mass ratio that is easiest to catch, and the width (in
/// natural-log units) of the window around it.
const BEST_PREY_RATIO: f64 = 0.36;
const PREY_RATIO_WIDTH: f64 = 0.55;
/// Hunters get in each other's way within this distance.
const RIVAL_RANGE: f64 = 9.0;
const INTERFERENCE: f64 = 0.6;
/// Ticks needed to digest prey as heavy as the hunter.
const HANDLING_TICKS: f64 = 220.0;
/// Hunters above this share of their energy capacity do not strike.
const SATIATION: f64 = 0.82;
/// Units per tick that a fully bottom-living animal sinks.
const SINK_RATE: f64 = 0.18;
const MATURITY: u64 = 110;
const MATE_RANGE: f64 = 7.0;
/// Trait-space distance beyond which animals of one species will not mate.
const MATE_TOLERANCE: f64 = 0.20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    Eaten,
    Starved,
    Aged,
}

impl World {
    /// The twelve inputs of an animal's brain, in [`crate::brain::INPUT_LABELS`] order.
    pub fn sensors(&self, i: usize) -> [f64; INPUTS] {
        let me = &self.creatures[i];
        let (hy, hx) = me.heading.sin_cos();
        let vision = me.genome.vision_range;
        let cos_half_angle = (me.genome.vision_angle * 0.5).cos();
        let ahead = |dx: f64, dy: f64| dx * hx + dy * hy;
        let aside = |dx: f64, dy: f64| dy * hx - dx * hy;
        let mut inputs = [0.0; INPUTS];

        // Food is sampled on a ring of eight points around the animal.
        let ring = (vision * 0.5).clamp(1.5, 7.0);
        let filter = me.genome.filter_skill();
        let pick = me.genome.pick_skill();
        let mut best = 0.0;
        for k in 0..8 {
            let (s, c) = (me.heading + TAU * f64::from(k) / 8.0).sin_cos();
            let (x, y) = (me.x + c * ring, me.y + s * ring);
            if y < self.water_line || x < 0.0 || x > self.config.world_width {
                continue;
            }
            let cell = self.cell(x, y);
            let food = filter * self.plankton[cell] + pick * self.detritus[cell];
            if food > best {
                best = food;
                inputs[0] = ahead(c, s);
                inputs[1] = aside(c, s);
            }
        }
        inputs[2] = (best / self.config.plankton_capacity.max(0.01)).clamp(0.0, 1.0);

        // (squared distance, dx, dy) of the nearest animal of each kind.
        let my_mass = me.body_mass();
        let mut prey = (vision * vision, 0.0, 0.0);
        let mut threat = prey;
        self.spatial.query(me.x, me.y, vision, |j| {
            let other = &self.creatures[j];
            let (dx, dy) = (other.x - me.x, other.y - me.y);
            let d2 = dx * dx + dy * dy;
            if d2 >= prey.0.max(threat.0) || other.species_id == me.species_id || j == i {
                return;
            }
            let edible = other.body_mass() < my_mass * PREY_MASS_RATIO;
            let deadly =
                my_mass < other.body_mass() * PREY_MASS_RATIO && other.genome.carnivory() > 0.3;
            let nearest = match (edible, deadly) {
                (true, _) => &mut prey,
                (_, true) => &mut threat,
                _ => return,
            };
            // Vibration is felt all around at close range.
            let seen = d2 <= 4.0 || ahead(dx, dy) >= cos_half_angle * d2.sqrt();
            if seen && d2 < nearest.0 && d2 > 1e-9 {
                *nearest = (d2, dx, dy);
            }
        });
        for (seen, at) in [(prey, 3), (threat, 6)] {
            let (d2, dx, dy) = seen;
            if d2 < vision * vision {
                let distance = d2.sqrt();
                inputs[at] = ahead(dx, dy) / distance;
                inputs[at + 1] = aside(dx, dy) / distance;
                inputs[at + 2] = 1.0 - distance / vision;
            }
        }

        inputs[9] = me.energy_fraction();
        inputs[10] = self.light_at(me.y);
        inputs[11] = (me.y / self.config.world_height).clamp(0.0, 1.0);
        inputs
    }

    pub(crate) fn act(&mut self, i: usize, fate: &mut [Option<Fate>]) {
        let sensors = self.sensors(i);
        let me = &mut self.creatures[i];
        let outputs = me.brain.step(&sensors, &me.genome.brain_weights);
        self.swim(i, outputs[0], (outputs[1] + 1.0) * 0.5);
        self.graze(i);
        if outputs[2] > 0.3 {
            self.hunt(i, fate);
        }
        let me = &mut self.creatures[i];
        me.age += 1;
        me.digesting = me.digesting.saturating_sub(1);
        if me.energy <= 0.0 {
            fate[i] = Some(Fate::Starved);
        } else if me.age > me.max_age() {
            fate[i] = Some(Fate::Aged);
        }
    }

    fn swim(&mut self, i: usize, turn: f64, thrust: f64) {
        let (left, right) = self.water_span();
        let me = &mut self.creatures[i];
        let mut heading = me.heading + turn.clamp(-1.0, 1.0) * MAX_TURN;
        let speed = me.genome.speed * thrust.clamp(0.0, 1.0);
        let mut x = me.x + heading.cos() * speed;
        // Bottom feeders carry heavy shells: they climb poorly and sink.
        let weight = (2.0 * me.genome.benthic - 1.0).max(0.0);
        let mut y = me.y + heading.sin() * speed * (1.0 - 0.5 * weight) + SINK_RATE * weight;
        if x < left || x > right {
            x = x.clamp(left, right);
            heading = PI - heading;
        }
        let top = self.water_line + 0.7;
        let bottom = self.terrain.floor_y(x) - 0.35;
        if y < top || y > bottom {
            y = y.clamp(top, bottom);
            heading = -heading;
        }
        me.heading = Creature::wrap_heading(heading);
        me.x = x;
        me.y = y;

        let mass = me.body_mass();
        let cost = MOVE_COST * mass * speed * speed + me.basal_cost();
        let cost = cost.min(me.energy);
        me.energy -= cost;
        let cell = self.cell(x, y);
        self.nutrient[cell] += cost;
        self.heat_out += cost;
    }

    /// Horizontal extent of open water between the rocky rims.
    pub(crate) fn water_span(&self) -> (f64, f64) {
        let rim = self.terrain.rim();
        (rim, self.config.world_width - rim)
    }

    /// Filter plankton and pick detritus with a saturating response.
    fn graze(&mut self, i: usize) {
        let me = &self.creatures[i];
        let filter = me.genome.filter_skill();
        let pick = me.genome.pick_skill();
        if filter + pick <= 0.0 {
            return;
        }
        // Appetite fades as reserves fill.
        let appetite = (1.5 * (1.0 - me.energy_fraction())).min(1.0);
        let demand = MAX_GRAZE * me.body_mass().powf(0.75) * appetite;
        let cell = self.cell(me.x, me.y);
        let bite = |store: f64, skill: f64, half: f64| {
            let reachable = (store - REFUGE).max(0.0);
            (demand * skill * reachable / (reachable + half)).min(reachable * 0.5)
        };
        let plankton = bite(self.plankton[cell], filter, FILTER_HALF_SATURATION);
        let detritus = bite(self.detritus[cell], pick, PICK_HALF_SATURATION);
        self.plankton[cell] -= plankton;
        self.detritus[cell] -= detritus;
        let eaten = plankton + detritus;
        let gain = eaten * GRAZE_ASSIMILATION;
        self.detritus[cell] += eaten - gain;
        self.creatures[i].energy += gain;
    }

    fn hunt(&mut self, i: usize, fate: &mut [Option<Fate>]) {
        let me = &self.creatures[i];
        let carnivory = me.genome.carnivory();
        if carnivory <= 0.0 || me.digesting > 0 || me.energy_fraction() > SATIATION {
            return;
        }
        let Some(j) = self.nearest_prey(i, fate) else {
            return;
        };
        let prey = &self.creatures[j];
        let exposure = 1.0 - 0.9 * self.terrain.shelter_at(prey.x, prey.y);
        let pace = (me.genome.speed / prey.genome.speed.max(0.1)).clamp(0.5, 1.6);
        // Hunters catch best what is about a third of their own weight.
        let ratio = prey.body_mass() / me.body_mass();
        let fit = (-0.5 * ((ratio / BEST_PREY_RATIO).ln() / PREY_RATIO_WIDTH).powi(2)).exp();
        let rivals = self.rivals(i);
        let success = STRIKE_SUCCESS * carnivory * exposure * pace * fit / (1.0 + rivals);
        if !self.rng.chance(success.clamp(0.0, 0.6)) {
            return;
        }
        let matter = prey.matter();
        let handling = HANDLING_TICKS * (matter / (me.body_mass() * 3.0)).min(1.0);
        let gain = matter * HUNT_ASSIMILATION * (0.3 + 0.7 * carnivory);
        let cell = self.cell(prey.x, prey.y);
        // Scraps sink as detritus.
        self.detritus[cell] += matter - gain;
        self.creatures[i].energy += gain;
        self.creatures[i].digesting = 1 + handling as u16;
        self.creatures[j].energy = 0.0;
        fate[j] = Some(Fate::Eaten);
        self.kills += 1;
    }

    /// Other hunters close enough to spoil a strike.
    fn rivals(&self, i: usize) -> f64 {
        let me = &self.creatures[i];
        let mut rivals = 0.0;
        self.spatial.query(me.x, me.y, RIVAL_RANGE, |j| {
            let other = &self.creatures[j];
            if j != i
                && (other.x - me.x).hypot(other.y - me.y) < RIVAL_RANGE
                && other.genome.carnivory() > 0.3
            {
                rivals += INTERFERENCE;
            }
        });
        rivals
    }

    fn nearest_prey(&self, i: usize, fate: &[Option<Fate>]) -> Option<usize> {
        let me = &self.creatures[i];
        let reach = 1.0 + 0.5 * me.body_mass().sqrt();
        let mut best = None;
        let mut best_distance = reach * reach;
        self.spatial.query(me.x, me.y, reach, |j| {
            let prey = &self.creatures[j];
            if j == i
                || fate[j].is_some()
                || prey.species_id == me.species_id
                || prey.body_mass() >= me.body_mass() * PREY_MASS_RATIO
            {
                return;
            }
            let distance = (prey.x - me.x).powi(2) + (prey.y - me.y).powi(2);
            if distance < best_distance {
                best_distance = distance;
                best = Some(j);
            }
        });
        best
    }

    pub(crate) fn reproduce(&mut self, fate: &[Option<Fate>]) -> Vec<Creature> {
        let (left, right) = self.water_span();
        let mut births = Vec::new();
        for i in 0..self.creatures.len() {
            if fate[i].is_some() {
                continue;
            }
            if self.creatures.len() + births.len() >= self.config.max_population {
                break;
            }
            let parent = &self.creatures[i];
            if parent.age < MATURITY
                || parent.energy < parent.breeding_energy()
                || !self.rng.chance(self.config.reproduction_chance)
            {
                continue;
            }
            let genome = match self.find_mate(i, fate) {
                Some(j) => Genome::crossover(
                    &self.creatures[i].genome,
                    &self.creatures[j].genome,
                    &mut self.rng,
                )
                .mutate(&mut self.rng),
                None => self.creatures[i].genome.mutate(&mut self.rng),
            };
            // The child's whole body and its yolk come out of the mother.
            let yolk = 1.1 * genome.body_size;
            let cost = genome.body_size + yolk;
            let mother = &self.creatures[i];
            if mother.energy < cost + 0.5 * mother.body_mass() {
                continue;
            }
            let x = (mother.x + self.rng.range(-1.2, 1.2)).clamp(left, right);
            let y = (self.creatures[i].y + self.rng.range(-1.2, 1.2))
                .clamp(self.water_line + 0.7, self.terrain.floor_y(x) - 0.35);
            let heading = self.rng.range(-PI, PI);
            let species = self.creatures[i].species_id;
            births.push(Creature::new(
                self.next_creature_id,
                species,
                x,
                y,
                heading,
                genome,
                yolk,
            ));
            self.next_creature_id += 1;
            self.creatures[i].energy -= cost;
            self.births += 1;
        }
        births
    }

    /// The nearest adult of the same species that is similar enough.  Choosy
    /// mating is what lets two forms of one species drift apart.
    fn find_mate(&self, i: usize, fate: &[Option<Fate>]) -> Option<usize> {
        let me = &self.creatures[i];
        let mut best = None;
        let mut best_distance = MATE_RANGE * MATE_RANGE;
        self.spatial.query(me.x, me.y, MATE_RANGE, |j| {
            let other = &self.creatures[j];
            if j == i
                || fate[j].is_some()
                || other.species_id != me.species_id
                || other.age < MATURITY
            {
                return;
            }
            let distance = (other.x - me.x).powi(2) + (other.y - me.y).powi(2);
            if distance < best_distance && me.genome.distance(&other.genome) < MATE_TOLERANCE {
                best_distance = distance;
                best = Some(j);
            }
        });
        best
    }

    /// Remove the dead.  A carcass becomes detritus where it lies.
    pub(crate) fn bury(&mut self, fate: &[Option<Fate>], mut births: Vec<Creature>) {
        let everyone = std::mem::take(&mut self.creatures);
        let mut survivors = Vec::with_capacity(everyone.len() + births.len());
        for (creature, fate) in everyone.into_iter().zip(fate) {
            match fate {
                None => survivors.push(creature),
                Some(Fate::Eaten) => {}
                Some(Fate::Starved | Fate::Aged) => {
                    let cell = self.cell(creature.x, creature.y);
                    self.detritus[cell] += creature.matter();
                    self.deaths += 1;
                }
            }
        }
        survivors.append(&mut births);
        self.creatures = survivors;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::genome::Guild;
    use crate::rng::Rng;
    use crate::world::Config;

    /// An empty pool with two animals face to face in open water.
    fn duel(hunter_mass: f64, prey_mass: f64) -> World {
        let config = Config {
            initial_creatures: 0,
            ..Config::default()
        };
        let mut world = World::new(config, 4);
        let mut rng = Rng::new(1);
        for (id, mass, diet) in [(0, hunter_mass, -1.0), (1, prey_mass, 1.0)] {
            let mut genome = Genome::random(&mut rng);
            genome.body_size = mass;
            genome.diet = diet;
            genome.benthic = 0.0;
            world.inject(genome, id, 48.0, 8.0, 1.0);
        }
        world.rebuild_spatial_hash();
        world
    }

    fn strikes(world: &mut World) -> Option<Fate> {
        let mut fate = vec![None; 2];
        for _ in 0..2_000 {
            world.hunt(0, &mut fate);
            if fate[1].is_some() {
                break;
            }
        }
        fate[1]
    }

    #[test]
    fn hunters_kill_smaller_prey_and_book_every_unit() {
        let mut world = duel(2.0, 0.7);
        let (matter, energy) = (world.matter(), world.creatures[0].energy);
        assert_eq!(strikes(&mut world), Some(Fate::Eaten));
        assert!(world.creatures[0].energy > energy);
        assert!(world.creatures[0].digesting > 0);
        world.bury(&[None, Some(Fate::Eaten)], Vec::new());
        assert!((world.matter() - matter).abs() < 1e-9);
    }

    #[test]
    fn hunters_spare_equals_and_their_own_species() {
        assert_eq!(strikes(&mut duel(1.0, 0.9)), None);
        let mut kin = duel(2.0, 0.7);
        kin.creatures[1].species_id = 0;
        assert_eq!(strikes(&mut kin), None);
    }

    #[test]
    fn a_sated_or_digesting_hunter_does_not_strike() {
        let mut world = duel(2.0, 0.7);
        world.creatures[0].energy = world.creatures[0].max_energy();
        assert_eq!(strikes(&mut world), None);
        let mut world = duel(2.0, 0.7);
        world.creatures[0].digesting = 5;
        let mut fate = vec![None; 2];
        for _ in 0..2_000 {
            world.hunt(0, &mut fate);
        }
        assert_eq!(fate[1], None);
    }

    #[test]
    fn grazing_moves_matter_without_losing_any() {
        let mut world = duel(2.0, 0.7);
        let before = world.matter();
        let energy = world.creatures[1].energy;
        for _ in 0..30 {
            world.graze(1);
        }
        assert!(world.creatures[1].energy > energy);
        assert!((world.matter() - before).abs() < 1e-9);
        // A pure hunter gets nothing from plankton.
        let energy = world.creatures[0].energy;
        world.graze(0);
        assert_eq!(world.creatures[0].energy, energy);
    }

    #[test]
    fn sensors_point_at_prey_and_threat() {
        let mut world = duel(2.0, 0.7);
        world.creatures[0].heading = 0.0;
        world.creatures[0].genome.vision_range = 10.0;
        world.creatures[1].genome.vision_range = 10.0;
        world.creatures[1].x += 3.0;
        world.creatures[1].heading = PI;
        world.rebuild_spatial_hash();
        let hunter = world.sensors(0);
        assert!((hunter[3] - 1.0).abs() < 1e-9 && hunter[4].abs() < 1e-9);
        assert!((hunter[5] - 0.7).abs() < 1e-9);
        assert_eq!(hunter[6..9], [0.0; 3]);
        let prey = world.sensors(1);
        assert!((prey[6] - 1.0).abs() < 1e-9 && (prey[8] - 0.7).abs() < 1e-9);
        assert_eq!(prey[3..6], [0.0; 3]);
    }

    #[test]
    fn the_unfed_starve_and_the_old_die() {
        let mut world = duel(2.0, 0.7);
        world.plankton.fill(0.0);
        let mut ticks = 0;
        while world.alive_count() > 0 && ticks < 20_000 {
            world.tick();
            ticks += 1;
        }
        assert_eq!(world.alive_count(), 0);
        assert!(world.deaths + world.kills >= 2);
        assert_eq!(world.guild_count(Guild::Grazer), 0);
    }
}
