mod app;
mod cli;
mod report;
mod terminal;

use std::fs;

use tidepool_core::{Config, World};
use tidepool_render::{degrade, render_screen_svg, render_ui, svg, Panel, UiState, View};

pub type AppResult<T> = Result<T, String>;

fn main() {
    if let Err(error) = run() {
        eprintln!("tidepool: {error}");
        std::process::exit(1);
    }
}

fn run() -> AppResult<()> {
    let args = cli::parse()?;
    if args.help {
        cli::print_usage();
        return Ok(());
    }
    if args.version {
        println!("tidepool {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if let Some(render) = &args.render_svg {
        return export_svg(render, &args);
    }
    if args.headless {
        return report::headless(&args);
    }
    app::interactive(args)
}

/// The world the arguments ask for.
pub fn open_world(args: &cli::Args) -> AppResult<World> {
    match &args.load {
        Some(path) => load_world(path),
        None => Ok(World::new(Config::default(), args.seed)),
    }
}

pub fn load_world(path: &str) -> AppResult<World> {
    let data = fs::read(path).map_err(|e| format!("cannot read '{path}': {e}"))?;
    tidepool_core::load(&data).map_err(|e| format!("cannot load '{path}': {e}"))
}

/// Hidden documentation mode: run a world, then export the same frame the
/// terminal would show.
fn export_svg(render: &cli::RenderSvg, args: &cli::Args) -> AppResult<()> {
    let mut world = open_world(args)?;
    world.run_headless(render.days);
    // A whole number of days ends at midnight; stop at a chosen hour instead.
    let day = world.config.day_length.max(1);
    let target = (render.hour * day as f64 / 24.0).round() as u64 % day;
    while world.tick % day != target {
        world.tick();
    }
    let mut state = UiState::default();
    if render.panels {
        state.focus = Panel::Inspector;
    } else {
        state.toggle_all_panels();
    }
    let mut view = View::still(&world);
    if render.panels {
        view.followed = app::interesting_animal(&world);
    }
    let cols = render.width as usize / svg::CELL_W;
    let rows = render.height as usize / svg::CELL_H;
    let mut screen = render_ui(&world, &state, &view, cols, rows);
    if let Some(mode) = args.colour {
        screen = degrade(&screen, mode);
    }
    let text = render_screen_svg(&screen);
    match &render.out {
        Some(path) => {
            fs::write(path, &text).map_err(|e| format!("cannot write '{path}': {e}"))?;
            eprintln!(
                "wrote {path}: {cols}x{rows} cells, day {}, {} animals, {} species, {} bytes",
                world.day(),
                world.alive_count(),
                world.phylogeny.alive_species_count(),
                text.len()
            );
        }
        None => print!("{text}"),
    }
    Ok(())
}
