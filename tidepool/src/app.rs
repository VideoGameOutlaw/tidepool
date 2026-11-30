//! The interactive application: event loop, timing and key handling.

use std::fs;
use std::io::{self, IsTerminal, Write};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::terminal::size;

use tidepool_core::{Environment, Guild, World};
use tidepool_render::ui::SIDEBAR_MIN_COLS;
use tidepool_render::{
    render_screen_svg, render_ui, screen_to_ansi, ColourMode, DiffRenderer, Panel, Pose, Poses,
    Screen, UiState, View,
};

use crate::terminal::TerminalGuard;
use crate::{cli, load_world, open_world, AppResult};

const FRAME: Duration = Duration::from_millis(50);
/// Simulation ticks per second at normal speed.
const PACE: f64 = 4.0;
const MAX_SPEED: u64 = 64;
/// Simulation work allowed per frame, so that keys stay responsive.
const BUDGET: Duration = Duration::from_millis(60);
const MESSAGE_TIME: Duration = Duration::from_secs(4);
const DEFAULT_SAVE: &str = "tidepool.tpool";

struct App {
    world: World,
    ui: UiState,
    previous: Poses,
    /// Fraction of a tick owed to the simulation.
    owed: f64,
    clock: f64,
    followed: Option<u64>,
    message: Option<(String, Instant)>,
    save_path: String,
    colour: ColourMode,
    quit: bool,
    repaint: bool,
}

pub fn interactive(args: cli::Args) -> AppResult<()> {
    if !io::stdout().is_terminal() || !io::stdin().is_terminal() {
        return Err("interactive mode needs a terminal; try --headless".to_string());
    }
    let mut args = args;
    if args.screensaver && args.load.is_none() && !args.seed_given {
        args.seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(1, |d| d.as_secs());
    }
    let world = open_world(&args)?;
    let (cols, rows) = size().map_err(|e| e.to_string())?;
    let mut ui = UiState::default();
    if args.screensaver || usize::from(cols) < SIDEBAR_MIN_COLS {
        ui.toggle_all_panels();
    }
    let colour = args.colour.unwrap_or_else(ColourMode::detect);
    let mut app = App {
        followed: if args.screensaver {
            None
        } else {
            interesting_animal(&world)
        },
        world,
        ui,
        previous: Poses::new(),
        owed: 0.0,
        clock: 0.0,
        message: None,
        save_path: args.load.clone().unwrap_or_else(|| DEFAULT_SAVE.into()),
        colour,
        quit: false,
        repaint: false,
    };

    let _guard = TerminalGuard::enter()?;
    app.run(&args, usize::from(cols), usize::from(rows))
}

/// A good animal to start following: the best fed living hunter.
pub fn interesting_animal(world: &World) -> Option<u64> {
    world
        .creatures
        .iter()
        .max_by(|a, b| {
            let rank = |c: &tidepool_core::Creature| {
                (c.genome.guild() == Guild::Predator, c.energy_fraction())
            };
            let (ap, ae) = rank(a);
            let (bp, be) = rank(b);
            ap.cmp(&bp).then(ae.total_cmp(&be)).then(b.id.cmp(&a.id))
        })
        .map(|c| c.id)
}

impl App {
    fn run(&mut self, args: &cli::Args, mut cols: usize, mut rows: usize) -> AppResult<()> {
        let mut renderer = DiffRenderer::new(self.colour);
        let mut stdout = io::stdout();
        let mut last = Instant::now();
        let mut fps_mark = (Instant::now(), 0u32);
        loop {
            let deadline = last + FRAME;
            // Input is handled as it arrives; the wait doubles as frame timing.
            loop {
                let wait = deadline.saturating_duration_since(Instant::now());
                if !event::poll(wait).map_err(|e| e.to_string())? {
                    break;
                }
                match event::read().map_err(|e| e.to_string())? {
                    Event::Key(key) if key.kind != KeyEventKind::Release => {
                        if args.screensaver {
                            return Ok(());
                        }
                        self.key(key, cols, rows);
                    }
                    Event::Resize(c, r) => {
                        (cols, rows) = (usize::from(c), usize::from(r));
                        self.repaint = true;
                    }
                    _ => {}
                }
                if self.quit {
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    break;
                }
            }
            let now = Instant::now();
            let elapsed = (now - last).as_secs_f64().min(0.25);
            last = now;

            self.advance(elapsed);
            if args.panic_test && self.clock > 0.2 {
                panic!("tidepool panic recovery test");
            }

            if args.show_fps {
                fps_mark.1 += 1;
                let span = fps_mark.0.elapsed().as_secs_f64();
                if span >= 1.0 {
                    self.ui.fps = Some(f64::from(fps_mark.1) / span);
                    fps_mark = (Instant::now(), 0);
                }
            }
            if self.repaint {
                renderer.invalidate();
                self.repaint = false;
            }
            let output = renderer.render(&self.frame(cols, rows));
            stdout
                .write_all(output.as_bytes())
                .and_then(|()| stdout.flush())
                .map_err(|e| e.to_string())?;
        }
    }

    fn advance(&mut self, elapsed: f64) {
        if self
            .message
            .as_ref()
            .is_some_and(|m| m.1.elapsed() > MESSAGE_TIME)
        {
            self.message = None;
        }
        if !self.ui.paused {
            self.clock += elapsed;
            self.owed += elapsed * PACE * self.ui.speed as f64;
            let start = Instant::now();
            while self.owed >= 1.0 {
                self.previous = self
                    .world
                    .creatures
                    .iter()
                    .map(|c| (c.id, Pose::of(c)))
                    .collect();
                self.world.tick();
                self.owed -= 1.0;
                if start.elapsed() > BUDGET {
                    self.owed = self.owed.fract();
                    break;
                }
            }
        }
        self.keep_following();
    }

    /// If the followed animal has died, move on to its nearest relative.
    fn keep_following(&mut self) {
        let Some(id) = self.followed else { return };
        let alive = |id: u64| self.world.creatures.iter().any(|c| c.id == id);
        if !alive(id) {
            self.followed = interesting_animal(&self.world);
            self.say(match self.followed {
                Some(next) => format!("#{id} died, now following #{next}"),
                None => format!("#{id} died, the pool is empty"),
            });
        }
    }

    fn frame(&self, cols: usize, rows: usize) -> Screen {
        let t = self.owed.min(1.0);
        let view = View {
            environment: Environment::at(
                &self.world.config,
                (self.world.tick as f64 - 1.0 + t).max(0.0),
            ),
            clock: self.clock,
            previous: Some((&self.previous, t)),
            followed: self.followed.filter(|_| self.ui.show_inspector),
        };
        let mut ui = self.ui.clone();
        ui.message = self.message.as_ref().map(|m| m.0.clone());
        render_ui(&self.world, &ui, &view, cols, rows)
    }

    fn say(&mut self, text: String) {
        self.message = Some((text, Instant::now()));
    }

    fn key(&mut self, key: KeyEvent, cols: usize, rows: usize) {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('c') => self.quit = true,
                KeyCode::Char('l') => self.repaint = true,
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Esc if self.ui.show_help => self.ui.show_help = false,
            KeyCode::Esc => self.quit = true,
            KeyCode::Char(' ') => {
                self.ui.paused = !self.ui.paused;
            }
            KeyCode::Char('+' | '=') => self.ui.speed = (self.ui.speed * 2).min(MAX_SPEED),
            KeyCode::Char('-' | '_') => self.ui.speed = (self.ui.speed / 2).max(1),
            KeyCode::Char('n') => self.follow(1),
            KeyCode::Char('N') => self.follow(-1),
            KeyCode::Char('1') => self.ui.toggle_panel(Panel::Population),
            KeyCode::Char('2') => self.ui.toggle_panel(Panel::Phylogeny),
            KeyCode::Char('3') => self.ui.toggle_panel(Panel::Inspector),
            KeyCode::Char('4') => self.ui.toggle_panel(Panel::Events),
            KeyCode::Char('p') => self.ui.toggle_all_panels(),
            KeyCode::Tab => {
                self.ui.focus = self.ui.focus.next();
                if !self.ui.panel_visible(self.ui.focus) {
                    self.ui.toggle_panel(self.ui.focus);
                }
            }
            KeyCode::Char('t') => self.ui.show_tide = !self.ui.show_tide,
            KeyCode::Char('?' | 'h') => self.ui.show_help = !self.ui.show_help,
            KeyCode::Char('r') => self.repaint = true,
            KeyCode::Char('f') => {
                self.world.sprinkle_nutrients(60.0);
                self.say("60 units of nutrient sprinkled in".into());
            }
            KeyCode::Char('d') => {
                self.world.drop_predator();
                self.say("a predator was dropped in".into());
            }
            KeyCode::Char('s') => {
                let result = fs::write(&self.save_path, tidepool_core::save(&self.world));
                self.say(match result {
                    Ok(()) => format!("saved to {}", self.save_path),
                    Err(e) => format!("cannot save: {e}"),
                });
            }
            KeyCode::Char('l') => match load_world(&self.save_path) {
                Ok(world) => {
                    self.world = world;
                    self.previous.clear();
                    self.owed = 0.0;
                    self.followed = interesting_animal(&self.world);
                    self.say(format!("loaded {}", self.save_path));
                }
                Err(error) => self.say(error),
            },
            KeyCode::Char('x') => {
                let screen = self.frame(cols, rows);
                let result = self.screenshot(&screen);
                self.say(result.unwrap_or_else(|e| format!("cannot write: {e}")));
            }
            _ => {}
        }
    }

    fn follow(&mut self, step: isize) {
        let n = self.world.creatures.len();
        if n == 0 {
            return;
        }
        let at = self
            .followed
            .and_then(|id| self.world.creatures.iter().position(|c| c.id == id));
        let next = match at {
            Some(i) => (i as isize + step).rem_euclid(n as isize) as usize,
            None => 0,
        };
        self.followed = Some(self.world.creatures[next].id);
        if !self.ui.show_inspector {
            self.ui.toggle_panel(Panel::Inspector);
        }
        self.ui.focus = Panel::Inspector;
    }

    fn screenshot(&self, screen: &Screen) -> io::Result<String> {
        let stem = format!("tidepool-seed{}-tick{}", self.world.seed, self.world.tick);
        fs::write(format!("{stem}.svg"), render_screen_svg(screen))?;
        fs::write(format!("{stem}.ansi"), screen_to_ansi(screen, self.colour))?;
        Ok(format!("wrote {stem}.svg and .ansi"))
    }
}
