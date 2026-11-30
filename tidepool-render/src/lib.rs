//! Terminal rendering for Tidepool.
//!
//! Everything draws into a [`Screen`] of coloured cells.  [`DiffRenderer`]
//! turns successive screens into ANSI output, and [`render_screen_svg`] exports
//! one as vector shapes.

pub mod backdrop;
pub mod braille;
pub mod canvas;
pub mod colour;
pub mod diff;
pub mod fauna;
pub mod flora;
pub mod inspector;
pub mod noise;
pub mod panels;
pub mod pool;
pub mod screen;
pub mod strokefont;
pub mod svg;
pub mod tree;
pub mod ui;

pub use colour::{ColourMode, Palette, Rgb};
pub use diff::{degrade, screen_to_ansi, DiffRenderer};
pub use fauna::Pose;
pub use pool::{paint_pool, Poses, View};
pub use screen::{Cell, Rect, Screen};
pub use svg::render_screen_svg;
pub use ui::{render_ui, Panel, UiState};
