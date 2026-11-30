//! One run as text: the daily food web, then every species that ever lived.
//!
//! Usage: `cargo run --release -p tidepool-core --example history -- [seed] [days]`

use tidepool_core::{Config, World};

fn main() {
    let args: Vec<u64> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let seed = args.first().copied().unwrap_or(2026);
    let days = args.get(1).copied().unwrap_or(300);
    let mut world = World::new(Config::default(), seed);
    println!("day grazers scavengers omnivores predators plankton detritus nutrient species");
    for _ in 0..days / 5 {
        world.run_headless(5);
        let [g, s, o, p] = world.guild_counts();
        println!(
            "{:>3} {g:>7} {s:>10} {o:>9} {p:>9} {:>8.0} {:>8.0} {:>8.0} {:>7}",
            world.day(),
            world.total_plankton(),
            world.total_detritus(),
            world.total_nutrient(),
            world.phylogeny.alive_species_count(),
        );
    }
    let day = world.config.day_length;
    for s in world.phylogeny.species_list() {
        let g = &s.exemplar;
        println!(
            "{:<22} {:<10} parent {:<4} day {:>3} to {:<5} peak {:>3} now {:>3}  mass {:.2} speed {:.2} diet {:+.2} benthic {:.2}",
            s.name,
            g.guild().name(),
            s.parent.map_or("-".into(), |p| p.to_string()),
            s.birth_tick / day,
            s.death_tick.map_or("now".into(), |t| (t / day).to_string()),
            s.peak_population,
            s.population,
            g.body_size,
            g.speed,
            g.diet,
            g.benthic,
        );
    }
    for e in world.events.iter().rev().take(12) {
        println!("day {:>3}  {}", e.tick / day, e.message);
    }
}
