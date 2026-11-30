//! Population survey over several seeds, run in parallel.
//!
//! Usage: `cargo run --release -p tidepool-core --example survey -- [days] [seed...]`

use tidepool_core::{oscillation, Config, Guild, World};

fn spread(v: &[f64]) -> String {
    let mean = v.iter().sum::<f64>() / v.len().max(1) as f64;
    let min = v.iter().copied().fold(f64::MAX, f64::min);
    let max = v.iter().copied().fold(0.0, f64::max);
    format!("{mean:.0} ({min:.0}-{max:.0})")
}

fn main() {
    let args: Vec<u64> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let days = args.first().copied().unwrap_or(300);
    let seeds: Vec<u64> = if args.len() > 1 {
        args[1..].to_vec()
    } else {
        vec![1, 2, 3, 4, 7, 11, 42, 2026]
    };
    println!("| seed | animals | grazers | scavengers | omnivores | predators | species alive | ever | kills | arrivals | predator lag, r | matter error | energy error |");
    println!("| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |");
    // Four worlds at a time.
    for batch in seeds.chunks(4) {
        let runs: Vec<_> = batch
            .iter()
            .map(|&seed| std::thread::spawn(move || row(seed, days)))
            .collect();
        for run in runs {
            println!("{}", run.join().expect("survey thread"));
        }
    }
}

fn row(seed: u64, days: u64) -> String {
    let mut world = World::new(Config::default(), seed);
    let stats = world.run_headless(days);
    let all: Vec<f64> = stats.population_history.iter().map(|&v| v as f64).collect();
    // The first 30 days are the founders settling in.
    let settle = 30.min(stats.prey().len() / 4);
    let o = oscillation(
        &stats.prey()[settle..],
        &stats.guild(Guild::Predator)[settle..],
        40,
    );
    let guilds: Vec<String> = Guild::ALL
        .iter()
        .map(|&g| spread(&stats.guild(g)))
        .collect();
    format!(
        "| {seed} | {} | {} | {} | {} | {} | {} | {}, {:.2} | {:.0e} | {:.0e} |",
        spread(&all),
        guilds.join(" | "),
        stats.alive_species,
        stats.total_species,
        stats.kills,
        stats.migrants,
        o.lag,
        o.correlation,
        stats.matter_error,
        stats.energy_error,
    )
}
