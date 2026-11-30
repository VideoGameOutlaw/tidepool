//! One organism: position, orientation, energy store, genome and brain.

use crate::brain::Brain;
use crate::genome::Genome;

/// Energy burned per tick just to stay alive, per unit of `mass^0.75`.
pub const BASAL_RATE: f64 = 0.0032;
/// Extra basal cost of a pure hunter, as a share of the basal rate.
pub const HUNTER_UPKEEP: f64 = 0.75;
/// Share of its metabolism a starving pure hunter can shut down.
pub const FASTING: f64 = 0.8;
/// Energy burned per tick by swimming, per unit `mass * speed^2`.
pub const MOVE_COST: f64 = 0.0009;
/// Maximum steering change in radians per tick.
pub const MAX_TURN: f64 = 0.42;

#[derive(Clone, Debug, PartialEq)]
pub struct Creature {
    pub id: u64,
    pub species_id: usize,
    pub x: f64,
    pub y: f64,
    /// Radians, counter-clockwise from +x.
    pub heading: f64,
    pub energy: f64,
    pub age: u64,
    /// Ticks remaining before this animal can hunt again.
    pub digesting: u16,
    pub genome: Genome,
    pub brain: Brain,
}

impl Creature {
    pub fn new(
        id: u64,
        species_id: usize,
        x: f64,
        y: f64,
        heading: f64,
        genome: Genome,
        energy: f64,
    ) -> Self {
        Self {
            id,
            species_id,
            x,
            y,
            heading,
            energy,
            age: 0,
            digesting: 0,
            brain: Brain::new(),
            genome,
        }
    }

    pub fn body_mass(&self) -> f64 {
        self.genome.body_size
    }

    /// Kleiber scaling: basal metabolism is proportional to `mass^0.75`.  The
    /// muscle and teeth of a hunter cost extra to keep.
    pub fn basal_cost(&self) -> f64 {
        let carnivory = self.genome.carnivory();
        let hunter = 1.0 + HUNTER_UPKEEP * carnivory;
        let fasting = 1.0 - FASTING * carnivory * (1.0 - self.energy_fraction().sqrt());
        BASAL_RATE * hunter * fasting * self.body_mass().powf(0.75)
    }

    /// Swimming cost grows with mass and with the square of speed, matching
    /// quadratic drag at low Reynolds number in a simple, honest way.
    pub fn movement_cost(&self, thrust: f64) -> f64 {
        let speed = self.genome.speed * thrust.clamp(0.0, 1.0);
        MOVE_COST * self.body_mass() * speed * speed
    }

    pub fn max_age(&self) -> u64 {
        (2_400.0 + 900.0 * self.body_mass()) as u64
    }

    pub fn energy_fraction(&self) -> f64 {
        (self.energy / (self.max_energy()).max(0.001)).clamp(0.0, 1.0)
    }

    pub fn max_energy(&self) -> f64 {
        5.5 * self.body_mass() + 1.0
    }

    /// Reserves needed before breeding.
    pub fn breeding_energy(&self) -> f64 {
        2.9 * self.body_mass() + 0.4
    }

    /// Carbon held in body and reserves.
    pub fn matter(&self) -> f64 {
        self.body_mass() + self.energy
    }

    pub fn forward(&self) -> (f64, f64) {
        (self.heading.cos(), self.heading.sin())
    }

    /// Wrap a heading into `[-pi, pi)`.
    pub fn wrap_heading(angle: f64) -> f64 {
        let tau = std::f64::consts::TAU;
        let a = (angle + std::f64::consts::PI).rem_euclid(tau) - std::f64::consts::PI;
        if a < -std::f64::consts::PI {
            a + tau
        } else {
            a
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::Rng;

    fn creature_with_body(body: f64) -> Creature {
        let mut rng = Rng::new(1);
        let mut genome = Genome::random(&mut rng);
        genome.body_size = body;
        genome.diet = 1.0;
        Creature::new(0, 0, 1.0, 1.0, 0.0, genome, 1.0)
    }

    #[test]
    fn basal_metabolism_follows_kleiber() {
        let small = creature_with_body(1.0);
        let large = creature_with_body(16.0);
        let ratio = large.basal_cost() / small.basal_cost();
        // 16^0.75 = 8
        assert!((ratio - 8.0).abs() < 1e-9, "ratio {ratio}");
    }

    #[test]
    fn movement_cost_is_quadratic_in_thrust() {
        let c = creature_with_body(1.0);
        let half = c.movement_cost(0.5);
        let full = c.movement_cost(1.0);
        assert!((full / half - 4.0).abs() < 1e-9);
        assert_eq!(c.movement_cost(0.0), 0.0);
    }

    #[test]
    fn max_age_increases_with_body() {
        assert!(creature_with_body(2.0).max_age() > creature_with_body(0.5).max_age());
    }

    #[test]
    fn heading_wrap_is_stable() {
        for k in -10..=10 {
            let a = Creature::wrap_heading(k as f64 * std::f64::consts::PI);
            assert!((-std::f64::consts::PI..std::f64::consts::PI).contains(&a));
        }
        assert!((Creature::wrap_heading(0.0)).abs() < 1e-12);
    }
}
