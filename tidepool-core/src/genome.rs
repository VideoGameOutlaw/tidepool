//! Heritable traits and mutation/crossover operators.
//!
//! Every numeric trait is clamped to a fixed interval.  Keeping the bounds in
//! one place makes mutation safe: no operator can produce a value the rest of
//! the simulation cannot handle.

use crate::brain;
use crate::rng::Rng;

pub const BODY_MIN: f64 = 0.35;
pub const BODY_MAX: f64 = 3.0;
pub const SPEED_MIN: f64 = 0.15;
pub const SPEED_MAX: f64 = 2.0;
pub const VISION_MIN: f64 = 2.0;
pub const VISION_MAX: f64 = 20.0;
pub const ANGLE_MIN: f64 = 0.4;
pub const ANGLE_MAX: f64 = std::f64::consts::PI;
pub const MUTATION_MIN: f64 = 0.003;
pub const MUTATION_MAX: f64 = 0.25;
/// Number of axes in trait space.
pub const TRAITS: usize = 9;

#[derive(Clone, Debug, PartialEq)]
pub struct Genome {
    pub body_size: f64,
    /// Linear RGB, each component in `[0, 1]`.
    pub colour: [f64; 3],
    pub speed: f64,
    pub vision_range: f64,
    pub vision_angle: f64,
    /// `-1` is a pure predator, `+1` a pure grazer.
    pub diet: f64,
    /// `0` filters plankton from the water, `1` picks detritus off the bottom.
    pub benthic: f64,
    pub mutation_rate: f64,
    pub brain_weights: Vec<f64>,
}

impl Genome {
    pub fn random(rng: &mut Rng) -> Self {
        Self {
            body_size: rng.range(0.55, 1.65),
            colour: [rng.next_f64(), rng.next_f64(), rng.next_f64()],
            speed: rng.range(0.45, 1.35),
            vision_range: rng.range(5.0, 15.0),
            vision_angle: rng.range(1.1, 3.0),
            diet: rng.range(-1.0, 1.0),
            benthic: rng.next_f64(),
            mutation_rate: rng.range(0.012, 0.040),
            brain_weights: (0..brain::WEIGHT_COUNT)
                .map(|_| rng.gaussian(0.0, 0.55).clamp(-2.0, 2.0))
                .collect(),
        }
    }

    /// A mutated copy.  Structural genes use a per-gene scale so that a
    /// mutation rate of 0.05 means roughly "five percent of the trait range".
    pub fn mutate(&self, rng: &mut Rng) -> Self {
        let rate = self.mutation_rate;
        let mut child = self.clone();

        mutate_gene(
            rng,
            rate,
            &mut child.body_size,
            BODY_MIN,
            BODY_MAX,
            BODY_MAX - BODY_MIN,
            1.0,
        );
        for c in &mut child.colour {
            mutate_gene(rng, rate, c, 0.0, 1.0, 1.0, 1.0);
        }
        mutate_gene(rng, rate, &mut child.speed, SPEED_MIN, SPEED_MAX, 1.85, 1.0);
        mutate_gene(
            rng,
            rate,
            &mut child.vision_range,
            VISION_MIN,
            VISION_MAX,
            18.0,
            1.0,
        );
        mutate_gene(
            rng,
            rate,
            &mut child.vision_angle,
            ANGLE_MIN,
            ANGLE_MAX,
            ANGLE_MAX - ANGLE_MIN,
            1.0,
        );
        mutate_gene(rng, rate, &mut child.diet, -1.0, 1.0, 2.0, 1.0);
        mutate_gene(rng, rate, &mut child.benthic, 0.0, 1.0, 1.0, 1.0);
        mutate_gene(
            rng,
            rate,
            &mut child.mutation_rate,
            MUTATION_MIN,
            MUTATION_MAX,
            MUTATION_MAX - MUTATION_MIN,
            0.5,
        );

        for w in &mut child.brain_weights {
            let scale = if rng.chance(0.015) { 6.0 } else { 1.0 };
            *w = (*w + rng.gaussian(0.0, rate * 1.1 * scale)).clamp(-3.0, 3.0);
        }

        child
    }

    /// Uniform crossover for brain weights and a random blend for every
    /// structural gene.  The result is always inside the gene bounds.
    pub fn crossover(a: &Self, b: &Self, rng: &mut Rng) -> Self {
        fn blend(rng: &mut Rng, a: f64, b: f64) -> f64 {
            let t = rng.next_f64();
            a + (b - a) * t
        }

        let brain_weights = a
            .brain_weights
            .iter()
            .zip(b.brain_weights.iter())
            .map(|(&wa, &wb)| if rng.chance(0.5) { wa } else { wb })
            .collect();

        Self {
            body_size: blend(rng, a.body_size, b.body_size).clamp(BODY_MIN, BODY_MAX),
            colour: [
                blend(rng, a.colour[0], b.colour[0]),
                blend(rng, a.colour[1], b.colour[1]),
                blend(rng, a.colour[2], b.colour[2]),
            ],
            speed: blend(rng, a.speed, b.speed).clamp(SPEED_MIN, SPEED_MAX),
            vision_range: blend(rng, a.vision_range, b.vision_range).clamp(VISION_MIN, VISION_MAX),
            vision_angle: blend(rng, a.vision_angle, b.vision_angle).clamp(ANGLE_MIN, ANGLE_MAX),
            diet: blend(rng, a.diet, b.diet).clamp(-1.0, 1.0),
            benthic: blend(rng, a.benthic, b.benthic).clamp(0.0, 1.0),
            mutation_rate: blend(rng, a.mutation_rate, b.mutation_rate)
                .clamp(MUTATION_MIN, MUTATION_MAX),
            brain_weights,
        }
    }

    /// The heritable phenotype on comparable axes.  Axes that decide what an
    /// animal can eat weigh more than cosmetic ones.  Brain weights are left
    /// out: 195 nearly neutral numbers would drown the traits that matter.
    pub fn traits(&self) -> [f64; TRAITS] {
        [
            1.2 * (self.body_size - BODY_MIN) / (BODY_MAX - BODY_MIN),
            0.8 * (self.speed - SPEED_MIN) / (SPEED_MAX - SPEED_MIN),
            0.5 * (self.vision_range - VISION_MIN) / (VISION_MAX - VISION_MIN),
            0.3 * (self.vision_angle - ANGLE_MIN) / (ANGLE_MAX - ANGLE_MIN),
            1.4 * (self.diet + 1.0) * 0.5,
            1.4 * self.benthic,
            0.4 * self.colour[0],
            0.4 * self.colour[1],
            0.4 * self.colour[2],
        ]
    }

    /// Euclidean distance in trait space: decides who may mate with whom.
    pub fn distance(&self, other: &Self) -> f64 {
        trait_distance(&self.traits(), &other.traits())
    }

    /// Ability to digest plants and detritus, in `[0, 1]`.
    pub fn herbivory(&self) -> f64 {
        self.diet.clamp(0.0, 1.0)
    }

    /// Ability to kill and digest animals, in `[0, 1]`.
    pub fn carnivory(&self) -> f64 {
        ((0.2 - self.diet) / 1.2).clamp(0.0, 1.0)
    }

    /// Filtering and bottom-feeding efficiency.  The convex trade-off makes a
    /// half-and-half feeder worse at both than a specialist at one.
    pub fn filter_skill(&self) -> f64 {
        self.herbivory() * (1.0 - self.benthic).powf(1.6)
    }

    pub fn pick_skill(&self) -> f64 {
        self.herbivory() * self.benthic.powf(1.6)
    }

    pub fn guild(&self) -> Guild {
        if self.diet < -0.2 {
            Guild::Predator
        } else if self.diet < 0.3 {
            Guild::Omnivore
        } else if self.benthic > 0.5 {
            Guild::Scavenger
        } else {
            Guild::Grazer
        }
    }
}

/// Ecological role, read off the diet and foraging genes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guild {
    Grazer,
    Scavenger,
    Omnivore,
    Predator,
}

impl Guild {
    pub const ALL: [Guild; 4] = [
        Guild::Grazer,
        Guild::Scavenger,
        Guild::Omnivore,
        Guild::Predator,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Grazer => "grazer",
            Self::Scavenger => "scavenger",
            Self::Omnivore => "omnivore",
            Self::Predator => "predator",
        }
    }
}

pub fn trait_distance(a: &[f64; TRAITS], b: &[f64; TRAITS]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).powi(2))
        .sum::<f64>()
        .sqrt()
}

fn mutate_gene(
    rng: &mut Rng,
    rate: f64,
    value: &mut f64,
    min: f64,
    max: f64,
    range: f64,
    scale: f64,
) {
    // Most mutations are small; a few are large enough to found a new form.
    let rare = if rng.chance(0.03) { 4.0 } else { 1.0 };
    *value = (*value + rng.gaussian(0.0, rate * range * scale * rare)).clamp(min, max);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_genome_is_in_bounds() {
        let mut rng = Rng::new(11);
        for _ in 0..500 {
            let g = Genome::random(&mut rng);
            assert!((BODY_MIN..=BODY_MAX).contains(&g.body_size));
            assert!((SPEED_MIN..=SPEED_MAX).contains(&g.speed));
            assert!((VISION_MIN..=VISION_MAX).contains(&g.vision_range));
            assert!((ANGLE_MIN..=ANGLE_MAX).contains(&g.vision_angle));
            assert!((-1.0..=1.0).contains(&g.diet));
            assert!((MUTATION_MIN..=MUTATION_MAX).contains(&g.mutation_rate));
            assert_eq!(g.brain_weights.len(), brain::WEIGHT_COUNT);
        }
    }

    #[test]
    fn mutation_stays_in_bounds_over_many_generations() {
        let mut rng = Rng::new(12);
        let mut g = Genome::random(&mut rng);
        for _ in 0..20_000 {
            g = g.mutate(&mut rng);
            assert!((BODY_MIN..=BODY_MAX).contains(&g.body_size));
            assert!((SPEED_MIN..=SPEED_MAX).contains(&g.speed));
            assert!((VISION_MIN..=VISION_MAX).contains(&g.vision_range));
            assert!((ANGLE_MIN..=ANGLE_MAX).contains(&g.vision_angle));
            assert!((-1.0..=1.0).contains(&g.diet));
            assert!((MUTATION_MIN..=MUTATION_MAX).contains(&g.mutation_rate));
            assert!(g.colour.iter().all(|c| (0.0..=1.0).contains(c)));
            assert!(g.brain_weights.iter().all(|w| (-3.0..=3.0).contains(w)));
        }
    }

    #[test]
    fn distance_is_metric_like() {
        let mut rng = Rng::new(13);
        let a = Genome::random(&mut rng);
        let b = Genome::random(&mut rng);
        assert_eq!(a.distance(&a), 0.0);
        assert!(a.distance(&b) > 0.0);
        assert!((a.distance(&b) - b.distance(&a)).abs() < 1e-12);
    }

    #[test]
    fn child_of_crossover_sits_between_parents() {
        let mut rng = Rng::new(14);
        let a = Genome::random(&mut rng);
        let b = Genome::random(&mut rng);
        let child = Genome::crossover(&a, &b, &mut rng);
        let lo = a.body_size.min(b.body_size);
        let hi = a.body_size.max(b.body_size);
        assert!(child.body_size >= lo - 1e-12 && child.body_size <= hi + 1e-12);
        assert_eq!(child.brain_weights.len(), brain::WEIGHT_COUNT);
    }

    #[test]
    fn crossover_is_deterministic() {
        let mut rng = Rng::new(15);
        let a = Genome::random(&mut rng);
        let b = Genome::random(&mut rng);
        let c1 = Genome::crossover(&a, &b, &mut Rng::new(16));
        let c2 = Genome::crossover(&a, &b, &mut Rng::new(16));
        assert_eq!(c1, c2);
    }

    #[test]
    fn guilds_follow_diet_and_foraging() {
        let mut g = Genome::random(&mut Rng::new(17));
        for (diet, benthic, guild) in [
            (1.0, 0.0, Guild::Grazer),
            (1.0, 1.0, Guild::Scavenger),
            (0.0, 0.5, Guild::Omnivore),
            (-1.0, 0.5, Guild::Predator),
        ] {
            g.diet = diet;
            g.benthic = benthic;
            assert_eq!(g.guild(), guild);
        }
    }

    #[test]
    fn half_and_half_feeders_lose_to_specialists() {
        let mut g = Genome::random(&mut Rng::new(18));
        g.diet = 1.0;
        g.benthic = 0.0;
        assert_eq!((g.filter_skill(), g.pick_skill()), (1.0, 0.0));
        g.benthic = 0.5;
        assert!(g.filter_skill() + g.pick_skill() < 0.7);
        g.diet = -1.0;
        assert_eq!(g.filter_skill() + g.pick_skill(), 0.0);
        assert_eq!(g.carnivory(), 1.0);
    }
}
