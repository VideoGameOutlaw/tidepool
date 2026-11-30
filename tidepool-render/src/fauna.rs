//! Animal shapes, drawn from their genes as filled braille silhouettes.
//!
//! Each body plan is an implicit shape in body coordinates: `u` runs from -1 at
//! the tail to +1 at the nose and `v` is lateral with the back at negative `v`,
//! both in units of half the body length.

use tidepool_core::{Creature, Guild};

use crate::backdrop::Scene;
use crate::canvas::{Glyphs, Merge};
use crate::colour::{species_colour, Palette, Rgb};
use crate::pool::Map;

/// Where an animal is drawn, after interpolation between ticks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub heading: f64,
}

impl Pose {
    pub fn of(c: &Creature) -> Self {
        Self {
            x: c.x,
            y: c.y,
            heading: c.heading,
        }
    }

    /// Blend two poses, turning the short way round.
    pub fn between(a: Pose, b: Pose, t: f64) -> Pose {
        Pose {
            x: a.x + (b.x - a.x) * t,
            y: a.y + (b.y - a.y) * t,
            heading: a.heading + Creature::wrap_heading(b.heading - a.heading) * t,
        }
    }
}

/// The colour an animal is drawn in: its species' colour, varied a little by
/// the individual's own pigment genes.
pub fn animal_colour(scene_world: &tidepool_core::World, c: &Creature) -> Rgb {
    let species = scene_world
        .phylogeny
        .get(c.species_id)
        .map_or(c.genome.colour, |s| s.colour);
    let own = c.genome.colour;
    let pigment = (own[0] + own[1] + own[2]) / 3.0;
    species_colour(species).scale(0.90 + 0.20 * pigment)
}

/// Half body length in world units.
pub fn half_length(c: &Creature) -> f64 {
    let base = 0.74 + 0.80 * c.body_mass().sqrt();
    match c.genome.guild() {
        Guild::Predator => base * 1.28,
        Guild::Scavenger => base * 0.86,
        _ => base,
    }
}

pub fn draw(scene: &Scene, map: &Map, glyphs: &mut Glyphs, c: &Creature, pose: Pose) {
    let half = (half_length(c) * map.unit()).max(3.0);
    let (cx, cy) = map.dots(pose.x, pose.y + standing(scene, c, pose));
    let lit = 0.62 + 0.38 * scene.day;
    let colour = animal_colour(scene.world, c).scale(lit);
    let haze = scene.water(scene.depth(pose.y));
    let colour = colour.blend(haze, 0.06);
    draw_shape(glyphs, c, cx, cy, half, pose.heading, scene.view.clock);
    glyphs.commit(colour, colour.scale(0.50), 0.85, Merge::Cover);
}

/// The sea floor is a sloping plane seen from the side.  Bottom dwellers near it
/// are drawn at their own distance up the slope, so a crowd spreads out.
pub fn standing(scene: &Scene, c: &Creature, pose: Pose) -> f64 {
    let floor = scene.world.terrain.floor_y(pose.x);
    let near = (1.0 - (floor - pose.y) / 3.0).clamp(0.0, 1.0);
    let lane = (c.id.wrapping_mul(0x9e37_79b9) >> 7) % 100;
    let depth = if c.genome.guild() == Guild::Scavenger {
        3.6
    } else {
        1.2
    };
    near * depth * lane as f64 / 100.0
}

/// Draw a body plan into the pending object of a layer.
pub fn draw_shape(
    glyphs: &mut Glyphs,
    c: &Creature,
    cx: f64,
    cy: f64,
    half: f64,
    heading: f64,
    clock: f64,
) {
    let phase = clock * (2.5 + 3.0 * c.genome.speed) + c.id as f64 * 1.7;
    match c.genome.guild() {
        Guild::Scavenger => crab(glyphs, c, cx, cy, half, heading, phase),
        guild => {
            // Vertical travel is drawn foreshortened so that bodies stay level.
            let (sin, cos) = heading.sin_cos();
            let (sin, cos) = (
                sin * 0.75,
                if cos.abs() < 0.2 {
                    0.2_f64.copysign(cos)
                } else {
                    cos
                },
            );
            let norm = sin.hypot(cos);
            let (sin, cos) = (sin / norm, cos / norm);
            // Keep the back upward whichever way the animal swims.
            let up = cos.signum();
            let plan = Fish::of(c, guild);
            glyphs.region(cx, cy, half * 1.25 + 1.0, |dx, dy| {
                let u = (dx * cos + dy * sin) / half;
                let v = (-dx * sin + dy * cos) * up / half;
                // The tail beats; the head stays still.
                let sway = (phase + u * 2.2).sin() * 0.16 * (0.7 - u).max(0.0);
                plan.inside(u, v - sway)
            });
            if half >= 3.6 {
                let (eu, ev) = plan.eye;
                let ex = cx + (eu * cos - ev * up * sin) * half;
                let ey = cy + (eu * sin + ev * up * cos) * half;
                glyphs.hole(ex.round() as i32, ey.round() as i32);
            }
            if plan.stripes && half >= 7.0 {
                let gap = (half * 0.42).max(2.4);
                let mut s = -0.22 * half;
                while s < 0.34 * half {
                    for k in -1..=1 {
                        let l = f64::from(k) * (half * 0.13).max(1.0);
                        let x = cx + s * cos - l * up * sin;
                        let y = cy + s * sin + l * up * cos;
                        glyphs.hole(x.round() as i32, y.round() as i32);
                    }
                    s += gap;
                }
            }
        }
    }
}

struct Fish {
    depth: f64,
    nose: f64,
    tail: f64,
    fin: f64,
    fin_at: f64,
    mouth: bool,
    feelers: bool,
    stripes: bool,
    eye: (f64, f64),
}

impl Fish {
    fn of(c: &Creature, guild: Guild) -> Self {
        // Fast animals are slimmer with a wider tail.
        let pace = (c.genome.speed / 1.4).clamp(0.2, 1.2);
        // A marking every member of a species shares.
        let stripes = c.species_id % 3 == 1;
        match guild {
            Guild::Predator => Self {
                depth: 0.33 - 0.06 * pace,
                nose: 0.62,
                tail: 0.46 + 0.10 * pace,
                fin: 0.34,
                fin_at: 0.06,
                mouth: true,
                feelers: false,
                stripes: false,
                eye: (0.52, -0.10),
            },
            Guild::Omnivore => Self {
                depth: 0.40,
                nose: 1.1,
                tail: 0.30,
                fin: 0.16,
                fin_at: -0.1,
                mouth: false,
                feelers: true,
                stripes,
                eye: (0.50, -0.12),
            },
            _ => Self {
                depth: 0.54 - 0.12 * pace,
                nose: 0.95,
                tail: 0.40 + 0.08 * pace,
                fin: 0.20,
                fin_at: 0.0,
                mouth: false,
                feelers: false,
                stripes,
                eye: (0.48, -0.13),
            },
        }
    }

    fn inside(&self, u: f64, v: f64) -> bool {
        // Body: an ellipse from -0.62 to 1 with a sharpened nose.
        let along = (u - 0.19) / 0.81;
        if along.abs() <= 1.0 {
            let mut girth = self.depth * (1.0 - along * along).sqrt();
            if along > 0.0 {
                girth *= (1.0 - along).powf(1.0 - self.nose.min(1.0)).max(0.35);
            }
            let jaw = self.mouth && u > 0.66 && (v - 0.05).abs() < 0.045;
            if v.abs() <= girth.max(0.05) && !jaw {
                return true;
            }
        }
        // Forked tail.
        if (-1.0..=-0.48).contains(&u) {
            let spread = (-0.48 - u) / 0.52;
            let outer = 0.09 + self.tail * spread;
            let notch = (spread - 0.55).max(0.0) * 0.55;
            if v.abs() <= outer && v.abs() >= notch {
                return true;
            }
        }
        // Back fin: a swept triangle.
        let f = u - self.fin_at;
        if (-0.34..=0.22).contains(&f) {
            let rise = self.depth * 0.85 + self.fin * (0.22 - f).min(f + 0.34).max(0.0) / 0.28;
            if v < 0.0 && -v <= rise {
                return true;
            }
        }
        // Trailing belly fin.
        let b = u - 0.12;
        if (-0.30..=0.0).contains(&b) && v > 0.0 && v <= self.depth * 0.7 + 0.7 * -b {
            return true;
        }
        self.feelers && (0.75..=1.35).contains(&u) && (v.abs() - (u - 0.7) * 0.45).abs() < 0.07
    }
}

/// A crab: domed shell, six legs that step in turn, two claws and eye stalks.
fn crab(glyphs: &mut Glyphs, c: &Creature, cx: f64, cy: f64, half: f64, heading: f64, phase: f64) {
    let shell_w = half * 0.62;
    let shell_h = half * 0.46;
    let face = if heading.cos() >= 0.0 { 1.0 } else { -1.0 };
    let step = |k: f64| (phase + k * 2.1).sin() * 0.13;
    for side in [-1.0, 1.0] {
        for k in 0..3 {
            let k = f64::from(k);
            let x0 = cx + side * shell_w * (0.45 + 0.22 * k);
            let y0 = cy + shell_h * 0.25;
            let knee_x = cx + side * half * (0.66 + 0.15 * k);
            let knee_y = cy - half * (0.02 + 0.06 * k);
            let foot_x = knee_x + side * half * (0.16 + step(k + side));
            let foot_y = cy + half * (0.58 - 0.05 * k);
            glyphs.line(x0, y0, knee_x, knee_y);
            glyphs.line(knee_x, knee_y, foot_x, foot_y);
        }
        // Claws; the leading one is larger.
        let size = if side == face { 0.24 } else { 0.17 };
        let reach = half * (0.92 + step(side * 2.0));
        let (claw_x, claw_y) = (cx + side * reach * 0.78, cy - half * 0.46);
        glyphs.line(
            cx + side * shell_w * 0.8,
            cy - shell_h * 0.1,
            claw_x,
            claw_y,
        );
        glyphs.disc(claw_x, claw_y, (half * size).max(0.8));
        if half >= 4.0 {
            glyphs.hole(
                (claw_x + side * half * 0.10).round() as i32,
                (claw_y - half * 0.16).round() as i32,
            );
        }
        // Eye stalks.
        let ex = cx + side * half * 0.22;
        glyphs.line(ex, cy - shell_h * 0.6, ex, cy - shell_h * 1.25);
    }
    // A flat-bottomed dome.
    glyphs.region(cx, cy, shell_w + 1.0, |dx, dy| {
        let squash = if dy < 0.0 { shell_h } else { shell_h * 0.62 };
        (dx / shell_w).powi(2) + (dy / squash).powi(2) <= 1.0
    });
    if half >= 4.5 && c.species_id.is_multiple_of(2) {
        glyphs.hole(cx.round() as i32, (cy - shell_h * 0.3).round() as i32);
        glyphs.hole((cx - half * 0.3).round() as i32, cy.round() as i32);
        glyphs.hole((cx + half * 0.3).round() as i32, cy.round() as i32);
    }
}

/// Corner brackets around the followed animal.
pub fn reticle(map: &Map, glyphs: &mut Glyphs, pose: Pose, half: f64) {
    let (cx, cy) = map.dots(pose.x, pose.y);
    let r = (half * map.unit()).max(3.0) * 1.25 + 2.0;
    let arm = (r * 0.38).max(2.0);
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let (x, y) = (cx + sx * r, cy + sy * r);
        glyphs.line(x, y, x - sx * arm, y);
        glyphs.line(x, y, x, y - sy * arm);
    }
    glyphs.commit(Palette::accent(), Palette::accent(), 0.0, Merge::Blend);
}
