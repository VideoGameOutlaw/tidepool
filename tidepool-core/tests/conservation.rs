//! Long-run invariants of the whole simulation.

use tidepool_core::{load, save, Config, EventKind, Guild, World};

/// A pool a quarter of the default size, so that long runs stay quick.
fn compact() -> Config {
    Config {
        world_width: 48.0,
        world_height: 24.0,
        initial_creatures: 40,
        day_length: 50,
        tide_length: 25,
        season_length_days: 30,
        ..Config::default()
    }
}

#[test]
fn matter_and_energy_close_over_ten_thousand_ticks() {
    let mut world = World::new(compact(), 2026);
    let mut worst: (f64, f64) = (0.0, 0.0);
    for tick in 0..10_000 {
        // Outside input must be booked, not just tolerated.
        match tick % 2_500 {
            700 => world.sprinkle_nutrients(12.0),
            1_900 => world.drop_predator(),
            _ => {}
        }
        world.tick();
        if tick % 100 == 0 {
            worst.0 = worst.0.max(world.relative_matter_error());
            worst.1 = worst.1.max(world.relative_energy_error());
        }
    }
    assert!(world.births > 100 && world.kills > 10, "nothing happened");
    assert!(world.solar_in > world.initial_matter, "no real turnover");
    // The requirement is 1e-6; rounding alone should stay far below it.
    assert!(worst.0 < 1e-11, "matter drifted by {}", worst.0);
    assert!(worst.1 < 1e-11, "energy drifted by {}", worst.1);
}

#[test]
fn no_store_ever_goes_negative() {
    let mut world = World::new(compact(), 5);
    for _ in 0..1_500 {
        world.tick();
        let fields = world
            .plankton
            .iter()
            .chain(&world.detritus)
            .chain(&world.nutrient);
        assert!(fields.copied().all(|v| v >= 0.0 && v.is_finite()));
        assert!(world.creatures.iter().all(|c| c.energy >= 0.0));
    }
}

#[test]
fn equal_seeds_give_equal_worlds() {
    let mut a = World::new(compact(), 123_456);
    let mut b = World::new(compact(), 123_456);
    for _ in 0..2_000 {
        a.tick();
        b.tick();
    }
    assert_eq!(a.state_digest(), b.state_digest());
}

#[test]
fn a_loaded_world_has_the_same_future() {
    let mut original = World::new(compact(), 99);
    for _ in 0..700 {
        original.tick();
    }
    let mut loaded = load(&save(&original)).expect("round trip");
    assert_eq!(loaded.state_digest(), original.state_digest());
    for _ in 0..900 {
        original.tick();
        loaded.tick();
    }
    assert_eq!(loaded.state_digest(), original.state_digest());
}

#[test]
fn with_no_light_the_pool_runs_down_to_nutrient() {
    // Without photosynthesis every form of energy must decay to heat while
    // the matter is kept.
    let mut world = World::new(
        Config {
            plankton_growth: 0.0,
            ..compact()
        },
        3,
    );
    let start = world.stored_energy();
    for _ in 0..4_000 {
        world.tick();
    }
    assert_eq!(world.solar_in, 0.0);
    let arrivals = world.injected_energy;
    assert!(world.stored_energy() < 0.05 * start + arrivals);
    assert!(world.relative_matter_error() < 1e-11);
}

#[test]
fn a_pool_without_animals_stays_without_animals() {
    let mut world = World::new(
        Config {
            initial_creatures: 0,
            ..compact()
        },
        1,
    );
    for _ in 0..1_200 {
        world.tick();
    }
    assert_eq!(world.alive_count(), 0);
    assert!(world.total_plankton() > 0.0);
    assert_eq!(world.phylogeny.species_count(), 0);
}

#[test]
fn the_default_pool_feeds_three_trophic_levels() {
    let mut world = World::new(Config::default(), 7);
    for _ in 0..1_500 {
        world.tick();
    }
    for guild in [Guild::Grazer, Guild::Scavenger, Guild::Predator] {
        assert!(world.guild_count(guild) > 0, "no {}s", guild.name());
    }
    assert!(world.kills > 0);
}

#[test]
fn extinctions_agree_with_the_event_log() {
    let mut world = World::new(compact(), 7);
    for _ in 0..4_000 {
        world.tick();
    }
    for s in world.phylogeny.species_list() {
        assert_eq!(s.is_alive(), s.population > 0, "{}", s.name);
        let logged = world
            .events
            .iter()
            .any(|e| e.kind == EventKind::Extinction && e.message.starts_with(&s.name));
        assert!(s.is_alive() || logged, "{} vanished silently", s.name);
        // A daughter can only branch while its mother lives.
        if let Some(p) = s.parent.and_then(|id| world.phylogeny.get(id)) {
            assert!(p.birth_tick <= s.birth_tick);
        }
    }
}
