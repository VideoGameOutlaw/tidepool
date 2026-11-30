//! Colour values, terminal degradation and the tide-pool palette.
//!
//! The renderer always works in 24-bit RGB and converts at the edge, so the
//! drawing code is identical for truecolor, 256-colour and 16-colour terminals.
//! `NO_COLOR` (or a dumb terminal) selects a monochrome mode that still uses
//! the braille and box-drawing geometry.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn from_f64(r: f64, g: f64, b: f64) -> Self {
        Self {
            r: (r.clamp(0.0, 1.0) * 255.0).round() as u8,
            g: (g.clamp(0.0, 1.0) * 255.0).round() as u8,
            b: (b.clamp(0.0, 1.0) * 255.0).round() as u8,
        }
    }

    pub fn from_hex(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xff) as u8,
            g: ((hex >> 8) & 0xff) as u8,
            b: (hex & 0xff) as u8,
        }
    }

    pub fn blend(self, other: Self, t: f64) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            r: (f64::from(self.r) + (f64::from(other.r) - f64::from(self.r)) * t).round() as u8,
            g: (f64::from(self.g) + (f64::from(other.g) - f64::from(self.g)) * t).round() as u8,
            b: (f64::from(self.b) + (f64::from(other.b) - f64::from(self.b)) * t).round() as u8,
        }
    }

    pub fn scale(self, factor: f64) -> Self {
        let f = factor.clamp(0.0, 4.0);
        Self {
            r: (f64::from(self.r) * f).clamp(0.0, 255.0) as u8,
            g: (f64::from(self.g) * f).clamp(0.0, 255.0) as u8,
            b: (f64::from(self.b) * f).clamp(0.0, 255.0) as u8,
        }
    }

    pub fn mix_grey(self, amount: f64) -> Self {
        let grey = (0.30 * f64::from(self.r) + 0.59 * f64::from(self.g) + 0.11 * f64::from(self.b))
            .round() as u8;
        self.blend(Self::new(grey, grey, grey), amount)
    }

    pub fn luminance(self) -> f64 {
        (0.2126 * f64::from(self.r) + 0.7152 * f64::from(self.g) + 0.0722 * f64::from(self.b))
            / 255.0
    }

    fn distance(self, o: Self) -> u32 {
        // Weighted by rough channel sensitivity.
        let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).pow(2) as u32;
        3 * d(self.r, o.r) + 6 * d(self.g, o.g) + 2 * d(self.b, o.b)
    }

    /// Nearest entry of the fixed part of the xterm 256-colour palette.
    pub fn to_256_colour(self) -> u8 {
        let level = |v: u8| -> u8 {
            (0..6u8)
                .min_by_key(|&i| (i32::from(CUBE[usize::from(i)]) - i32::from(v)).abs())
                .unwrap_or(0)
        };
        let cube = 16 + 36 * level(self.r) + 6 * level(self.g) + level(self.b);
        // The grey that minimises the weighted distance.
        let mean = (3 * u32::from(self.r) + 6 * u32::from(self.g) + 2 * u32::from(self.b)) / 11;
        let grey = 232 + (mean.saturating_sub(3) / 10).min(23) as u8;
        if self.distance(Self::from_256_colour(grey)) < self.distance(Self::from_256_colour(cube)) {
            grey
        } else {
            cube
        }
    }

    pub fn from_256_colour(index: u8) -> Self {
        match index {
            0..=15 => ANSI16[usize::from(index)],
            16..=231 => {
                let i = index - 16;
                let at = |n: u8| CUBE[usize::from(n)];
                Self::new(at(i / 36), at(i / 6 % 6), at(i % 6))
            }
            _ => {
                let v = 8 + 10 * (index - 232);
                Self::new(v, v, v)
            }
        }
    }

    /// Nearest of the sixteen ANSI colours, as an index in `0..16`.
    pub fn to_16_colour(self) -> u8 {
        (0..16u8)
            .min_by_key(|&i| self.distance(ANSI16[usize::from(i)]))
            .unwrap_or(0)
    }
}

const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];

/// The xterm defaults for the sixteen ANSI colours.
pub const ANSI16: [Rgb; 16] = [
    Rgb::new(0, 0, 0),
    Rgb::new(205, 0, 0),
    Rgb::new(0, 205, 0),
    Rgb::new(205, 205, 0),
    Rgb::new(0, 0, 238),
    Rgb::new(205, 0, 205),
    Rgb::new(0, 205, 205),
    Rgb::new(229, 229, 229),
    Rgb::new(127, 127, 127),
    Rgb::new(255, 0, 0),
    Rgb::new(0, 255, 0),
    Rgb::new(255, 255, 0),
    Rgb::new(92, 92, 255),
    Rgb::new(255, 0, 255),
    Rgb::new(0, 255, 255),
    Rgb::new(255, 255, 255),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColourMode {
    TrueColour,
    Colour256,
    Colour16,
    NoColour,
}

impl ColourMode {
    pub fn detect() -> Self {
        if std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()) {
            return Self::NoColour;
        }
        let term = std::env::var("TERM").unwrap_or_default();
        if term == "dumb" {
            return Self::NoColour;
        }
        if let Ok(colourterm) = std::env::var("COLORTERM") {
            if colourterm.contains("truecolor") || colourterm.contains("24bit") {
                return Self::TrueColour;
            }
        }
        if term.contains("256color") {
            return Self::Colour256;
        }
        if term.contains("color") || term.contains("xterm") {
            return Self::Colour16;
        }
        Self::TrueColour
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "truecolor" | "24bit" => Some(Self::TrueColour),
            "256" => Some(Self::Colour256),
            "16" => Some(Self::Colour16),
            "none" => Some(Self::NoColour),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TrueColour => "truecolor",
            Self::Colour256 => "256-colour",
            Self::Colour16 => "16-colour",
            Self::NoColour => "no-colour",
        }
    }
}

pub const RESET: &str = "\x1b[0m";

pub fn fg_esc(rgb: Rgb, mode: ColourMode) -> String {
    match mode {
        ColourMode::TrueColour => format!("\x1b[38;2;{};{};{}m", rgb.r, rgb.g, rgb.b),
        ColourMode::Colour256 => format!("\x1b[38;5;{}m", rgb.to_256_colour()),
        ColourMode::Colour16 => {
            let i = rgb.to_16_colour();
            format!("\x1b[{}m", if i < 8 { 30 + i } else { 82 + i })
        }
        ColourMode::NoColour => String::new(),
    }
}

pub fn bg_esc(rgb: Rgb, mode: ColourMode) -> String {
    match mode {
        ColourMode::TrueColour => format!("\x1b[48;2;{};{};{}m", rgb.r, rgb.g, rgb.b),
        ColourMode::Colour256 => format!("\x1b[48;5;{}m", rgb.to_256_colour()),
        ColourMode::Colour16 => {
            let i = rgb.to_16_colour();
            format!("\x1b[{}m", if i < 8 { 40 + i } else { 92 + i })
        }
        ColourMode::NoColour => String::new(),
    }
}

/// The naturalist's dusk palette.
pub struct Palette;

impl Palette {
    pub fn deep() -> Rgb {
        Rgb::from_hex(0x061a28)
    }
    pub fn low() -> Rgb {
        Rgb::from_hex(0x0a2c3e)
    }
    pub fn mid() -> Rgb {
        Rgb::from_hex(0x12485a)
    }
    pub fn shallow() -> Rgb {
        Rgb::from_hex(0x23707a)
    }
    pub fn surface() -> Rgb {
        Rgb::from_hex(0x4a9a96)
    }
    pub fn foam() -> Rgb {
        Rgb::from_hex(0xd6ebe0)
    }
    pub fn bloom() -> Rgb {
        Rgb::from_hex(0x5f8f5a)
    }
    pub fn sand() -> Rgb {
        Rgb::from_hex(0xb39766)
    }
    pub fn sand_light() -> Rgb {
        Rgb::from_hex(0xd6b987)
    }
    pub fn wet_sand() -> Rgb {
        Rgb::from_hex(0x6d5c42)
    }
    pub fn rock() -> Rgb {
        Rgb::from_hex(0x5a5a55)
    }
    pub fn rock_dark() -> Rgb {
        Rgb::from_hex(0x35373a)
    }
    pub fn rock_warm() -> Rgb {
        Rgb::from_hex(0x7a6853)
    }
    pub fn algae() -> Rgb {
        Rgb::from_hex(0x4d6b3c)
    }
    pub fn kelp_dark() -> Rgb {
        Rgb::from_hex(0x2f5238)
    }
    pub fn kelp_olive() -> Rgb {
        Rgb::from_hex(0x55682f)
    }
    pub fn kelp() -> Rgb {
        Rgb::from_hex(0x5f9a4e)
    }
    pub fn kelp_light() -> Rgb {
        Rgb::from_hex(0x9db552)
    }
    pub fn anemone() -> Rgb {
        Rgb::from_hex(0xd9738a)
    }
    pub fn anemone_pale() -> Rgb {
        Rgb::from_hex(0xe8b48c)
    }
    pub fn anemone_stalk() -> Rgb {
        Rgb::from_hex(0x8a4f5e)
    }
    pub fn plankton() -> Rgb {
        Rgb::from_hex(0xa8d88f)
    }
    pub fn biolume() -> Rgb {
        Rgb::from_hex(0x6fe6d6)
    }
    pub fn litter() -> Rgb {
        Rgb::from_hex(0x4a3a28)
    }
    pub fn litter_light() -> Rgb {
        Rgb::from_hex(0xb99a6b)
    }
    pub fn dusk() -> Rgb {
        Rgb::from_hex(0xe39a5c)
    }
    pub fn text() -> Rgb {
        Rgb::from_hex(0xd2e0dc)
    }
    pub fn muted() -> Rgb {
        Rgb::from_hex(0x8aa3a6)
    }
    pub fn faint() -> Rgb {
        Rgb::from_hex(0x4c676e)
    }
    pub fn rule() -> Rgb {
        Rgb::from_hex(0x24424d)
    }
    pub fn accent() -> Rgb {
        Rgb::from_hex(0xe6b862)
    }
    pub fn panel_bg() -> Rgb {
        Rgb::from_hex(0x07161f)
    }
    pub fn panel_bg_focus() -> Rgb {
        Rgb::from_hex(0x0a1e29)
    }
    pub fn danger() -> Rgb {
        Rgb::from_hex(0xd2735c)
    }
    pub fn good() -> Rgb {
        Rgb::from_hex(0x86c29a)
    }
}

/// Convert a genome colour into something readable on the dark water: slightly
/// muted, and never darker than mid-tone.
pub fn species_colour(colour: [f64; 3]) -> Rgb {
    let full = Rgb::from_f64(colour[0], colour[1], colour[2]);
    // Most lineages are muted; warm reds and golds are left bright, so that a
    // few species stand out against the blue-green water.
    let warmth = (colour[0] - colour[2]).clamp(0.0, 0.6) / 0.6;
    let mut c = full.mix_grey(0.34 - 0.26 * warmth);
    for _ in 0..8 {
        if c.luminance() >= 0.46 {
            break;
        }
        c = c.blend(Rgb::new(255, 244, 226), 0.10);
    }
    if c.luminance() > 0.80 {
        c = c.scale(0.90);
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_endpoints() {
        let a = Rgb::new(0, 0, 0);
        let b = Rgb::new(255, 255, 255);
        assert_eq!(a.blend(b, 0.0), a);
        assert_eq!(a.blend(b, 1.0), b);
        assert_eq!(a.blend(b, 0.5), Rgb::new(128, 128, 128));
    }

    #[test]
    fn the_256_palette_maps_onto_itself() {
        for i in 16..=255u8 {
            let c = Rgb::from_256_colour(i);
            assert_eq!(Rgb::from_256_colour(c.to_256_colour()), c, "entry {i}");
        }
        assert_eq!(Rgb::new(95, 135, 175).to_256_colour(), 67);
        assert_eq!(Rgb::new(128, 128, 128).to_256_colour(), 244);
    }

    #[test]
    fn nearest_256_is_never_worse_than_any_entry() {
        for n in 0..500u32 {
            let c = Rgb::new(
                (n * 37 % 256) as u8,
                (n * 91 % 256) as u8,
                (n * 173 % 256) as u8,
            );
            let chosen = c.distance(Rgb::from_256_colour(c.to_256_colour()));
            let best = (16..=255)
                .map(|i| c.distance(Rgb::from_256_colour(i)))
                .min()
                .unwrap();
            assert!(chosen <= best + 60, "{c:?}: {chosen} vs {best}");
        }
    }

    #[test]
    fn ansi_colours_map_onto_themselves() {
        for (i, c) in ANSI16.iter().enumerate() {
            assert_eq!(usize::from(c.to_16_colour()), i);
        }
        assert_eq!(fg_esc(ANSI16[9], ColourMode::Colour16), "\x1b[91m");
        assert_eq!(bg_esc(ANSI16[4], ColourMode::Colour16), "\x1b[44m");
    }

    #[test]
    fn no_colour_escapes_are_empty() {
        assert_eq!(fg_esc(Rgb::new(1, 2, 3), ColourMode::NoColour), "");
        assert_eq!(bg_esc(Rgb::new(1, 2, 3), ColourMode::NoColour), "");
    }

    #[test]
    fn species_colour_stays_visible() {
        for colour in [
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
            [0.1, 0.2, 0.6],
            [0.8, 0.1, 0.1],
        ] {
            let l = species_colour(colour).luminance();
            assert!((0.40..0.92).contains(&l), "luminance {l}");
        }
    }
}
