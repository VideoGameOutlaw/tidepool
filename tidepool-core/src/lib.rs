//! Deterministic tide-pool ecosystem.
//!
//! The crate is split into small modules with no dependencies:
//!
//! * [`rng`]: a PCG generator that can be serialised mid-stream.
//! * [`brain`]: the recurrent controller used by every creature.
//! * [`genome`]: heritable traits, mutation and crossover.
//! * [`creature`]: an organism's state and metabolic costs.
//! * [`terrain`]: sand floor, rocks and kelp generated from the seed.
//! * [`grid`]: a uniform spatial hash for neighbour queries.
//! * [`species`]: speciation by clustering, and the phylogeny.
//! * [`fields`]: tide and light clocks, plankton, detritus and nutrient.
//! * [`world`]: the state, the tick and the matter and energy ledgers.
//! * [`stats`]: headless runs, summary statistics and the state digest.
//! * [`save`]: a versioned binary save format.
//!
//! The simulation is deterministic for a given seed and configuration.

pub mod brain;
pub mod config;
pub mod creature;
mod ecology;
pub mod fields;
mod founders;
pub mod genome;
pub mod grid;
mod names;
pub mod rng;
pub mod save;
pub mod species;
pub mod stats;
pub mod terrain;
pub mod world;

pub use brain::Brain;
pub use config::Config;
pub use creature::Creature;
pub use fields::Environment;
pub use genome::{Genome, Guild};
pub use grid::SpatialHash;
pub use rng::Rng;
pub use save::{load, save, SaveError};
pub use species::{Phylogeny, Species};
pub use stats::{oscillation, HeadlessStats, Oscillation};
pub use terrain::{Anemone, Kelp, Rock, Terrain};
pub use world::{Event, EventKind, World};
