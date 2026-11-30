//! Terminal output: colour degradation and the double-buffered diff renderer.

use crate::colour::{bg_esc, fg_esc, ColourMode, Rgb, ANSI16, RESET};
use crate::noise::bayer;
use crate::screen::{Cell, Screen};

/// Begin and end a synchronised update, so a frame appears at once.
/// Terminals that do not know the mode ignore it.
const SYNC_BEGIN: &str = "\x1b[?2026h";
const SYNC_END: &str = "\x1b[?2026l";
/// Rewriting this many unchanged cells costs about as much as a cursor move.
const GAP: usize = 4;

/// Reduce a screen to what a colour mode can show.  Backgrounds are dithered so
/// that gradients survive small palettes; text colours are only snapped.
pub fn degrade(screen: &Screen, mode: ColourMode) -> Screen {
    if mode == ColourMode::TrueColour {
        return screen.clone();
    }
    let mut out = screen.clone();
    for y in 0..screen.height {
        for x in 0..screen.width {
            let cell = &mut out.cells[y * screen.width + x];
            *cell = match mode {
                ColourMode::NoColour => monochrome(*cell),
                _ => reduced(*cell, x, y, mode),
            };
        }
    }
    out
}

fn reduced(cell: Cell, x: usize, y: usize, mode: ColourMode) -> Cell {
    let snap = |c: Rgb| match mode {
        ColourMode::Colour256 => Rgb::from_256_colour(c.to_256_colour()),
        _ => ANSI16[usize::from(c.to_16_colour())],
    };
    let dithered = |c: Rgb, py: usize| {
        if mode == ColourMode::Colour16 {
            return water_16(c, x, py);
        }
        let shift = bayer(x, py) * 26.0;
        let nudge = |v: u8| (f64::from(v) + shift).clamp(0.0, 255.0) as u8;
        snap(Rgb::new(nudge(c.r), nudge(c.g), nudge(c.b)))
    };
    if cell.ch == '▀' {
        let top = dithered(cell.fg, y * 2);
        let bottom = dithered(cell.bg, y * 2 + 1);
        return if top == bottom {
            Cell::new(' ', bottom, bottom)
        } else {
            Cell::new('▀', top, bottom)
        };
    }
    let is_text = cell.ch.is_ascii_graphic();
    let bg = if is_text || cell.ch == ' ' && cell.fg != cell.bg {
        match mode {
            ColourMode::Colour16 => ANSI16[0],
            _ => snap(cell.bg),
        }
    } else if mode == ColourMode::Colour16 {
        // A flat background keeps dots readable among the dither.
        water_16(cell.bg, 1, 0)
    } else {
        dithered(cell.bg, y * 2)
    };
    let mut fg = snap(cell.fg);
    if fg == bg {
        // A glyph must not vanish into its own background.
        fg = snap(ANSI16[if bg.luminance() < 0.4 { 7 } else { 0 }]);
    }
    Cell::new(cell.ch, fg, bg)
}

/// Sixteen colours hold no dark teal, so shades are mixed by dithering between
/// neighbours on a fixed ramp chosen by hue.
fn water_16(c: Rgb, x: usize, y: usize) -> Rgb {
    let warm = f64::from(c.r) > f64::from(c.b) * 1.08;
    let green = !warm && f64::from(c.g) > f64::from(c.b) * 1.12 && c.g > c.r;
    let lum = c.luminance();
    let ramp: &[(f64, usize)] = if warm {
        &[(0.0, 0), (0.20, 8), (0.52, 3), (0.75, 7)]
    } else if green {
        &[(0.0, 0), (0.45, 2), (0.80, 10)]
    } else {
        &[(0.03, 0), (0.22, 4), (0.62, 6), (0.85, 7)]
    };
    let mut pick = ramp[ramp.len() - 1].1;
    for pair in ramp.windows(2) {
        let ((a, dark), (b, bright)) = (pair[0], pair[1]);
        if lum < b {
            let t = ((lum - a) / (b - a)).clamp(0.0, 1.0);
            pick = if t > bayer(x, y) + 0.5 { bright } else { dark };
            break;
        }
    }
    ANSI16[pick]
}

/// Without colour only shapes are left: shades for sand and rock, blank water.
fn monochrome(cell: Cell) -> Cell {
    let (fg, bg) = (Rgb::new(200, 200, 200), Rgb::new(0, 0, 0));
    let ch = match cell.ch {
        '▀' => {
            let c = cell.fg.blend(cell.bg, 0.5);
            let warm = f64::from(c.r) > f64::from(c.b) * 1.10;
            match c.luminance() {
                l if warm && l > 0.42 => '░',
                l if warm && l > 0.10 => '▒',
                _ => ' ',
            }
        }
        other => other,
    };
    Cell::new(ch, fg, bg)
}

/// Keeps the last frame and emits the ANSI needed to reach the next one.
pub struct DiffRenderer {
    shown: Option<Screen>,
    mode: ColourMode,
}

impl DiffRenderer {
    pub fn new(mode: ColourMode) -> Self {
        Self { shown: None, mode }
    }

    pub fn mode(&self) -> ColourMode {
        self.mode
    }

    /// Forget the last frame, forcing a full repaint.
    pub fn invalidate(&mut self) {
        self.shown = None;
    }

    pub fn render(&mut self, next: &Screen) -> String {
        let next = degrade(next, self.mode);
        let full = self
            .shown
            .as_ref()
            .is_none_or(|s| s.width != next.width || s.height != next.height);
        let mut body = String::new();
        let mut pen = Pen::default();
        for y in 0..next.height {
            let row = y * next.width..(y + 1) * next.width;
            let new = &next.cells[row.clone()];
            let old = match (&self.shown, full) {
                (Some(shown), false) => Some(&shown.cells[row]),
                _ => None,
            };
            let changed = |x: usize| old.is_none_or(|o| o[x] != new[x]);
            let mut x = 0;
            while x < next.width {
                if !changed(x) {
                    x += 1;
                    continue;
                }
                let start = x;
                let mut end = x + 1;
                let mut probe = end;
                while probe < next.width && probe - end <= GAP {
                    if changed(probe) {
                        end = probe + 1;
                    }
                    probe += 1;
                }
                body.push_str(&format!("\x1b[{};{}H", y + 1, start + 1));
                for cell in &new[start..end] {
                    pen.write(&mut body, *cell, self.mode);
                }
                x = end;
            }
        }
        self.shown = Some(next);
        if body.is_empty() {
            return body;
        }
        format!("{SYNC_BEGIN}{body}{RESET}{SYNC_END}")
    }
}

#[derive(Default)]
struct Pen {
    fg: Option<Rgb>,
    bg: Option<Rgb>,
}

impl Pen {
    fn write(&mut self, out: &mut String, cell: Cell, mode: ColourMode) {
        if mode != ColourMode::NoColour {
            if self.bg != Some(cell.bg) {
                out.push_str(&bg_esc(cell.bg, mode));
                self.bg = Some(cell.bg);
            }
            // A blank shows no foreground.
            if cell.ch != ' ' && self.fg != Some(cell.fg) {
                out.push_str(&fg_esc(cell.fg, mode));
                self.fg = Some(cell.fg);
            }
        }
        out.push(cell.ch);
    }
}

/// A whole screen as ANSI text, for screenshot files.
pub fn screen_to_ansi(screen: &Screen, mode: ColourMode) -> String {
    let screen = degrade(screen, mode);
    let mut out = String::new();
    for row in screen.cells.chunks(screen.width.max(1)) {
        let mut pen = Pen::default();
        for cell in row {
            pen.write(&mut out, *cell, mode);
        }
        out.push_str(RESET);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A terminal that understands exactly the sequences the renderer emits.
    struct VirtualTerminal {
        screen: Screen,
        x: usize,
        y: usize,
        fg: Rgb,
        bg: Rgb,
    }

    impl VirtualTerminal {
        fn new(w: usize, h: usize) -> Self {
            let mut screen = Screen::new(w, h);
            screen.clear(Rgb::new(9, 9, 9), Rgb::new(9, 9, 9));
            Self {
                screen,
                x: 0,
                y: 0,
                fg: Rgb::default(),
                bg: Rgb::default(),
            }
        }

        fn feed(&mut self, text: &str) {
            let mut chars = text.chars().peekable();
            while let Some(ch) = chars.next() {
                if ch != '\x1b' {
                    assert!(self.x < self.screen.width, "wrote past the right edge");
                    self.screen
                        .put(self.x, self.y, Cell::new(ch, self.fg, self.bg));
                    self.x += 1;
                    continue;
                }
                assert_eq!(chars.next(), Some('['));
                let mut args = String::new();
                let end = loop {
                    let c = chars.next().expect("unterminated sequence");
                    if c.is_ascii_alphabetic() {
                        break c;
                    }
                    args.push(c);
                };
                if args.starts_with('?') {
                    assert!(args == "?2026" && (end == 'h' || end == 'l'));
                    continue;
                }
                let n: Vec<usize> = args.split(';').filter_map(|a| a.parse().ok()).collect();
                match (end, n.as_slice()) {
                    ('H', [row, col]) => {
                        (self.x, self.y) = (col - 1, row - 1);
                    }
                    ('m', [0]) => {}
                    ('m', [38, 2, r, g, b]) => self.fg = Rgb::new(*r as u8, *g as u8, *b as u8),
                    ('m', [48, 2, r, g, b]) => self.bg = Rgb::new(*r as u8, *g as u8, *b as u8),
                    ('m', [38, 5, i]) => self.fg = Rgb::from_256_colour(*i as u8),
                    ('m', [48, 5, i]) => self.bg = Rgb::from_256_colour(*i as u8),
                    ('m', [c @ 30..=37]) => self.fg = ANSI16[c - 30],
                    ('m', [c @ 90..=97]) => self.fg = ANSI16[c - 82],
                    ('m', [c @ 40..=47]) => self.bg = ANSI16[c - 40],
                    ('m', [c @ 100..=107]) => self.bg = ANSI16[c - 92],
                    other => panic!("unexpected sequence {other:?}"),
                }
            }
        }

        /// Equal as seen: the foreground of a blank does not matter.
        fn shows(&self, want: &Screen) {
            for (i, (a, b)) in self.screen.cells.iter().zip(&want.cells).enumerate() {
                let same = a.ch == b.ch && a.bg == b.bg && (a.ch == ' ' || a.fg == b.fg);
                assert!(same, "cell {i}: {a:?} should be {b:?}");
            }
        }
    }

    struct Lfsr(u32);
    impl Lfsr {
        fn next(&mut self, n: u32) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            self.0 % n
        }
    }

    fn scribble(screen: &mut Screen, rng: &mut Lfsr, writes: u32) {
        let glyphs = [' ', 'a', '▀', '⣿', '│', '9'];
        for _ in 0..writes {
            let x = rng.next(screen.width as u32) as usize;
            let y = rng.next(screen.height as u32) as usize;
            let fg = Rgb::new(
                rng.next(256) as u8,
                rng.next(256) as u8,
                rng.next(256) as u8,
            );
            let bg = Rgb::new(
                rng.next(256) as u8,
                rng.next(256) as u8,
                rng.next(256) as u8,
            );
            screen.set(x, y, glyphs[rng.next(6) as usize], fg, bg);
        }
    }

    #[test]
    fn a_terminal_fed_only_diffs_always_shows_the_frame() {
        for mode in [
            ColourMode::TrueColour,
            ColourMode::Colour256,
            ColourMode::Colour16,
        ] {
            let mut rng = Lfsr(0x1234_5678);
            let mut renderer = DiffRenderer::new(mode);
            let mut screen = Screen::new(37, 11);
            let mut terminal = VirtualTerminal::new(37, 11);
            for frame in 0..200u32 {
                let writes = frame % 23;
                scribble(&mut screen, &mut rng, writes);
                terminal.feed(&renderer.render(&screen));
                terminal.shows(&degrade(&screen, mode));
            }
        }
    }

    #[test]
    fn no_colour_output_has_characters_but_no_colour_sequences() {
        let mut rng = Lfsr(77);
        let mut renderer = DiffRenderer::new(ColourMode::NoColour);
        let mut screen = Screen::new(20, 5);
        let mut terminal = VirtualTerminal::new(20, 5);
        for _ in 0..40 {
            scribble(&mut screen, &mut rng, 9);
            let out = renderer.render(&screen);
            assert!(!out.replace(RESET, "").contains('m'), "{out:?}");
            terminal.feed(&out);
            let want = degrade(&screen, ColourMode::NoColour);
            for (a, b) in terminal.screen.cells.iter().zip(&want.cells) {
                assert_eq!(a.ch, b.ch);
            }
        }
    }

    #[test]
    fn only_changed_cells_are_sent() {
        let mut renderer = DiffRenderer::new(ColourMode::TrueColour);
        let a = Screen::new(80, 24);
        assert_eq!(renderer.render(&a).matches('H').count(), 24);
        assert!(renderer.render(&a).is_empty());
        let mut b = a.clone();
        b.set(4, 2, 'Z', Rgb::new(255, 255, 255), Rgb::default());
        b.set(60, 2, 'Y', Rgb::new(255, 255, 255), Rgb::default());
        let out = renderer.render(&b);
        assert!(out.contains("\x1b[3;5H") && out.contains("\x1b[3;61H"));
        assert_eq!(out.matches('H').count(), 2);
        renderer.invalidate();
        assert_eq!(renderer.render(&b).matches('H').count(), 24);
    }

    #[test]
    fn resize_repaints_everything() {
        let mut renderer = DiffRenderer::new(ColourMode::TrueColour);
        renderer.render(&Screen::new(10, 3));
        let mut terminal = VirtualTerminal::new(12, 4);
        let bigger = Screen::new(12, 4);
        terminal.feed(&renderer.render(&bigger));
        terminal.shows(&bigger);
    }

    #[test]
    fn small_palettes_keep_gradients_and_glyphs() {
        let mut screen = Screen::new(64, 1);
        for x in 0..64 {
            let v = (x * 2) as u8;
            let c = Rgb::new(v / 3, v, v);
            screen.set(x, 0, '▀', c, c.scale(0.9));
        }
        for mode in [ColourMode::Colour256, ColourMode::Colour16] {
            let out = degrade(&screen, mode);
            let mean = |from: usize| -> f64 {
                out.cells[from..from + 16]
                    .iter()
                    .map(|c| {
                        let top = if c.ch == '▀' { c.fg } else { c.bg };
                        top.luminance() + c.bg.luminance()
                    })
                    .sum()
            };
            assert!(mean(0) < mean(16) && mean(16) < mean(32) && mean(32) < mean(48));
        }
        let mut text = Screen::new(1, 1);
        text.set(0, 0, 'a', Rgb::new(3, 3, 3), Rgb::new(1, 1, 1));
        let shown = degrade(&text, ColourMode::Colour16).cells[0];
        assert_ne!(shown.fg, shown.bg);
    }
}
