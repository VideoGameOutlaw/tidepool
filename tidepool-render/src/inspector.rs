//! The inspector panel: one animal, its traits and its working brain.

use tidepool_core::{brain, Creature, World};

use crate::canvas::{Glyphs, Merge};
use crate::colour::{Palette, Rgb};
use crate::fauna;
use crate::panels::{bar, frame, guild_colour};
use crate::screen::{Rect, Screen};

pub fn draw(screen: &mut Screen, rect: Rect, world: &World, followed: Option<u64>, focus: bool) {
    let Some((inner, bg)) = frame(screen, rect, "inspector", focus) else {
        return;
    };
    let found = followed.and_then(|id| world.creatures.iter().position(|c| c.id == id));
    let Some(index) = found else {
        screen.put_str_clipped(
            inner.x,
            inner.y,
            inner.w,
            "press n to follow an animal",
            Palette::muted(),
            Some(bg),
        );
        return;
    };
    let c = &world.creatures[index];
    let colour = fauna::animal_colour(world, c);

    // A portrait at the left of the header, if there is room.
    let portrait_w = if inner.w >= 34 && inner.h >= 4 { 14 } else { 0 };
    if portrait_w > 0 {
        let rows = inner.h.min(5);
        let mut glyphs = Glyphs::new(portrait_w - 1, rows);
        let half = (portrait_w - 1) as f64 * 0.88;
        let facing = if c.heading.cos() >= 0.0 {
            0.0
        } else {
            std::f64::consts::PI
        };
        fauna::draw_shape(
            &mut glyphs,
            c,
            portrait_w as f64 - 1.5,
            rows as f64 * 2.0 - 0.5,
            half,
            facing,
            world.tick as f64 * 0.25,
        );
        glyphs.commit(colour, colour.scale(0.40), 0.85, Merge::Cover);
        glyphs.stamp(screen, inner.x, inner.y);
    }

    let x = inner.x + portrait_w;
    let w = inner.w - portrait_w;
    let guild = c.genome.guild();
    let energy_w = w.saturating_sub(7).min(16);
    let lines: [(String, Rgb); 5] = [
        (world.species_name(c.species_id), colour),
        (
            format!(
                "#{} {}, {} days old",
                c.id,
                guild.name(),
                c.age / world.config.day_length.max(1)
            ),
            guild_colour(guild),
        ),
        (
            format!("energy {}", bar(c.energy_fraction(), energy_w)),
            Palette::good(),
        ),
        (
            format!(
                "mass {:.2}  speed {:.2}",
                c.genome.body_size, c.genome.speed
            ),
            Palette::muted(),
        ),
        (
            format!(
                "sees {:.0} units over {:.0}°",
                c.genome.vision_range,
                c.genome.vision_angle.to_degrees()
            ),
            Palette::muted(),
        ),
    ];
    for (i, (text, ink)) in lines.iter().enumerate() {
        if inner.y + i < inner.bottom() {
            screen.put_str_clipped(x, inner.y + i, w, text, *ink, Some(bg));
        }
    }

    let top = inner.y + 6;
    if top + 4 <= inner.bottom() {
        let area = Rect::new(inner.x, top, inner.w, (inner.bottom() - top).min(12));
        draw_brain(screen, area, c, &world.sensors(index), bg);
    }
}

/// The network as it fired this tick: inputs on the left, the recurrent layer
/// in the middle, outputs on the right.  Only connections that carry a real
/// signal are drawn; green excites and red inhibits.
fn draw_brain(
    screen: &mut Screen,
    rect: Rect,
    c: &Creature,
    inputs: &[f64; brain::INPUTS],
    bg: Rgb,
) {
    const LABELS_L: [(&str, usize); 6] = [
        ("food", 0),
        ("prey", 3),
        ("threat", 6),
        ("energy", 9),
        ("light", 10),
        ("depth", 11),
    ];
    let (label_l, label_r) = (7, 13);
    if rect.w < label_l + label_r + 10 {
        return;
    }
    let cols = rect.w - label_l - label_r;
    let (w, h) = ((cols * 2) as f64, (rect.h * 4) as f64);
    let row = |i: usize, n: usize| (i as f64 + 0.5) * h / n as f64;
    let (xi, xh, xo) = (1.5, w * 0.52, w - 2.5);
    let weights = &c.genome.brain_weights;
    let hidden = c.brain.hidden();
    let outputs = c.brain.outputs();

    // (signal, from, to) for every connection, weakest first.
    let mut edges = Vec::new();
    for (i, &input) in inputs.iter().enumerate() {
        for k in 0..brain::HIDDEN {
            let signal = input * brain::input_weight(weights, i, k);
            edges.push((
                signal,
                (xi, row(i, brain::INPUTS)),
                (xh, row(k, brain::HIDDEN)),
            ));
        }
    }
    for (k, &activation) in hidden.iter().enumerate() {
        for o in 0..brain::OUTPUTS {
            let signal = activation * brain::output_weight(weights, o, k);
            edges.push((
                signal,
                (xh, row(k, brain::HIDDEN)),
                (xo, row(o, brain::OUTPUTS)),
            ));
        }
    }
    edges.sort_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));

    let mut glyphs = Glyphs::new(cols, rect.h);
    let strongest = 26.min(edges.len());
    for &(signal, (x0, y0), (x1, y1)) in &edges[edges.len() - strongest..] {
        if signal.abs() < 0.04 {
            continue;
        }
        let ink = if signal > 0.0 {
            Palette::good()
        } else {
            Palette::danger()
        };
        glyphs.line(x0, y0, x1, y1);
        let vivid = 0.25 + 0.75 * signal.abs().min(1.0);
        glyphs.commit(bg.blend(ink, vivid), bg, 0.0, Merge::Cover);
    }
    let node = |glyphs: &mut Glyphs, x: f64, y: f64, value: f64, r: f64| {
        glyphs.disc(x, y, r);
        let ink = if value >= 0.0 {
            Palette::accent()
        } else {
            Palette::danger()
        };
        let ink = Palette::faint().blend(ink, value.abs().min(1.0));
        glyphs.commit(ink, bg, 0.0, Merge::Cover);
    };
    for (i, &v) in inputs.iter().enumerate() {
        node(&mut glyphs, xi, row(i, brain::INPUTS), v, 1.0);
    }
    for (k, &v) in hidden.iter().enumerate() {
        node(&mut glyphs, xh, row(k, brain::HIDDEN), v, 1.6);
    }
    for (o, &v) in outputs.iter().enumerate() {
        node(&mut glyphs, xo, row(o, brain::OUTPUTS), v, 1.8);
    }
    glyphs.stamp(screen, rect.x + label_l, rect.y);

    let mut last = None;
    for (label, input) in LABELS_L {
        let centre = if input < 9 { input + 1 } else { input };
        let y = rect.y + (row(centre, brain::INPUTS) / 4.0) as usize;
        if last != Some(y) {
            screen.put_str(rect.x, y, label, Palette::muted(), Some(bg));
            last = Some(y);
        }
    }
    for (o, label) in brain::OUTPUT_LABELS.iter().enumerate() {
        let y = rect.y + (row(o, brain::OUTPUTS) / 4.0) as usize;
        let text = format!("{label:<7}{:+.2}", outputs[o]);
        screen.put_str_clipped(
            rect.right() - label_r + 1,
            y,
            label_r - 1,
            &text,
            Palette::text(),
            Some(bg),
        );
    }
}
