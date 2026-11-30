//! Headless runs and their summaries.

use std::fmt::Display;
use std::time::Instant;

use tidepool_core::{oscillation, Guild, HeadlessStats};

use crate::{cli, open_world, AppResult};

/// Longest predator lag searched for, in days.
const MAX_LAG: usize = 40;

pub fn headless(args: &cli::Args) -> AppResult<()> {
    let start = Instant::now();
    let mut world = open_world(args)?;
    let stats = world.run_headless(args.days);
    if args.json {
        println!("{}", json(&stats));
        return Ok(());
    }
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    println!("seed {}, {} days", stats.seed, stats.days);
    println!(
        "animals        {} now, {:.0} on average, {} to {}",
        stats.final_population, stats.mean_population, stats.min_population, stats.peak_population
    );
    for guild in Guild::ALL {
        println!(
            "{:<14} {:.0} on average",
            format!("{}s", guild.name()),
            mean(&stats.guild(guild))
        );
    }
    println!(
        "species        {} living, {} ever, {} extinct",
        stats.alive_species, stats.total_species, stats.extinctions
    );
    println!(
        "life           {} births, {} kills, {} other deaths, {} arrivals",
        stats.births, stats.kills, stats.deaths, stats.migrants
    );
    println!(
        "ledger error   matter {:.1e}, energy {:.1e} (relative)",
        stats.matter_error, stats.energy_error
    );
    if stats.days > 60 {
        let o = oscillation(&stats.prey(), &stats.guild(Guild::Predator), MAX_LAG);
        println!(
            "oscillation    prey cv {:.2}, predator cv {:.2}, predators trail by {} days (r {:.2})",
            o.prey_cv, o.predator_cv, o.lag, o.correlation
        );
    }
    println!("wall time      {:.1?}", start.elapsed());
    Ok(())
}

fn list<T: Display>(values: impl IntoIterator<Item = T>) -> String {
    let items: Vec<String> = values.into_iter().map(|v| v.to_string()).collect();
    format!("[{}]", items.join(","))
}

fn json(s: &HeadlessStats) -> String {
    let guild = |g: Guild| list(s.guild_history.iter().map(|day| day[g.index()]));
    format!(
        "{{\"seed\":{},\"days\":{},\"final_tick\":{},\"final_population\":{},\
         \"peak_population\":{},\"min_population\":{},\"mean_population\":{:.3},\
         \"alive_species\":{},\"total_species\":{},\"extinctions\":{},\"births\":{},\
         \"deaths\":{},\"kills\":{},\"migrants\":{},\"matter_error\":{:e},\
         \"energy_error\":{:e},\"population_history\":{},\"species_history\":{},\
         \"grazers\":{},\"scavengers\":{},\"omnivores\":{},\"predators\":{}}}",
        s.seed,
        s.days,
        s.final_tick,
        s.final_population,
        s.peak_population,
        s.min_population,
        s.mean_population,
        s.alive_species,
        s.total_species,
        s.extinctions,
        s.births,
        s.deaths,
        s.kills,
        s.migrants,
        s.matter_error,
        s.energy_error,
        list(&s.population_history),
        list(&s.species_history),
        guild(Guild::Grazer),
        guild(Guild::Scavenger),
        guild(Guild::Omnivore),
        guild(Guild::Predator),
    )
}
