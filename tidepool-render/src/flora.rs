//! Kelp, anemones and drifting specks.

use tidepool_core::{Anemone, Kelp, Terrain};

use crate::backdrop::Scene;
use crate::canvas::{Glyphs, Merge, Pixels};
use crate::colour::{Palette, Rgb};
use crate::noise::{hash2, smoothstep};
use crate::pool::Map;

/// Draw the kelp standing behind (`near == false`) or in front of the animals.
pub fn kelp(scene: &Scene, map: &Map, glyphs: &mut Glyphs, near: bool) {
    for frond in scene.world.terrain.kelp.iter().filter(|k| k.near == near) {
        draw_frond(scene, map, glyphs, frond);
    }
}

fn draw_frond(scene: &Scene, map: &Map, glyphs: &mut Glyphs, kelp: &Kelp) {
    let floor = scene.world.terrain.floor_y(kelp.x) + if kelp.near { 2.2 } else { 0.5 };
    let clock = scene.view.clock;
    let at = |t: f64| {
        let sway = (clock * 0.55 + kelp.phase + t * 2.4).sin() * 1.5
            + (clock * 0.21 + kelp.x * 0.2).sin() * 1.1;
        let x = Terrain::frond_x(kelp, t) + sway * t.powf(1.4);
        map.dots(x, floor - kelp.height * t)
    };
    let shade = |t: f64, colour: Rgb| {
        let y = floor - kelp.height * t;
        let depth = scene.depth(y);
        let haze = if kelp.near { 0.04 } else { 0.26 };
        colour
            .scale(0.45 + 0.55 * scene.day.max(0.25))
            .blend(scene.water(depth), haze)
    };
    let dark = Palette::kelp_dark().blend(Palette::kelp_olive(), kelp.tone);
    let light = Palette::kelp().blend(Palette::kelp_light(), kelp.tone);
    let strength = if kelp.near { 0.70 } else { 0.55 };

    // The stem, thickest at the root, in short pieces so depth can tint it.
    let unit = map.unit();
    const PIECES: usize = 14;
    for p in 0..PIECES {
        let (t0, t1) = (p as f64 / PIECES as f64, (p + 1) as f64 / PIECES as f64);
        let (x0, y0) = at(t0);
        let (x1, y1) = at(t1);
        glyphs.line(x0, y0, x1, y1);
        if t0 < 0.75 {
            glyphs.line(x0 + 1.0, y0, x1 + 1.0, y1);
        }
        let colour = shade(t0, dark);
        glyphs.commit(colour, colour.scale(0.45), strength, Merge::Blend);
    }

    // Long tapering blades in alternating pairs, streaming up and outward.
    let spacing = 1.9;
    let count = (kelp.height / spacing) as usize;
    for b in 0..count {
        let t = (b as f64 + 1.2) / (count as f64 + 0.4);
        let side = if b % 2 == 0 { 1.0 } else { -1.0 };
        let flutter = (clock * 0.8 + kelp.phase * 2.0 + b as f64 * 1.3).sin();
        let length = (2.6 + 2.2 * (std::f64::consts::PI * (0.15 + 0.75 * t)).sin()) * unit;
        let length = length.min(kelp.height * unit * 0.28);
        let (rx, ry) = at(t.min(1.0));
        let spread = 0.62 + 0.12 * flutter;
        let tip = (
            rx + side * length * spread,
            ry - length * (0.78 - 0.14 * flutter * side),
        );
        // The control point bows the blade outward before it turns up.
        let bow = (rx + side * length * 0.56, ry - length * 0.08);
        let steps = (length * 1.8).ceil().max(4.0) as usize;
        let girth = (unit * 0.40).clamp(0.5, 2.6);
        for s in 0..=steps {
            let u = s as f64 / steps as f64;
            let v = 1.0 - u;
            let x = v * v * rx + 2.0 * u * v * bow.0 + u * u * tip.0;
            let y = v * v * ry + 2.0 * u * v * bow.1 + u * u * tip.1;
            let width = girth * (std::f64::consts::PI * (0.18 + 0.82 * u)).sin();
            glyphs.disc(x, y, width.max(0.45));
        }
        let tone = if b % 4 < 2 {
            light
        } else {
            dark.blend(light, 0.35)
        };
        let colour = shade(t, tone);
        glyphs.commit(colour, colour.scale(0.50), strength, Merge::Blend);
    }
}

pub fn anemones(scene: &Scene, map: &Map, glyphs: &mut Glyphs) {
    for a in &scene.world.terrain.anemones {
        draw_anemone(scene, map, glyphs, a);
    }
}

fn draw_anemone(scene: &Scene, map: &Map, glyphs: &mut Glyphs, a: &Anemone) {
    let unit = map.unit();
    let base_y = scene.world.terrain.floor_y(a.x) + 0.6 + 2.6 * a.tone.fract();
    let (bx, by) = map.dots(a.x, base_y);
    let lit = 0.45 + 0.55 * scene.day;
    let stalk = Palette::anemone_stalk().scale(lit);
    let arm = Palette::anemone()
        .blend(Palette::anemone_pale(), a.tone)
        .scale(lit);
    let height = a.size * unit * 0.62;
    let half = a.size * unit * 0.34;
    glyphs.region(bx, by - height * 0.5, half.max(height) + 1.0, |dx, dy| {
        dy.abs() <= height * 0.5 && dx.abs() <= half * (1.0 - 0.12 * (dy / height))
    });
    glyphs.commit(stalk, stalk.scale(0.6), 0.85, Merge::Cover);
    let arms = 7;
    for k in 0..arms {
        let f = f64::from(k) / f64::from(arms - 1) * 2.0 - 1.0;
        let wave = (scene.view.clock * 0.9 + a.phase + f64::from(k)).sin() * 0.22;
        let (x0, y0) = (bx + f * half * 0.9, by - height);
        let x1 = x0 + (f * 0.75 + wave) * a.size * unit * 0.55;
        let y1 = y0 - a.size * unit * (0.62 - 0.22 * f.abs());
        glyphs.line(x0, y0, x1, y1);
    }
    glyphs.commit(arm, arm.scale(0.40), 0.45, Merge::Blend);
}

/// Plankton and detritus as faint specks whose number follows the fields.
pub fn specks(scene: &Scene, map: &Map, pixels: &Pixels, glyphs: &mut Glyphs) {
    let world = scene.world;
    let capacity = world.config.plankton_capacity.max(0.01);
    let drift = scene.view.clock * 0.16;
    let floor_at = |x: f64| world.terrain.floor_y(x);
    let columns = (map.cols * 2) as i32;
    let rows = (map.rows * 4) as i32;
    // One candidate per 2x2 dot block keeps the stipple fine but sparse.
    for by in 0..rows / 2 {
        for bx in 0..columns / 2 {
            let pick = hash2(bx, by, 201);
            let ox = hash2(bx, by, 203) * 2.0;
            let oy = hash2(bx, by, 207) * 2.0;
            let bob = (drift + pick * 40.0).sin() * 1.2;
            let sx = f64::from(bx) * 2.0 + ox + bob;
            let sy = f64::from(by) * 2.0 + oy + bob * 0.4;
            let (x, y) = map.world(sx, sy);
            let floor = floor_at(x);
            if y < scene.shore(x) - 0.4 || y > floor + 0.5 {
                // Grains of sand and grit, in shades of what they lie on.
                let (gx, gy) = (f64::from(bx) * 2.0 + ox, f64::from(by) * 2.0 + oy);
                if pick < 0.075 {
                    let px = (gx as usize / 2).min(pixels.w - 1);
                    let py = (gy as usize / 2).min(pixels.h - 1);
                    let colour = pixels
                        .get(px, py)
                        .scale(if pick < 0.03 { 1.28 } else { 0.72 });
                    glyphs.dot(gx as i32, gy as i32);
                    glyphs.commit(colour, colour, 0.0, Merge::Blend);
                }
                continue;
            }
            if y < scene.line + 0.9 || y > floor - 0.2 {
                continue;
            }
            let p = world.plankton_at(x, y) / capacity;
            let d = world.detritus_at(x, y);
            let depth = scene.depth(y);
            if pick < (p * 0.20).min(0.14) {
                let glow = Palette::plankton().blend(Palette::biolume(), 1.0 - scene.day);
                let colour = scene.water(depth).blend(
                    glow,
                    0.30 + 0.28 * smoothstep(0.0, 0.8, p) + 0.2 * (1.0 - scene.day),
                );
                glyphs.dot(sx as i32, sy as i32);
                glyphs.commit(colour, colour, 0.0, Merge::Blend);
            } else if pick > 1.0 - (d * 0.16).min(0.10) {
                let colour = scene.water(depth).blend(Palette::litter_light(), 0.42);
                glyphs.dot(sx as i32, sy as i32);
                glyphs.commit(colour, colour, 0.0, Merge::Blend);
            }
        }
    }
}
