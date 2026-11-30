//! Species bookkeeping and the live phylogeny.
//!
//! Offspring belong to their mother's species.  Every few days each species is
//! examined as a cloud of points in trait space; if the cloud has come apart
//! into two well separated clusters, the smaller cluster is given a new name
//! and recorded as a daughter lineage.  A single odd mutant therefore never
//! makes a species: a lineage has to establish itself first.

use std::collections::HashSet;

use crate::genome::{trait_distance, Genome, TRAITS};
use crate::names::generate_name;
use crate::rng::Rng;

/// A cluster must hold this many animals to be named.
pub const MIN_CLUSTER: usize = 6;
/// Separation (Ashman's D) that two-means reports for the halves of one large
/// normal cloud: it always finds two parts, so this much proves nothing.
const NULL_SEPARATION: f64 = 2.65;
/// How much smaller clouds inflate it: with few points in many dimensions there
/// is always some direction along which chance has opened a gap.  Calibrated
/// so that normal clouds of 12 to 400 points are not split.
const SMALL_SAMPLE: f64 = 2.5;

/// The separation required of a species with `n` members.
pub fn required_separation(n: usize) -> f64 {
    NULL_SEPARATION * (1.0 + SMALL_SAMPLE * (TRAITS as f64 / n.max(1) as f64).sqrt())
}

const MAX_HISTORY: usize = 1_500;

#[derive(Clone, Debug, PartialEq)]
pub struct Species {
    pub id: usize,
    pub name: String,
    pub parent: Option<usize>,
    /// The genome nearest the centre of the species when last examined.
    pub exemplar: Genome,
    /// Display colour, fixed at founding so a species stays recognisable.
    pub colour: [f64; 3],
    pub birth_tick: u64,
    pub death_tick: Option<u64>,
    pub population: usize,
    pub peak_population: usize,
    /// Population sampled once per day, from founding to extinction.
    pub population_history: Vec<u32>,
}

impl Species {
    pub fn is_alive(&self) -> bool {
        self.death_tick.is_none()
    }
}

/// A species that has come apart: indices (into the slice that was examined)
/// of the members that belong to the new lineage.
#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    pub members: Vec<usize>,
    pub exemplar: usize,
    pub separation: f64,
}

#[derive(Clone, Debug)]
pub struct Phylogeny {
    species: Vec<Species>,
    next_id: usize,
    used_names: HashSet<String>,
    /// Minimum distance between cluster centres in trait space.
    pub speciation_threshold: f64,
}

impl Phylogeny {
    pub fn new(speciation_threshold: f64) -> Self {
        Self {
            species: Vec::new(),
            next_id: 0,
            used_names: HashSet::new(),
            speciation_threshold,
        }
    }

    pub fn species_list(&self) -> &[Species] {
        &self.species
    }

    pub fn species_count(&self) -> usize {
        self.species.len()
    }

    pub fn alive_species_count(&self) -> usize {
        self.alive_species().count()
    }

    pub fn alive_species(&self) -> impl Iterator<Item = &Species> {
        self.species.iter().filter(|s| s.is_alive())
    }

    pub fn get(&self, id: usize) -> Option<&Species> {
        // Ids are handed out in order, so the index usually matches.
        match self.species.get(id) {
            Some(s) if s.id == id => Some(s),
            _ => self.species.iter().find(|s| s.id == id),
        }
    }

    pub fn get_mut(&mut self, id: usize) -> Option<&mut Species> {
        self.species.iter_mut().find(|s| s.id == id)
    }

    /// Register a lineage and return its id.
    pub fn found(
        &mut self,
        genome: &Genome,
        tick: u64,
        parent: Option<usize>,
        rng: &mut Rng,
    ) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        let genus = parent
            .and_then(|p| self.get(p))
            .and_then(|s| s.name.split(' ').next())
            .map(str::to_string);
        let name = generate_name(rng, genus.as_deref(), &mut self.used_names);
        let colour = distinct_colour(genome.colour, self.alive_species().map(|s| s.colour));
        self.species.push(Species {
            id,
            name,
            parent,
            exemplar: genome.clone(),
            colour,
            birth_tick: tick,
            death_tick: None,
            population: 0,
            peak_population: 0,
            population_history: Vec::new(),
        });
        id
    }

    /// Store current populations.  Returns `(name, birth_tick)` for every
    /// species that died out since the last call.
    pub fn update_populations(
        &mut self,
        count: impl Fn(usize) -> usize,
        tick: u64,
    ) -> Vec<(String, u64)> {
        let mut extinct = Vec::new();
        for species in &mut self.species {
            let population = count(species.id);
            species.population = population;
            species.peak_population = species.peak_population.max(population);
            if population == 0 && species.death_tick.is_none() {
                species.death_tick = Some(tick);
                species.population_history.push(0);
                extinct.push((species.name.clone(), species.birth_tick));
            } else if population > 0 {
                species.death_tick = None;
            }
        }
        extinct
    }

    /// Append the current population of every living species to its history.
    pub fn record_history(&mut self) {
        for species in self.species.iter_mut().filter(|s| s.is_alive()) {
            species.population_history.push(species.population as u32);
            if species.population_history.len() > MAX_HISTORY {
                species.population_history.remove(0);
            }
        }
    }

    /// Depth of a species below its founder, guarding against bad save data.
    pub fn lineage_depth(&self, id: usize) -> usize {
        let mut depth = 0;
        let mut current = self.get(id).and_then(|s| s.parent);
        while let Some(parent) = current {
            depth += 1;
            if depth > self.species.len() {
                break;
            }
            current = self.get(parent).and_then(|s| s.parent);
        }
        depth
    }

    pub(crate) fn push_loaded(&mut self, species: Species) {
        self.next_id = self.next_id.max(species.id + 1);
        self.used_names.insert(species.name.clone());
        self.species.push(species);
    }

    pub(crate) fn set_next_id(&mut self, next_id: usize) {
        self.next_id = next_id;
    }

    pub(crate) fn next_id(&self) -> usize {
        self.next_id
    }
}

/// Decide whether a set of genomes has come apart into two species.
///
/// Two-means with a deterministic farthest-point start, accepted only if both
/// clusters are viable, their centres are at least `threshold` apart and the
/// gap is large compared with the spread along the line joining the centres.
pub fn find_split(points: &[[f64; TRAITS]], threshold: f64) -> Option<Split> {
    if points.len() < 2 * MIN_CLUSTER {
        return None;
    }
    let all: Vec<usize> = (0..points.len()).collect();
    let mean = centroid(points, &all);
    let first = farthest(points, &mean);
    let second = farthest(points, &points[first]);
    let mut centres = [points[first], points[second]];
    let mut groups = [Vec::new(), Vec::new()];
    for _ in 0..12 {
        let mut next = [Vec::new(), Vec::new()];
        for (i, p) in points.iter().enumerate() {
            let nearer_second = trait_distance(p, &centres[1]) < trait_distance(p, &centres[0]);
            next[usize::from(nearer_second)].push(i);
        }
        if next[0].is_empty() || next[1].is_empty() {
            return None;
        }
        centres = [centroid(points, &next[0]), centroid(points, &next[1])];
        let settled = next == groups;
        groups = next;
        if settled {
            break;
        }
    }
    if groups.iter().any(|g| g.len() < MIN_CLUSTER) {
        return None;
    }

    let gap = trait_distance(&centres[0], &centres[1]);
    if gap < threshold {
        return None;
    }
    let spread: f64 = (0..2)
        .map(|g| axis_variance(points, &groups[g], &centres[g], &centres[1 - g], gap))
        .sum::<f64>()
        .sqrt()
        .max(1e-9);
    let separation = std::f64::consts::SQRT_2 * gap / spread;
    if separation < required_separation(points.len()) {
        return None;
    }
    let small = usize::from(groups[1].len() <= groups[0].len());
    let members = std::mem::take(&mut groups[small]);
    let exemplar = nearest(points, &members, &centres[small]);
    Some(Split {
        members,
        exemplar,
        separation,
    })
}

pub fn centroid(points: &[[f64; TRAITS]], members: &[usize]) -> [f64; TRAITS] {
    let mut c = [0.0; TRAITS];
    for &i in members {
        for (sum, v) in c.iter_mut().zip(points[i]) {
            *sum += v;
        }
    }
    c.map(|v| v / members.len().max(1) as f64)
}

/// Member closest to a point; ties go to the lowest index.
pub fn nearest(points: &[[f64; TRAITS]], members: &[usize], to: &[f64; TRAITS]) -> usize {
    let mut best = members[0];
    let mut best_distance = f64::MAX;
    for &i in members {
        let d = trait_distance(&points[i], to);
        if d < best_distance {
            best = i;
            best_distance = d;
        }
    }
    best
}

fn farthest(points: &[[f64; TRAITS]], from: &[f64; TRAITS]) -> usize {
    let mut best = 0;
    let mut best_distance = -1.0;
    for (i, p) in points.iter().enumerate() {
        let d = trait_distance(p, from);
        if d > best_distance {
            best = i;
            best_distance = d;
        }
    }
    best
}

fn axis_variance(
    points: &[[f64; TRAITS]],
    members: &[usize],
    centre: &[f64; TRAITS],
    other: &[f64; TRAITS],
    gap: f64,
) -> f64 {
    members
        .iter()
        .map(|&i| {
            let along: f64 = (0..TRAITS)
                .map(|a| (points[i][a] - centre[a]) * (other[a] - centre[a]) / gap)
                .sum();
            along * along
        })
        .sum::<f64>()
        / members.len() as f64
}

/// Keep a lineage's own hue when it is free; otherwise move to the middle of
/// the widest gap between living species, so that they can be told apart.
fn distinct_colour(own: [f64; 3], taken: impl Iterator<Item = [f64; 3]>) -> [f64; 3] {
    let hue = hue_of(own);
    let mut hues: Vec<f64> = taken.map(hue_of).collect();
    if hues.is_empty() {
        return own;
    }
    let clearance = |h: f64| {
        hues.iter()
            .map(|&o| {
                let d = (h - o).abs();
                d.min(1.0 - d)
            })
            .fold(1.0, f64::min)
    };
    let chosen = if clearance(hue) > 0.055 {
        hue
    } else {
        hues.sort_by(f64::total_cmp);
        let mut best = (0.0, hue);
        for i in 0..hues.len() {
            let start = hues[i];
            let end = if i + 1 < hues.len() {
                hues[i + 1]
            } else {
                hues[0] + 1.0
            };
            if end - start > best.0 {
                best = (end - start, (start + (end - start) * 0.5).fract());
            }
        }
        best.1
    };
    let max = own.iter().copied().fold(0.0, f64::max);
    let min = own.iter().copied().fold(1.0, f64::min);
    let saturation = if max > 0.0 { (max - min) / max } else { 0.0 };
    hsv(chosen, saturation.clamp(0.45, 0.85), max.clamp(0.6, 0.95))
}

fn hue_of([r, g, b]: [f64; 3]) -> f64 {
    let max = r.max(g).max(b);
    let delta = max - r.min(g).min(b);
    if delta < 1e-9 {
        return 0.0;
    }
    let sextant = if max == r {
        ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    sextant / 6.0
}

fn hsv(h: f64, s: f64, v: f64) -> [f64; 3] {
    let channel = |n: f64| {
        let k = (n + h * 6.0).rem_euclid(6.0);
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [channel(5.0), channel(3.0), channel(1.0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cloud(rng: &mut Rng, n: usize, axis: usize, centre: f64, sd: f64) -> Vec<[f64; TRAITS]> {
        (0..n)
            .map(|_| {
                let mut p = [0.5; TRAITS];
                for v in &mut p {
                    *v += rng.gaussian(0.0, sd);
                }
                p[axis] = centre + rng.gaussian(0.0, sd);
                p
            })
            .collect()
    }

    #[test]
    fn normal_clouds_are_not_split() {
        // 1,600 clouds of every size the pool produces.
        let mut rng = Rng::new(1);
        let mut splits = 0;
        let mut worst: f64 = 0.0;
        for trial in 0..1_600 {
            let n = [12, 16, 24, 40, 70, 120, 200, 400][trial % 8];
            let points = cloud(&mut rng, n, 0, 0.5, 0.3);
            if let Some(split) = find_split(&points, 0.05) {
                splits += 1;
                worst = worst.max(split.separation / required_separation(n));
            }
        }
        assert!(splits == 0, "{splits} false splits, worst {worst:.2}");
    }

    #[test]
    fn two_separated_clouds_are_split_exactly() {
        let mut rng = Rng::new(2);
        let mut points = cloud(&mut rng, 40, 4, 0.2, 0.04);
        points.extend(cloud(&mut rng, 15, 4, 0.9, 0.04));
        let split = find_split(&points, 0.3).expect("clear bimodality");
        assert_eq!(split.members, (40..55).collect::<Vec<_>>());
        assert!(split.members.contains(&split.exemplar));
        // The same clouds are one species if the gap must exceed one unit.
        assert_eq!(find_split(&points, 1.0), None);
    }

    #[test]
    fn a_few_mutants_do_not_make_a_species() {
        let mut rng = Rng::new(3);
        let mut points = cloud(&mut rng, 60, 4, 0.2, 0.04);
        points.extend(cloud(&mut rng, MIN_CLUSTER - 1, 4, 1.4, 0.04));
        assert_eq!(find_split(&points, 0.3), None);
    }

    #[test]
    fn daughters_keep_the_genus_and_record_their_parent() {
        let mut rng = Rng::new(4);
        let g = Genome::random(&mut rng);
        let mut phylo = Phylogeny::new(0.3);
        let a = phylo.found(&g, 0, None, &mut rng);
        let b = phylo.found(&g, 50, Some(a), &mut rng);
        let name = |id: usize| phylo.get(id).unwrap().name.clone();
        assert_ne!(name(a), name(b));
        assert_eq!(name(a).split(' ').next(), name(b).split(' ').next());
        assert_eq!(phylo.get(b).unwrap().parent, Some(a));
        assert_eq!(phylo.lineage_depth(b), 1);
    }

    #[test]
    fn extinction_is_reported_once_and_history_stops() {
        let mut rng = Rng::new(5);
        let g = Genome::random(&mut rng);
        let mut phylo = Phylogeny::new(0.3);
        let id = phylo.found(&g, 10, None, &mut rng);
        assert!(phylo.update_populations(|_| 7, 100).is_empty());
        phylo.record_history();
        assert!(phylo.update_populations(|_| 3, 200).is_empty());
        phylo.record_history();
        let gone = phylo.update_populations(|_| 0, 300);
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].1, 10);
        assert!(phylo.update_populations(|_| 0, 400).is_empty());
        phylo.record_history();
        let s = phylo.get(id).unwrap();
        assert_eq!(s.death_tick, Some(300));
        assert_eq!(s.peak_population, 7);
        assert_eq!(s.population_history, vec![7, 3, 0]);
    }

    #[test]
    fn living_species_get_distinct_hues() {
        let mut rng = Rng::new(6);
        let mut phylo = Phylogeny::new(0.3);
        let g = Genome::random(&mut rng);
        for i in 0..8 {
            phylo.found(&g, i, None, &mut rng);
        }
        let hues: Vec<f64> = phylo
            .species_list()
            .iter()
            .map(|s| hue_of(s.colour))
            .collect();
        for i in 0..8 {
            for j in 0..i {
                let d = (hues[i] - hues[j]).abs();
                assert!(d.min(1.0 - d) > 0.05, "{i} and {j} share a hue");
            }
        }
    }

    #[test]
    fn hsv_matches_known_colours() {
        assert_eq!(hsv(0.0, 1.0, 1.0), [1.0, 0.0, 0.0]);
        assert_eq!(hsv(1.0 / 3.0, 1.0, 1.0), [0.0, 1.0, 0.0]);
        assert_eq!(hsv(0.5, 0.0, 0.4), [0.4, 0.4, 0.4]);
        for c in [[0.9_f64, 0.2, 0.3], [0.1, 0.7, 0.2], [0.3, 0.4, 0.8]] {
            let max = c[0].max(c[1]).max(c[2]);
            let min = c[0].min(c[1]).min(c[2]);
            let back = hsv(hue_of(c), (max - min) / max, max);
            for (x, y) in c.iter().zip(back) {
                assert!((x - y).abs() < 1e-12);
            }
        }
    }
}
