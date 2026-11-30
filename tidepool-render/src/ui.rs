//! Screen composition: pool, panels, status line, overlays and help.

use tidepool_core::World;

use crate::colour::Palette;
use crate::inspector;
use crate::panels;
use crate::pool::{paint_pool, View};
use crate::screen::{Rect, Screen};
use crate::tree;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Population,
    Phylogeny,
    Inspector,
    Events,
}

impl Panel {
    pub const ALL: [Panel; 4] = [
        Panel::Population,
        Panel::Phylogeny,
        Panel::Inspector,
        Panel::Events,
    ];

    pub fn next(self) -> Self {
        match self {
            Self::Population => Self::Phylogeny,
            Self::Phylogeny => Self::Inspector,
            Self::Inspector => Self::Events,
            Self::Events => Self::Population,
        }
    }
}

#[derive(Clone, Debug)]
pub struct UiState {
    pub show_population: bool,
    pub show_phylogeny: bool,
    pub show_inspector: bool,
    pub show_events: bool,
    pub focus: Panel,
    pub show_help: bool,
    pub show_tide: bool,
    pub paused: bool,
    /// Multiple of the normal pace.
    pub speed: u64,
    pub fps: Option<f64>,
    pub message: Option<String>,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            show_population: true,
            show_phylogeny: true,
            show_inspector: true,
            show_events: true,
            focus: Panel::Population,
            show_help: false,
            show_tide: false,
            paused: false,
            speed: 1,
            fps: None,
            message: None,
        }
    }
}

impl UiState {
    pub fn panel_visible(&self, panel: Panel) -> bool {
        match panel {
            Panel::Population => self.show_population,
            Panel::Phylogeny => self.show_phylogeny,
            Panel::Inspector => self.show_inspector,
            Panel::Events => self.show_events,
        }
    }

    pub fn toggle_panel(&mut self, panel: Panel) {
        let value = match panel {
            Panel::Population => &mut self.show_population,
            Panel::Phylogeny => &mut self.show_phylogeny,
            Panel::Inspector => &mut self.show_inspector,
            Panel::Events => &mut self.show_events,
        };
        *value = !*value;
        self.focus = panel;
    }

    pub fn any_panel_visible(&self) -> bool {
        Panel::ALL.iter().any(|p| self.panel_visible(*p))
    }

    pub fn visible_panels(&self) -> Vec<Panel> {
        Panel::ALL
            .iter()
            .copied()
            .filter(|p| self.panel_visible(*p))
            .collect()
    }

    pub fn toggle_all_panels(&mut self) {
        let show = !self.any_panel_visible();
        self.show_population = show;
        self.show_phylogeny = show;
        self.show_inspector = show;
        self.show_events = show;
    }
}

/// The narrowest screen that gets a sidebar; smaller ones get a drawer.
pub const SIDEBAR_MIN_COLS: usize = 110;
const MIN_COLS: usize = 24;
const MIN_ROWS: usize = 8;

pub fn render_ui(world: &World, state: &UiState, view: &View, cols: usize, rows: usize) -> Screen {
    let mut screen = Screen::new(cols, rows);
    screen.clear(Palette::text(), Palette::panel_bg());
    if cols < MIN_COLS || rows < MIN_ROWS {
        let text = format!("Tidepool needs {MIN_COLS}x{MIN_ROWS}");
        screen.put_str_clipped(0, 0, cols, &text, Palette::accent(), None);
        return screen;
    }

    let body = Rect::new(0, 0, cols, rows - 1);
    let visible: Vec<Panel> = Panel::ALL
        .into_iter()
        .filter(|p| state.panel_visible(*p))
        .collect();
    let focus = if state.panel_visible(state.focus) {
        Some(state.focus)
    } else {
        visible.first().copied()
    };

    let mut pool = body;
    match focus {
        Some(focus) if cols >= SIDEBAR_MIN_COLS && body.h >= 20 => {
            let width = (cols / 3).clamp(42, 58);
            pool.w = cols - width;
            let side = Rect::new(pool.w, 0, width, body.h);
            for (panel, rect) in stack_panels(side, &visible) {
                draw_panel(&mut screen, rect, world, view, panel, panel == focus);
            }
        }
        Some(focus) => {
            let height = (body.h * 2 / 5).clamp(5, 16).min(body.h - 2);
            pool.h = body.h - height;
            let drawer = Rect::new(0, pool.h, cols, height);
            draw_panel(&mut screen, drawer, world, view, focus, true);
        }
        None => {}
    }
    paint_pool(&mut screen, pool, world, view);
    if state.show_tide {
        draw_tide(&mut screen, pool, world, view);
    }
    draw_status(&mut screen, state, world, view, rows - 1);
    if state.show_help {
        draw_help(&mut screen);
    }
    screen
}

/// Share a column between panels in proportion to what each can use.
fn stack_panels(rect: Rect, panels: &[Panel]) -> Vec<(Panel, Rect)> {
    let share = |panel: Panel| match panel {
        Panel::Population => 14,
        Panel::Phylogeny => 13,
        Panel::Inspector => 16,
        Panel::Events => 9,
    };
    let total: usize = panels.iter().map(|p| share(*p)).sum();
    let mut out = Vec::new();
    let (mut y, mut used) = (rect.y, 0);
    for &panel in panels {
        used += share(panel);
        let end = rect.y + rect.h * used / total;
        out.push((panel, Rect::new(rect.x, y, rect.w, end - y)));
        y = end;
    }
    out
}

fn draw_panel(
    screen: &mut Screen,
    rect: Rect,
    world: &World,
    view: &View,
    panel: Panel,
    focus: bool,
) {
    match panel {
        Panel::Population => panels::draw_population(screen, rect, world, focus),
        Panel::Phylogeny => tree::draw(screen, rect, world, focus),
        Panel::Inspector => inspector::draw(screen, rect, world, view.followed, focus),
        Panel::Events => panels::draw_events(screen, rect, world, focus),
    }
}

/// Hours and minutes of the simulated day.
fn clock_time(view: &View) -> String {
    let minutes = (view.environment.time_of_day * 24.0 * 60.0) as u32;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// Season names follow the phase of the year: light peaks in summer.
pub fn season_name(world: &World) -> &'static str {
    let year = world.config.day_length.max(1) * world.config.season_length_days.max(1);
    let phase = (world.tick % year) as f64 / year as f64;
    ["spring", "summer", "autumn", "winter"][((phase + 0.125) * 4.0) as usize % 4]
}

fn draw_tide(screen: &mut Screen, pool: Rect, world: &World, view: &View) {
    let (w, h) = (27, 7);
    if pool.w < w + 4 || pool.h < h + 2 {
        return;
    }
    let rect = Rect::new(pool.right() - w - 2, pool.y + 1, w, h);
    let Some((inner, bg)) = panels::frame(screen, rect, "tide and season", false) else {
        return;
    };
    let env = view.environment;
    let rows = [
        ("tide", env.water_level, Palette::surface()),
        ("light", env.light, Palette::dusk()),
        ("warmth", env.season, Palette::good()),
    ];
    for (i, (label, value, ink)) in rows.into_iter().enumerate() {
        let y = inner.y + i;
        screen.put_str(inner.x, y, label, Palette::muted(), Some(bg));
        screen.put_str(inner.x + 7, y, &panels::bar(value, 11), ink, Some(bg));
        let percent = format!("{:>4.0}%", value * 100.0);
        screen.put_str(inner.x + 18, y, &percent, Palette::text(), Some(bg));
    }
    let ahead = tidepool_core::Environment::at(&world.config, world.tick as f64 + 1.0);
    let flow = if ahead.water_level > env.water_level {
        "rising ↑"
    } else {
        "falling ↓"
    };
    let text = format!("{} in {}, {flow}", clock_time(view), season_name(world));
    screen.put_str_clipped(
        inner.x,
        inner.y + 4,
        inner.w,
        &text,
        Palette::text(),
        Some(bg),
    );
}

fn draw_status(screen: &mut Screen, state: &UiState, world: &World, view: &View, y: usize) {
    let bg = Palette::panel_bg();
    let width = screen.width;
    screen.fill_rect(Rect::new(0, y, width, 1), ' ', Palette::muted(), bg);
    let pace = if state.paused {
        "paused".to_string()
    } else {
        format!("×{}", state.speed)
    };
    screen.put_str(1, y, "TIDEPOOL", Palette::accent(), Some(bg));
    let left = format!(
        "day {} {}  {}  {} animals  {} species",
        world.day(),
        clock_time(view),
        pace,
        world.alive_count(),
        world.phylogeny.alive_species_count(),
    );
    screen.put_str_clipped(
        11,
        y,
        width.saturating_sub(12),
        &left,
        Palette::text(),
        Some(bg),
    );

    let mut right = state.fps.map_or(String::new(), |f| format!("{f:.0} fps  "));
    let ink = match &state.message {
        Some(message) => {
            right.push_str(message);
            Palette::accent()
        }
        None => {
            let full = "space pause  n follow  tab panels  ? help  q quit";
            let used = 11 + left.chars().count() + right.chars().count() + 3;
            right.push_str(if used + full.len() <= width {
                full
            } else {
                "? help"
            });
            Palette::muted()
        }
    };
    let used = 11 + left.chars().count() + 2;
    let room = width.saturating_sub(used + 1);
    let right = panels::truncate(&right, room);
    let x = width.saturating_sub(right.chars().count() + 1);
    screen.put_str(x, y, &right, ink, Some(bg));
}

/// Every key and what it does; the README and `--help` list the same.
pub const KEYS: [(&str, &str); 14] = [
    ("space", "pause or resume"),
    ("+ -", "faster or slower"),
    ("n N", "follow the next or previous animal"),
    ("1 2 3 4", "populations, phylogeny, inspector, events"),
    ("tab", "focus the next panel"),
    ("p", "show or hide all panels"),
    ("t", "tide and season readout"),
    ("f", "sprinkle nutrients"),
    ("d", "drop in a predator"),
    ("s l", "save or load tidepool.tpool"),
    ("x", "write the frame as SVG and ANSI"),
    ("r", "repaint the screen"),
    ("? h", "this help"),
    ("q esc", "quit"),
];

fn draw_help(screen: &mut Screen) {
    let width = 58.min(screen.width.saturating_sub(2));
    let height = (KEYS.len() + 4).min(screen.height.saturating_sub(1));
    let rect = Rect::new(
        (screen.width - width) / 2,
        (screen.height - height) / 2,
        width,
        height,
    );
    let Some((inner, bg)) = panels::frame(screen, rect, "keys", true) else {
        return;
    };
    let first = inner.y + usize::from(inner.h > KEYS.len());
    for (i, (key, text)) in KEYS.iter().enumerate() {
        let y = first + i;
        if y >= inner.bottom() {
            break;
        }
        screen.put_str(inner.x, y, key, Palette::accent(), Some(bg));
        let x = inner.x + 10;
        let room = inner.right().saturating_sub(x);
        screen.put_str_clipped(x, y, room, text, Palette::text(), Some(bg));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tidepool_core::{Config, World};

    fn text(screen: &Screen) -> String {
        screen.cells.iter().map(|c| c.ch).collect()
    }

    fn world() -> World {
        let mut world = World::new(Config::default(), 1);
        for _ in 0..120 {
            world.tick();
        }
        world
    }

    #[test]
    fn every_size_draws_a_pool_and_a_status_line() {
        let world = world();
        let mut view = View::still(&world);
        view.followed = Some(world.creatures[0].id);
        let all_on = UiState {
            show_tide: true,
            show_help: true,
            ..UiState::default()
        };
        for (w, h) in [
            (1, 1),
            (23, 7),
            (24, 8),
            (40, 12),
            (80, 24),
            (109, 19),
            (110, 20),
            (120, 30),
            (160, 48),
            (220, 60),
        ] {
            for state in [UiState::default(), all_on.clone()] {
                let screen = render_ui(&world, &state, &view, w, h);
                assert_eq!(screen.cells.len(), w * h);
                if w >= 24 && h >= 8 {
                    let last: String = screen.cells[(h - 1) * w..].iter().map(|c| c.ch).collect();
                    assert!(last.contains("TIDEPOOL"), "{w}x{h}");
                }
            }
        }
    }

    #[test]
    fn toggles_show_exactly_their_panel() {
        let world = world();
        let view = View::still(&world);
        let titles = ["populations", "phylogeny", "inspector", "events"];
        for (panel, title) in Panel::ALL.into_iter().zip(titles) {
            let mut state = UiState::default();
            let shown = |s: &UiState| text(&render_ui(&world, s, &view, 160, 48));
            assert!(shown(&state).contains(title));
            state.toggle_panel(panel);
            assert!(!shown(&state).contains(title), "{title} still shown");
            assert_eq!(
                titles
                    .iter()
                    .filter(|t| shown(&state).contains(**t))
                    .count(),
                3
            );
        }
    }

    #[test]
    fn hiding_all_panels_round_trips() {
        let mut state = UiState {
            show_events: false,
            ..UiState::default()
        };
        state.toggle_all_panels();
        assert!(!state.any_panel_visible());
        state.toggle_all_panels();
        assert!(Panel::ALL.into_iter().all(|p| state.panel_visible(p)));
    }

    #[test]
    fn panels_fill_the_sidebar_without_overlap() {
        let rect = Rect::new(10, 0, 40, 47);
        let layout = stack_panels(rect, &Panel::ALL);
        let mut y = 0;
        for (_, r) in &layout {
            assert_eq!(r.y, y);
            y = r.bottom();
        }
        assert_eq!(y, rect.bottom());
    }

    #[test]
    fn help_lists_every_key() {
        let world = world();
        let state = UiState {
            show_help: true,
            ..UiState::default()
        };
        let shown = text(&render_ui(&world, &state, &View::still(&world), 100, 30));
        for (key, what) in KEYS {
            assert!(shown.contains(key) && shown.contains(what), "{key}");
        }
    }
}
