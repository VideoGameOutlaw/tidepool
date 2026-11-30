//! Exact SVG export of the cell buffer.
//!
//! Every cell becomes vector shapes: backgrounds and block elements as
//! rectangles, braille dots as round dots, box drawing and letters as strokes.
//! Shapes of one colour are gathered into one path, which keeps a 160x50 frame
//! small without losing a single cell.

use std::collections::BTreeMap;
use std::fmt::Write;

use crate::colour::Rgb;
use crate::screen::{Cell, Screen};
use crate::strokefont;

/// Cell size in SVG units.
pub const CELL_W: usize = 9;
pub const CELL_H: usize = 18;

#[derive(Default)]
struct Layers {
    fills: BTreeMap<(u8, u8, u8), String>,
    shades: BTreeMap<(u8, u8, u8, u8), String>,
    dots: BTreeMap<(u8, u8, u8), String>,
    lines: BTreeMap<(u8, u8, u8), String>,
    letters: BTreeMap<(u8, u8, u8), String>,
    text: String,
}

fn key(c: Rgb) -> (u8, u8, u8) {
    (c.r, c.g, c.b)
}

/// Shortest decimal with at most two places.
fn num(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn rect(out: &mut String, x: f64, y: f64, w: f64, h: f64) {
    let _ = write!(
        out,
        "M{} {}h{}v{}h-{}z",
        num(x),
        num(y),
        num(w),
        num(h),
        num(w)
    );
}

pub fn render_screen_svg(screen: &Screen) -> String {
    let (w, h) = (screen.width * CELL_W, screen.height * CELL_H);
    let mut layers = Layers::default();
    backgrounds(screen, &mut layers);
    for y in 0..screen.height {
        for x in 0..screen.width {
            let cell = screen.cells[y * screen.width + x];
            glyph(&mut layers, cell, (x * CELL_W) as f64, (y * CELL_H) as f64);
        }
    }

    let mut out = String::with_capacity(512 * 1024);
    let _ = write!(
        out,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\" role=\"img\">\n\
         <title>Tidepool terminal frame</title>\n\
         <desc>{} by {} terminal cells.</desc>\n",
        screen.width, screen.height
    );
    out.push_str("<g shape-rendering=\"crispEdges\">\n");
    for (c, d) in &layers.fills {
        let _ = writeln!(out, "<path fill=\"{}\" d=\"{d}\"/>", hex(*c));
    }
    for ((r, g, b, a), d) in &layers.shades {
        let _ = writeln!(
            out,
            "<path fill=\"{}\" fill-opacity=\".{a:02}\" d=\"{d}\"/>",
            hex((*r, *g, *b))
        );
    }
    out.push_str("</g>\n");
    for (layers, width) in [
        (&layers.dots, "3.3"),
        (&layers.lines, "1"),
        (&layers.letters, "1.25"),
    ] {
        let _ = writeln!(
            out,
            "<g fill=\"none\" stroke-width=\"{width}\" stroke-linecap=\"round\" stroke-linejoin=\"round\">"
        );
        for (c, d) in layers {
            let _ = writeln!(out, "<path stroke=\"{}\" d=\"{d}\"/>", hex(*c));
        }
        out.push_str("</g>\n");
    }
    out.push_str(&layers.text);
    out.push_str("</svg>\n");
    out
}

/// Runs of equal colour at half-cell height.
fn backgrounds(screen: &Screen, layers: &mut Layers) {
    let colour = |x: usize, half: usize| {
        let cell = screen.cells[half / 2 * screen.width + x];
        if cell.ch == '▀' && half.is_multiple_of(2) {
            cell.fg
        } else {
            cell.bg
        }
    };
    let unit = CELL_H as f64 / 2.0;
    for half in 0..screen.height * 2 {
        let mut x = 0;
        while x < screen.width {
            let start = x;
            let c = colour(x, half);
            while x < screen.width && colour(x, half) == c {
                x += 1;
            }
            rect(
                layers.fills.entry(key(c)).or_default(),
                (start * CELL_W) as f64,
                half as f64 * unit,
                ((x - start) * CELL_W) as f64,
                unit,
            );
        }
    }
}

fn glyph(layers: &mut Layers, cell: Cell, x: f64, y: f64) {
    let (w, h) = (CELL_W as f64, CELL_H as f64);
    let fg = key(cell.fg);
    match cell.ch {
        ' ' | '▀' | '\u{2800}' => {}
        '\u{2801}'..='\u{28ff}' => {
            const DOTS: [(f64, f64); 8] = [
                (0.0, 0.0),
                (0.0, 1.0),
                (0.0, 2.0),
                (1.0, 0.0),
                (1.0, 1.0),
                (1.0, 2.0),
                (0.0, 3.0),
                (1.0, 3.0),
            ];
            let path = layers.dots.entry(fg).or_default();
            for (bit, (dx, dy)) in DOTS.iter().enumerate() {
                if (cell.ch as u32 - 0x2800) & (1 << bit) != 0 {
                    let _ = write!(
                        path,
                        "M{} {}h0",
                        num(x + w * (0.25 + 0.5 * dx)),
                        num(y + h * (0.125 + 0.25 * dy))
                    );
                }
            }
        }
        '▄' => rect(
            layers.fills.entry(fg).or_default(),
            x,
            y + h / 2.0,
            w,
            h / 2.0,
        ),
        '\u{2581}'..='\u{2588}' => {
            let tall = h * f64::from(cell.ch as u32 - 0x2580) / 8.0;
            rect(
                layers.fills.entry(fg).or_default(),
                x,
                y + h - tall,
                w,
                tall,
            );
        }
        '░' | '▒' | '▓' => {
            let alpha = [28, 52, 76][(cell.ch as u32 - 0x2591) as usize];
            let shade = layers.shades.entry((fg.0, fg.1, fg.2, alpha)).or_default();
            rect(shade, x, y, w, h);
        }
        '●' | '•' => {
            let r = if cell.ch == '●' { 2.6 } else { 1.8 };
            let path = layers.letters.entry(fg).or_default();
            // Two nested rings read as a filled disc.
            for r in [r, r * 0.45] {
                let _ = write!(
                    path,
                    "M{} {}a{r} {r} 0 1 0 {d} 0a{r} {r} 0 1 0 -{d} 0z",
                    num(x + w / 2.0 - r),
                    num(y + h / 2.0),
                    r = num(r),
                    d = num(2.0 * r)
                );
            }
        }
        '†' => {
            let path = layers.letters.entry(fg).or_default();
            let _ = write!(
                path,
                "M{cx} {}V{}M{} {}h4.4",
                num(y + 4.5),
                num(y + 13.5),
                num(x + 2.3),
                num(y + 7.4),
                cx = num(x + w / 2.0),
            );
        }
        '…' => {
            let path = layers.letters.entry(fg).or_default();
            for k in 0..3 {
                let _ = write!(
                    path,
                    "M{} {}h0",
                    num(x + 1.8 + 2.7 * f64::from(k)),
                    num(y + 13.0)
                );
            }
        }
        '·' => {
            let path = layers.letters.entry(fg).or_default();
            let _ = write!(path, "M{} {}h0", num(x + w / 2.0), num(y + h / 2.0));
        }
        ch => {
            if let Some(arms) = box_arms(ch) {
                box_path(layers.lines.entry(fg).or_default(), ch, arms, x, y);
            } else if let Some(strokes) = strokefont::strokes(ch) {
                letter(layers.letters.entry(fg).or_default(), &strokes, x, y);
            } else {
                let _ = writeln!(
                    layers.text,
                    "<text x=\"{}\" y=\"{}\" fill=\"{}\" font-family=\"monospace\" font-size=\"14\">&#{};</text>",
                    num(x),
                    num(y + h * 0.76),
                    hex(fg),
                    ch as u32
                );
            }
        }
    }
}

fn letter(path: &mut String, strokes: &[Vec<(f64, f64)>], x: f64, y: f64) {
    for line in strokes {
        for (i, (gx, gy)) in line.iter().enumerate() {
            let px = x + 1.5 + gx * 1.5;
            let py = y + 3.6 + gy * 1.5;
            let _ = write!(
                path,
                "{}{} {}",
                if i == 0 { 'M' } else { 'L' },
                num(px),
                num(py)
            );
        }
    }
}

/// Which edges (up, down, left, right) a box-drawing character touches.
fn box_arms(ch: char) -> Option<[bool; 4]> {
    Some(match ch {
        '─' => [false, false, true, true],
        '│' => [true, true, false, false],
        '╭' => [false, true, false, true],
        '╮' => [false, true, true, false],
        '╰' => [true, false, false, true],
        '╯' => [true, false, true, false],
        '├' => [true, true, false, true],
        '┤' => [true, true, true, false],
        '┬' => [false, true, true, true],
        '┴' => [true, false, true, true],
        '┼' => [true, true, true, true],
        _ => return None,
    })
}

fn box_path(path: &mut String, ch: char, [up, down, left, right]: [bool; 4], x: f64, y: f64) {
    let (w, h) = (CELL_W as f64, CELL_H as f64);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    if matches!(ch, '╭' | '╮' | '╰' | '╯') {
        let ey = if down { y + h } else { y };
        let ex = if right { x + w } else { x };
        let _ = write!(
            path,
            "M{} {}Q{} {} {} {}",
            num(cx),
            num(ey),
            num(cx),
            num(cy),
            num(ex),
            num(cy)
        );
        return;
    }
    for (arm, ex, ey) in [
        (up, cx, y),
        (down, cx, y + h),
        (left, x, cy),
        (right, x + w, cy),
    ] {
        if arm {
            let _ = write!(path, "M{} {}L{} {}", num(cx), num(cy), num(ex), num(ey));
        }
    }
}

fn hex((r, g, b): (u8, u8, u8)) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const INK: Rgb = Rgb::new(1, 2, 3);
    const PAPER: Rgb = Rgb::new(9, 9, 9);

    fn one(ch: char) -> String {
        let mut screen = Screen::new(1, 1);
        screen.set(0, 0, ch, INK, PAPER);
        render_screen_svg(&screen)
    }

    #[test]
    fn braille_dots_are_placed_on_the_2x4_grid() {
        // Dots 1 and 8: top left and bottom right.
        assert!(one('\u{2881}').contains("d=\"M2.25 2.25h0M6.75 15.75h0\""));
    }

    #[test]
    fn every_braille_mask_yields_as_many_dots_as_bits() {
        for mask in 0..256u32 {
            let svg = one(char::from_u32(0x2800 + mask).unwrap());
            assert_eq!(svg.matches("h0").count(), mask.count_ones() as usize);
        }
    }

    #[test]
    fn half_block_paints_both_halves_exactly() {
        let svg = one('▀');
        assert!(svg.contains("fill=\"#010203\" d=\"M0 0h9v9h-9z\""));
        assert!(svg.contains("fill=\"#090909\" d=\"M0 9h9v9h-9z\""));
    }

    #[test]
    fn backgrounds_cover_every_cell_once() {
        let mut screen = Screen::new(7, 3);
        for i in 0..21 {
            let shade = Rgb::new(i as u8 % 4, 0, 0);
            screen.set(i % 7, i / 7, ' ', INK, shade);
        }
        let svg = render_screen_svg(&screen);
        let mut area = 0;
        for part in svg.split('M').skip(1).filter(|p| p.contains('z')) {
            let w: usize = part
                .split('h')
                .nth(1)
                .unwrap()
                .split('v')
                .next()
                .unwrap()
                .parse()
                .unwrap();
            let h: usize = part
                .split('v')
                .nth(1)
                .unwrap()
                .split('h')
                .next()
                .unwrap()
                .parse()
                .unwrap();
            area += w * h;
        }
        assert_eq!(area, 7 * CELL_W * 3 * CELL_H);
    }

    #[test]
    fn letters_and_boxes_need_no_font() {
        for ch in ('!'..='~').chain("─│╭╮╰╯├┤┬┴┼▁▂▃▄▅▆▇█░▒▓●•†…·°×↑↓→←".chars())
        {
            let svg = one(ch);
            assert!(!svg.contains("<text"), "{ch} fell back to a font");
            assert!(svg.contains("#010203"), "{ch} drew nothing");
        }
        assert!(one('漢').contains("&#28450;"));
    }
}
