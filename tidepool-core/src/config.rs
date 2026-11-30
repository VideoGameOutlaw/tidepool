//! Tunable constants of one world.

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub world_width: f64,
    pub world_height: f64,
    pub initial_creatures: usize,
    pub initial_plankton: f64,
    pub initial_nutrient: f64,
    pub plankton_capacity: f64,
    /// Maximum specific growth per tick at full light and nutrient.
    pub plankton_growth: f64,
    /// Plankton shed as detritus per tick.
    pub plankton_maintenance: f64,
    pub nutrient_half_saturation: f64,
    pub plankton_diffusion: f64,
    pub nutrient_diffusion: f64,
    /// Minimum distance in trait space between two species' centres.
    pub speciation_threshold: f64,
    pub spatial_cell: f64,
    pub max_population: usize,
    /// Chance per tick that a fed, mature animal breeds.
    pub reproduction_chance: f64,
    pub day_length: u64,
    pub tide_length: u64,
    pub season_length_days: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            world_width: 96.0,
            world_height: 48.0,
            initial_creatures: 130,
            initial_plankton: 0.32,
            initial_nutrient: 0.60,
            plankton_capacity: 1.0,
            plankton_growth: 0.070,
            plankton_maintenance: 0.0040,
            nutrient_half_saturation: 0.16,
            plankton_diffusion: 0.16,
            nutrient_diffusion: 0.50,
            speciation_threshold: 0.20,
            spatial_cell: 4.0,
            max_population: 1_200,
            reproduction_chance: 0.018,
            day_length: 100,
            tide_length: 50,
            season_length_days: 120,
        }
    }
}
