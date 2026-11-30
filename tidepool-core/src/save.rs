//! Versioned, self-describing save files.
//!
//! The format is a little-endian binary stream with a magic header and an
//! explicit version.  Every read is bounds checked and every value that feeds
//! the simulation is validated or clamped, so a truncated or corrupt file
//! produces a [`SaveError`] rather than a panic.
//!
//! The complete generator state, hidden brain state, phylogeny history and
//! event log are stored.  Loading a save and continuing therefore reproduces
//! the same future as the original world; this is checked by a round-trip
//! continuation test.

use std::fmt;

use crate::brain::{self, Brain};
use crate::creature::Creature;
use crate::genome::{
    Genome, ANGLE_MAX, ANGLE_MIN, BODY_MAX, BODY_MIN, MUTATION_MAX, MUTATION_MIN, SPEED_MAX,
    SPEED_MIN, VISION_MAX, VISION_MIN,
};
use crate::rng::Rng;
use crate::species::{Phylogeny, Species};
use crate::terrain::Terrain;
use crate::world::{Config, Event, EventKind, World};

const MAGIC: &[u8; 5] = b"TPOOL";
pub const VERSION: u32 = 2;
const MAX_GRID_CELLS: usize = 4_000_000;
const MAX_CREATURES: usize = 1_000_000;
const MAX_STRING: usize = 8_192;

#[derive(Debug, PartialEq, Eq)]
pub enum SaveError {
    UnexpectedEof,
    BadMagic,
    UnsupportedVersion(u32),
    BadUtf8,
    TooLarge,
    Invalid(&'static str),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEof => write!(f, "save file ended unexpectedly"),
            Self::BadMagic => write!(f, "not a Tidepool save file"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported save version {v}"),
            Self::BadUtf8 => write!(f, "save file contains invalid UTF-8"),
            Self::TooLarge => write!(f, "save file declares an implausibly large allocation"),
            Self::Invalid(what) => write!(f, "invalid save data: {what}"),
        }
    }
}

impl std::error::Error for SaveError {}

pub fn save(world: &World) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 * 1024);
    out.extend_from_slice(MAGIC);
    put_u32(&mut out, VERSION);

    put_config(&mut out, &world.config);
    put_u64(&mut out, world.seed);
    put_u64(&mut out, world.rng.state());
    put_u64(&mut out, world.rng.increment());
    put_u64(&mut out, world.tick);
    put_u64(&mut out, world.next_creature_id);

    for value in [
        world.light,
        world.water_level,
        world.water_line,
        world.season,
        world.solar_in,
        world.heat_out,
        world.injected_matter,
        world.injected_energy,
        world.initial_matter,
        world.initial_energy,
    ] {
        put_f64(&mut out, value);
    }
    for value in [world.births, world.deaths, world.kills, world.migrants] {
        put_u64(&mut out, value);
    }

    put_u32(&mut out, world.cols as u32);
    put_u32(&mut out, world.rows as u32);
    for &value in &world.plankton {
        put_f64(&mut out, value);
    }
    for &value in world.detritus.iter().chain(&world.nutrient) {
        put_f64(&mut out, value);
    }

    put_u32(&mut out, world.creatures.len() as u32);
    for creature in &world.creatures {
        put_u64(&mut out, creature.id);
        put_u64(&mut out, creature.species_id as u64);
        for value in [creature.x, creature.y, creature.heading, creature.energy] {
            put_f64(&mut out, value);
        }
        put_u64(&mut out, creature.age);
        put_u32(&mut out, u32::from(creature.digesting));
        put_genome(&mut out, &creature.genome);
        put_u32(&mut out, creature.brain.hidden().len() as u32);
        for &value in creature.brain.hidden() {
            put_f64(&mut out, value);
        }
        put_u32(&mut out, creature.brain.outputs().len() as u32);
        for &value in creature.brain.outputs() {
            put_f64(&mut out, value);
        }
    }

    put_f64(&mut out, world.phylogeny.speciation_threshold);
    put_u64(&mut out, world.phylogeny.next_id() as u64);
    put_u32(&mut out, world.phylogeny.species_count() as u32);
    for species in world.phylogeny.species_list() {
        put_u64(&mut out, species.id as u64);
        put_string(&mut out, &species.name);
        put_i64(&mut out, species.parent.map_or(-1, |p| p as i64));
        put_u64(&mut out, species.birth_tick);
        put_i64(&mut out, species.death_tick.map_or(-1, |t| t as i64));
        put_u64(&mut out, species.population as u64);
        put_u64(&mut out, species.peak_population as u64);
        put_u32(&mut out, species.population_history.len() as u32);
        for &sample in &species.population_history {
            put_u32(&mut out, sample);
        }
        put_genome(&mut out, &species.exemplar);
        for value in species.colour {
            put_f64(&mut out, value);
        }
    }

    put_u32(&mut out, world.events.len() as u32);
    for event in &world.events {
        put_u64(&mut out, event.tick);
        put_u32(&mut out, event.kind as u32);
        put_string(&mut out, &event.message);
    }

    put_u32(&mut out, world.guild_history.len() as u32);
    for &count in world.guild_history.iter().flatten() {
        put_u32(&mut out, count);
    }

    out
}

pub fn load(data: &[u8]) -> Result<World, SaveError> {
    if data.len() < MAGIC.len() {
        return Err(SaveError::BadMagic);
    }
    let mut r = Reader::new(data);
    if r.take(MAGIC.len())? != MAGIC {
        return Err(SaveError::BadMagic);
    }
    let version = r.u32()?;
    if version != VERSION {
        return Err(SaveError::UnsupportedVersion(version));
    }

    let config = read_config(&mut r)?;
    let seed = r.u64()?;
    let rng_state = r.u64()?;
    let rng_inc = r.u64()?;
    let tick = r.u64()?;
    let next_creature_id = r.u64()?;

    let mut scalars = [0.0; 10];
    for value in &mut scalars {
        *value = r.f64()?;
        if !value.is_finite() {
            return Err(SaveError::Invalid("non-finite scalar"));
        }
    }
    let [light, water_level, water_line, season, solar_in, heat_out, injected_matter, injected_energy, initial_matter, initial_energy] =
        scalars;

    let births = r.u64()?;
    let deaths = r.u64()?;
    let kills = r.u64()?;
    let migrants = r.u64()?;

    let cols = r.u32()? as usize;
    let rows = r.u32()? as usize;
    if cols != config.world_width.round() as usize || rows != config.world_height.round() as usize {
        return Err(SaveError::Invalid("grid size does not match the world"));
    }
    let plankton = read_field(&mut r, cols * rows)?;
    let detritus = read_field(&mut r, cols * rows)?;
    let nutrient = read_field(&mut r, cols * rows)?;

    let creature_count = r.u32()? as usize;
    if creature_count > MAX_CREATURES {
        return Err(SaveError::TooLarge);
    }
    let mut creatures = Vec::with_capacity(creature_count);
    for _ in 0..creature_count {
        let id = r.u64()?;
        let species_id =
            usize::try_from(r.u64()?).map_err(|_| SaveError::Invalid("species id out of range"))?;
        let x = r.f64()?;
        let y = r.f64()?;
        let heading = r.f64()?;
        let energy = r.f64()?;
        if !x.is_finite() || !y.is_finite() || !heading.is_finite() || !energy.is_finite() {
            return Err(SaveError::Invalid("non-finite creature state"));
        }
        let age = r.u64()?;
        let digesting = r.u32()?.min(u32::from(u16::MAX)) as u16;
        let genome = read_genome(&mut r)?;

        let hidden_len = r.u32()? as usize;
        if hidden_len != brain::HIDDEN {
            return Err(SaveError::Invalid("bad hidden layer size"));
        }
        let mut hidden = Vec::with_capacity(hidden_len);
        for _ in 0..hidden_len {
            let value = r.f64()?;
            if !value.is_finite() {
                return Err(SaveError::Invalid("non-finite brain state"));
            }
            hidden.push(value);
        }
        let output_len = r.u32()? as usize;
        if output_len != brain::OUTPUTS {
            return Err(SaveError::Invalid("bad output layer size"));
        }
        let mut outputs = Vec::with_capacity(output_len);
        for _ in 0..output_len {
            let value = r.f64()?;
            if !value.is_finite() {
                return Err(SaveError::Invalid("non-finite brain output"));
            }
            outputs.push(value);
        }

        let mut brain = Brain::new();
        brain.restore(&hidden, &outputs);
        let mut creature = Creature::new(
            id,
            species_id,
            x.clamp(0.0, config.world_width),
            y.clamp(0.0, config.world_height),
            heading,
            genome,
            energy.max(0.0),
        );
        creature.age = age;
        creature.digesting = digesting;
        creature.brain = brain;
        creatures.push(creature);
    }

    let threshold = r.f64()?;
    if !threshold.is_finite() || !(0.001..=100.0).contains(&threshold) {
        return Err(SaveError::Invalid("speciation threshold"));
    }
    let next_species_id = usize::try_from(r.u64()?)
        .map_err(|_| SaveError::Invalid("species counter out of range"))?;
    let species_count = r.u32()? as usize;
    if species_count > 1_000_000 {
        return Err(SaveError::TooLarge);
    }
    let mut phylogeny = Phylogeny::new(threshold);
    phylogeny.set_next_id(next_species_id);
    for _ in 0..species_count {
        let id =
            usize::try_from(r.u64()?).map_err(|_| SaveError::Invalid("species id out of range"))?;
        let name = r.string()?;
        let parent_raw = r.i64()?;
        let parent = if parent_raw < 0 {
            None
        } else {
            Some(usize::try_from(parent_raw).map_err(|_| SaveError::Invalid("parent id"))?)
        };
        let birth_tick = r.u64()?;
        let death_raw = r.i64()?;
        let death_tick = if death_raw < 0 {
            None
        } else {
            Some(u64::try_from(death_raw).map_err(|_| SaveError::Invalid("death tick"))?)
        };
        let population =
            usize::try_from(r.u64()?).map_err(|_| SaveError::Invalid("population out of range"))?;
        let peak_population = usize::try_from(r.u64()?)
            .map_err(|_| SaveError::Invalid("peak population out of range"))?;
        let history_len = r.u32()? as usize;
        if history_len > 100_000 {
            return Err(SaveError::TooLarge);
        }
        let mut population_history = Vec::with_capacity(history_len);
        for _ in 0..history_len {
            population_history.push(r.u32()?);
        }
        let exemplar = read_genome(&mut r)?;
        let mut colour = [0.0; 3];
        for value in &mut colour {
            *value = finite(&mut r)?.clamp(0.0, 1.0);
        }
        phylogeny.push_loaded(Species {
            id,
            name,
            parent,
            exemplar,
            colour,
            birth_tick,
            death_tick,
            population,
            peak_population,
            population_history,
        });
    }

    let event_count = r.u32()? as usize;
    if event_count > 100_000 {
        return Err(SaveError::TooLarge);
    }
    let mut events = Vec::with_capacity(event_count);
    for _ in 0..event_count {
        let event_tick = r.u64()?;
        let kind = match r.u32()? {
            0 => EventKind::Speciation,
            1 => EventKind::Extinction,
            2 => EventKind::Arrival,
            3 => EventKind::Action,
            _ => return Err(SaveError::Invalid("event kind")),
        };
        let message = r.string()?;
        events.push(Event {
            tick: event_tick,
            kind,
            message,
        });
    }

    let guild_days = r.u32()? as usize;
    if guild_days > 100_000 {
        return Err(SaveError::TooLarge);
    }
    let mut guild_history = Vec::with_capacity(guild_days);
    for _ in 0..guild_days {
        guild_history.push([r.u32()?, r.u32()?, r.u32()?, r.u32()?]);
    }

    // The file may carry trailing bytes from a future extension; ignore them.
    let terrain = Terrain::generate(config.world_width, config.world_height, cols, rows, seed);
    let mut world = World {
        spatial: crate::grid::SpatialHash::new(
            config.world_width,
            config.world_height,
            config.spatial_cell,
        ),
        config,
        seed,
        rng: Rng::from_state(rng_state, rng_inc),
        tick,
        plankton,
        detritus,
        nutrient,
        cols,
        rows,
        terrain,
        light,
        water_level,
        water_line,
        season,
        creatures,
        phylogeny,
        events,
        next_creature_id,
        guild_history,
        solar_in,
        heat_out,
        injected_matter,
        injected_energy,
        initial_matter,
        initial_energy,
        births,
        deaths,
        kills,
        migrants,
        scratch: Vec::new(),
    };
    world.rebuild_spatial_hash();
    Ok(world)
}

fn read_field(r: &mut Reader<'_>, cells: usize) -> Result<Vec<f64>, SaveError> {
    let mut field = Vec::with_capacity(cells);
    for _ in 0..cells {
        let value = r.f64()?;
        if !value.is_finite() {
            return Err(SaveError::Invalid("non-finite field"));
        }
        field.push(value.max(0.0));
    }
    Ok(field)
}

fn put_config(out: &mut Vec<u8>, c: &Config) {
    for value in [
        c.world_width,
        c.world_height,
        c.initial_plankton,
        c.initial_nutrient,
        c.plankton_capacity,
        c.plankton_growth,
        c.plankton_maintenance,
        c.nutrient_half_saturation,
        c.plankton_diffusion,
        c.nutrient_diffusion,
        c.speciation_threshold,
        c.spatial_cell,
        c.reproduction_chance,
    ] {
        put_f64(out, value);
    }
    for value in [
        c.initial_creatures,
        c.max_population,
        c.day_length as usize,
        c.tide_length as usize,
        c.season_length_days as usize,
    ] {
        put_u64(out, value as u64);
    }
}

fn read_config(r: &mut Reader<'_>) -> Result<Config, SaveError> {
    let mut values = [0.0; 13];
    for value in &mut values {
        *value = r.f64()?;
        if !value.is_finite() {
            return Err(SaveError::Invalid("non-finite config"));
        }
    }
    let mut integers = [0u64; 5];
    for value in &mut integers {
        *value = r.u64()?;
    }

    let config = Config {
        world_width: values[0].clamp(16.0, 600.0),
        world_height: values[1].clamp(12.0, 400.0),
        initial_plankton: values[2].max(0.0),
        initial_nutrient: values[3].max(0.0),
        plankton_capacity: values[4].clamp(0.001, 100.0),
        plankton_growth: values[5].clamp(0.0, 1.0),
        plankton_maintenance: values[6].clamp(0.0, 1.0),
        nutrient_half_saturation: values[7].clamp(0.0001, 100.0),
        plankton_diffusion: values[8].clamp(0.0, 0.9),
        nutrient_diffusion: values[9].clamp(0.0, 0.9),
        speciation_threshold: values[10].clamp(0.001, 10.0),
        spatial_cell: values[11].clamp(0.5, 50.0),
        reproduction_chance: values[12].clamp(0.0, 1.0),
        initial_creatures: integers[0] as usize,
        max_population: (integers[1] as usize).clamp(1, MAX_CREATURES),
        day_length: integers[2].clamp(1, 1_000_000),
        tide_length: integers[3].clamp(1, 1_000_000),
        season_length_days: integers[4].clamp(1, 1_000_000),
    };

    let cols = (config.world_width.round() as usize).max(1);
    let rows = (config.world_height.round() as usize).max(1);
    if cols.saturating_mul(rows) > MAX_GRID_CELLS {
        return Err(SaveError::TooLarge);
    }
    Ok(config)
}

fn put_genome(out: &mut Vec<u8>, g: &Genome) {
    put_f64(out, g.body_size);
    for value in g.colour {
        put_f64(out, value);
    }
    for value in [
        g.speed,
        g.vision_range,
        g.vision_angle,
        g.diet,
        g.benthic,
        g.mutation_rate,
    ] {
        put_f64(out, value);
    }
    put_u32(out, g.brain_weights.len() as u32);
    for &value in &g.brain_weights {
        put_f64(out, value);
    }
}

fn finite(r: &mut Reader<'_>) -> Result<f64, SaveError> {
    let value = r.f64()?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(SaveError::Invalid("non-finite gene"))
    }
}

fn read_genome(r: &mut Reader<'_>) -> Result<Genome, SaveError> {
    let body_size = finite(r)?.clamp(BODY_MIN, BODY_MAX);
    let colour = [
        finite(r)?.clamp(0.0, 1.0),
        finite(r)?.clamp(0.0, 1.0),
        finite(r)?.clamp(0.0, 1.0),
    ];
    let speed = finite(r)?.clamp(SPEED_MIN, SPEED_MAX);
    let vision_range = finite(r)?.clamp(VISION_MIN, VISION_MAX);
    let vision_angle = finite(r)?.clamp(ANGLE_MIN, ANGLE_MAX);
    let diet = finite(r)?.clamp(-1.0, 1.0);
    let benthic = finite(r)?.clamp(0.0, 1.0);
    let mutation_rate = finite(r)?.clamp(MUTATION_MIN, MUTATION_MAX);
    let weight_count = r.u32()? as usize;
    if weight_count != brain::WEIGHT_COUNT {
        return Err(SaveError::Invalid("brain weight count"));
    }
    let mut brain_weights = Vec::with_capacity(weight_count);
    for _ in 0..weight_count {
        let value = r.f64()?;
        if !value.is_finite() {
            return Err(SaveError::Invalid("non-finite brain weight"));
        }
        brain_weights.push(value.clamp(-3.0, 3.0));
    }
    Ok(Genome {
        body_size,
        colour,
        speed,
        vision_range,
        vision_angle,
        diet,
        benthic,
        mutation_rate,
        brain_weights,
    })
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_i64(out: &mut Vec<u8>, value: i64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_f64(out: &mut Vec<u8>, value: f64) {
    out.extend_from_slice(&value.to_bits().to_le_bytes());
}

fn put_string(out: &mut Vec<u8>, value: &str) {
    put_u32(out, value.len() as u32);
    out.extend_from_slice(value.as_bytes());
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], SaveError> {
        let end = self.pos.checked_add(n).ok_or(SaveError::TooLarge)?;
        if end > self.data.len() {
            return Err(SaveError::UnexpectedEof);
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn u32(&mut self) -> Result<u32, SaveError> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
    }

    fn u64(&mut self) -> Result<u64, SaveError> {
        let bytes = self.take(8)?;
        Ok(u64::from_le_bytes(bytes.try_into().unwrap()))
    }

    fn i64(&mut self) -> Result<i64, SaveError> {
        let bytes = self.take(8)?;
        Ok(i64::from_le_bytes(bytes.try_into().unwrap()))
    }

    fn f64(&mut self) -> Result<f64, SaveError> {
        Ok(f64::from_bits(self.u64()?))
    }

    fn string(&mut self) -> Result<String, SaveError> {
        let len = self.u32()? as usize;
        if len > MAX_STRING {
            return Err(SaveError::TooLarge);
        }
        let bytes = self.take(len)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| SaveError::BadUtf8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_preserves_state_exactly() {
        let mut world = World::new(Config::default(), 777);
        for _ in 0..350 {
            world.tick();
        }
        let bytes = save(&world);
        let loaded = load(&bytes).expect("save should load");
        assert_eq!(loaded.tick, world.tick);
        assert_eq!(loaded.state_digest(), world.state_digest());
        assert_eq!(save(&loaded), bytes);
    }

    #[test]
    fn continuation_matches_original() {
        let mut original = World::new(Config::default(), 2026);
        for _ in 0..250 {
            original.tick();
        }
        let bytes = save(&original);

        let mut continued = load(&bytes).unwrap();
        for _ in 0..600 {
            original.tick();
            continued.tick();
        }
        assert_eq!(continued.state_digest(), original.state_digest());
    }

    #[test]
    fn rejects_bad_magic() {
        assert_eq!(load(b"nope").unwrap_err(), SaveError::BadMagic);
    }

    #[test]
    fn rejects_unsupported_version() {
        let mut bytes = save(&World::new(Config::default(), 1));
        bytes[5..9].copy_from_slice(&999u32.to_le_bytes());
        assert_eq!(
            load(&bytes).unwrap_err(),
            SaveError::UnsupportedVersion(999)
        );
    }

    #[test]
    fn rejects_every_truncation() {
        let config = Config {
            world_width: 16.0,
            world_height: 12.0,
            initial_creatures: 12,
            ..Config::default()
        };
        let bytes = save(&World::new(config, 5));
        assert!(load(&bytes).is_ok());
        for cut in 0..bytes.len() {
            assert!(load(&bytes[..cut]).is_err(), "cut at {cut} should fail");
        }
    }

    #[test]
    fn flipped_bytes_never_panic() {
        let config = Config {
            world_width: 16.0,
            world_height: 12.0,
            initial_creatures: 8,
            ..Config::default()
        };
        let bytes = save(&World::new(config, 6));
        let mut rng = Rng::new(1);
        for _ in 0..3_000 {
            let mut bad = bytes.clone();
            let at = rng.range_usize(0, bad.len());
            bad[at] ^= 1 << rng.range_usize(0, 8);
            // Either outcome is fine; what matters is that it returns.
            let _ = load(&bad);
        }
    }

    #[test]
    fn non_finite_fields_are_rejected() {
        let mut world = World::new(Config::default(), 6);
        world.plankton[17] = f64::NAN;
        assert_eq!(
            load(&save(&world)).unwrap_err(),
            SaveError::Invalid("non-finite field")
        );
    }
}
