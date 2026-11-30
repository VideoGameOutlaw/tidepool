//! Subpixel drawing surfaces.
//!
//! [`Pixels`] is an opaque picture at two pixels per cell (half blocks).
//! [`Glyphs`] is a sparse braille layer at 2x4 dots per cell, where every cell
//! also carries a tint that darkens the background behind its dots, so shapes
//! read as solid bodies rather than as loose dots.

use crate::braille::{braille_char, dot_index, SUB_COLS, SUB_ROWS};
use crate::colour::Rgb;
use crate::screen::{Cell, Screen};

/// An opaque picture, one column per cell and two rows per cell.
pub struct Pixels {
    pub w: usize,
    pub h: usize,
    pub data: Vec<Rgb>,
}

impl Pixels {
    pub fn new(cells_w: usize, cells_h: usize) -> Self {
        Self {
            w: cells_w,
            h: cells_h * 2,
            data: vec![Rgb::default(); cells_w * cells_h * 2],
        }
    }

    pub fn get(&self, x: usize, y: usize) -> Rgb {
        self.data[y * self.w + x]
    }

    pub fn set(&mut self, x: usize, y: usize, colour: Rgb) {
        self.data[y * self.w + x] = colour;
    }
}

#[derive(Clone, Copy, Default)]
struct Glyph {
    mask: u8,
    fg: Rgb,
    tint: Rgb,
    tint_strength: f64,
}

/// A braille layer.  Shapes are collected into a pending mask and committed as
/// one object, so that a cell takes the colour of the object that owns most of
/// its dots.
pub struct Glyphs {
    pub w: usize,
    pub h: usize,
    cells: Vec<Glyph>,
    pending: Vec<u8>,
    touched: Vec<usize>,
}

/// How a finished object combines with what is already in its cells.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Merge {
    /// Dots accumulate; the fuller object decides the colour.
    Blend,
    /// The object hides what is behind it.
    Cover,
}

impl Glyphs {
    pub fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            cells: vec![Glyph::default(); w * h],
            pending: vec![0; w * h],
            touched: Vec::new(),
        }
    }

    pub fn dot(&mut self, x: i32, y: i32) {
        self.mark(x, y, true);
    }

    /// Remove a dot from the pending object, for eyes and markings.
    pub fn hole(&mut self, x: i32, y: i32) {
        self.mark(x, y, false);
    }

    fn mark(&mut self, x: i32, y: i32, on: bool) {
        if x < 0 || y < 0 {
            return;
        }
        let (x, y) = (x as usize, y as usize);
        let (cx, cy) = (x / SUB_COLS, y / SUB_ROWS);
        if cx >= self.w || cy >= self.h {
            return;
        }
        let i = cy * self.w + cx;
        let bit = 1 << dot_index(x % SUB_COLS, y % SUB_ROWS);
        if on {
            if self.pending[i] == 0 {
                self.touched.push(i);
            }
            self.pending[i] |= bit;
        } else {
            self.pending[i] &= !bit;
        }
    }

    pub fn line(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let steps = dx.abs().max(dy.abs()).ceil().max(1.0) as usize;
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            self.dot((x0 + dx * t).round() as i32, (y0 + dy * t).round() as i32);
        }
    }

    pub fn disc(&mut self, cx: f64, cy: f64, radius: f64) {
        self.region(cx, cy, radius.max(0.5), |dx, dy| {
            dx * dx + dy * dy <= radius * radius + 0.1
        });
    }

    /// Fill every dot within `reach` of a point for which `inside` holds.
    pub fn region(&mut self, cx: f64, cy: f64, reach: f64, inside: impl Fn(f64, f64) -> bool) {
        for y in (cy - reach).floor() as i32..=(cy + reach).ceil() as i32 {
            for x in (cx - reach).floor() as i32..=(cx + reach).ceil() as i32 {
                if inside(f64::from(x) - cx, f64::from(y) - cy) {
                    self.dot(x, y);
                }
            }
        }
    }

    /// Finish the pending object.
    pub fn commit(&mut self, fg: Rgb, tint: Rgb, tint_strength: f64, merge: Merge) {
        for i in self.touched.drain(..) {
            let mask = std::mem::take(&mut self.pending[i]);
            if mask == 0 {
                continue;
            }
            let cell = &mut self.cells[i];
            let mine = mask.count_ones();
            let theirs = cell.mask.count_ones();
            let owns = mine * 2 >= theirs;
            match merge {
                Merge::Cover if mine >= 2 || theirs == 0 => cell.mask = mask,
                Merge::Cover => continue,
                Merge::Blend => cell.mask |= mask,
            }
            if owns || merge == Merge::Cover {
                cell.fg = fg;
                cell.tint = tint;
                cell.tint_strength = tint_strength;
            }
        }
    }

    /// Dots of a cell, for tests.
    pub fn mask(&self, cx: usize, cy: usize) -> u8 {
        self.cells[cy * self.w + cx].mask
    }

    /// Write the picture and the glyphs over it into a screen.
    pub fn compose(&self, pixels: &Pixels, screen: &mut Screen, x0: usize, y0: usize) {
        for cy in 0..self.h {
            for cx in 0..self.w {
                let top = pixels.get(cx, cy * 2);
                let bottom = pixels.get(cx, cy * 2 + 1);
                let glyph = self.cells[cy * self.w + cx];
                let cell = if glyph.mask == 0 {
                    if top == bottom {
                        Cell::new(' ', top, top)
                    } else {
                        Cell::new('▀', top, bottom)
                    }
                } else {
                    // Nearly full cells become solid; edge cells stay clear, so
                    // the outline follows the dots and not the cell grid.
                    let cover = f64::from(glyph.mask.count_ones()) / 8.0;
                    let bg = top
                        .blend(bottom, 0.5)
                        .blend(glyph.tint, glyph.tint_strength * cover * cover);
                    Cell::new(braille_char(glyph.mask), glyph.fg, bg)
                };
                screen.put(x0 + cx, y0 + cy, cell);
            }
        }
    }

    /// Write only the glyphs, keeping the screen's backgrounds.
    pub fn stamp(&self, screen: &mut Screen, x0: usize, y0: usize) {
        for cy in 0..self.h {
            for cx in 0..self.w {
                let glyph = self.cells[cy * self.w + cx];
                if glyph.mask == 0 {
                    continue;
                }
                if let Some(under) = screen.get(x0 + cx, y0 + cy).copied() {
                    let cover = f64::from(glyph.mask.count_ones()) / 8.0;
                    let tint = glyph.tint_strength * cover * cover;
                    let bg = under.bg.blend(glyph.tint, tint);
                    screen.put(
                        x0 + cx,
                        y0 + cy,
                        Cell::new(braille_char(glyph.mask), glyph.fg, bg),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgb = Rgb::new(200, 0, 0);
    const BLUE: Rgb = Rgb::new(0, 0, 200);

    #[test]
    fn dots_land_on_the_right_braille_bits() {
        let mut g = Glyphs::new(2, 1);
        g.dot(0, 0);
        g.dot(2, 0);
        g.dot(3, 3);
        g.dot(-1, 0);
        g.dot(4, 0);
        g.commit(RED, RED, 0.0, Merge::Blend);
        assert_eq!(g.mask(0, 0), 0b0000_0001);
        assert_eq!(g.mask(1, 0), 0b1000_0001);
    }

    #[test]
    fn holes_only_affect_the_pending_object() {
        let mut g = Glyphs::new(1, 1);
        g.dot(0, 0);
        g.commit(RED, RED, 0.0, Merge::Blend);
        g.dot(1, 0);
        g.hole(0, 0);
        g.hole(1, 0);
        g.commit(BLUE, BLUE, 0.0, Merge::Blend);
        assert_eq!(g.mask(0, 0), 1);
        assert_eq!(g.cells[0].fg, RED);
    }

    #[test]
    fn a_cell_takes_the_colour_of_its_fuller_object() {
        let mut g = Glyphs::new(1, 1);
        g.region(0.5, 1.5, 4.0, |_, _| true);
        g.commit(RED, RED, 0.0, Merge::Blend);
        g.dot(0, 0);
        g.commit(BLUE, BLUE, 0.0, Merge::Blend);
        assert_eq!(g.cells[0].fg, RED);
        g.region(0.5, 1.5, 4.0, |_, dy| dy < 0.6);
        g.commit(BLUE, BLUE, 0.0, Merge::Cover);
        assert_eq!(g.cells[0].fg, BLUE);
        assert!(g.mask(0, 0) != 0xff);
    }

    #[test]
    fn compose_shows_both_half_pixels() {
        let mut p = Pixels::new(1, 1);
        p.set(0, 0, RED);
        p.set(0, 1, BLUE);
        let mut screen = Screen::new(1, 1);
        Glyphs::new(1, 1).compose(&p, &mut screen, 0, 0);
        assert_eq!(*screen.get(0, 0).unwrap(), Cell::new('▀', RED, BLUE));
    }
}
