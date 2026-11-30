//! Everything behind the animals: beach, water, rocks and sea floor.
//!
//! The backdrop is computed per half-block pixel in world coordinates, so it is
//! the same scene at every terminal size.

use tidepool_core::{Rock, World};

use crate::canvas::Pixels;
use crate::colour::{Palette, Rgb};
use crate::noise::{bayer, caustic, fbm, hash2, smoothstep, value_noise};
use crate::pool::View;

/// Updates per second of the moving water, which is most of the picture.
const SWELL_RATE: f64 = 6.0;

/// Light and geometry shared by every pixel of one frame.
pub struct Scene<'a> {
    pub world: &'a World,
    pub view: &'a View<'a>,
    /// 0 at night, 1 in full daylight.
    pub day: f64,
    /// Warm low sun, strongest at dawn and dusk.
    pub dusk: f64,
    pub w: f64,
    pub h: f64,
    pub line: f64,
    /// Animation time of water and light, in coarse steps.
    swell: f64,
}

impl<'a> Scene<'a> {
    pub fn new(world: &'a World, view: &'a View<'a>) -> Self {
        let env = view.environment;
        let day = smoothstep(0.0, 0.55, env.light);
        let dusk = smoothstep(0.02, 0.22, env.light) * (1.0 - smoothstep(0.35, 0.85, env.light));
        Self {
            world,
            view,
            day,
            dusk,
            w: world.config.world_width,
            h: world.config.world_height,
            line: env.water_line,
            swell: (view.clock * SWELL_RATE).floor() / SWELL_RATE,
        }
    }

    /// The shoreline undulates and breathes a little.
    pub fn shore(&self, x: f64) -> f64 {
        self.line
            + 0.34 * (x * 0.23 + self.swell * 0.45).sin()
            + 0.18 * (x * 0.61 - self.swell * 0.7).sin()
            + 0.5 * (value_noise(x * 0.16, 0.0, 41) - 0.5)
    }

    pub fn depth(&self, y: f64) -> f64 {
        ((y - self.line) / (self.h * 0.92 - self.line)).clamp(0.0, 1.0)
    }

    /// Colour of open water, also used to push distant things back.
    pub fn water(&self, depth: f64) -> Rgb {
        let stops = [
            (0.0, Palette::surface()),
            (0.16, Palette::shallow()),
            (0.42, Palette::mid()),
            (0.75, Palette::low()),
            (1.0, Palette::deep()),
        ];
        let mut colour = stops[4].1;
        for pair in stops.windows(2) {
            let ((a, from), (b, to)) = (pair[0], pair[1]);
            if depth <= b {
                colour = from.blend(to, smoothstep(a, b, depth));
                break;
            }
        }
        let night = colour.scale(0.42).blend(Rgb::from_hex(0x0a1430), 0.35);
        colour = night.blend(colour, 0.12 + 0.88 * self.day);
        colour.blend(Palette::dusk(), self.dusk * 0.30 * (1.0 - depth).powi(3))
    }

    fn caustic_at(&self, x: f64, y: f64) -> f64 {
        caustic(
            (x * 0.21).rem_euclid(std::f64::consts::TAU),
            (y * 0.30).rem_euclid(std::f64::consts::TAU),
            self.swell * 0.32 + 23.0,
        )
    }

    fn water_pixel(&self, x: f64, y: f64) -> Rgb {
        let depth = self.depth(y);
        let mut colour = self.water(depth);

        // Slanted shafts of light that fan out and fade with depth.
        let along = x + (y - self.line) * 0.42;
        let slow = self.swell * 0.06;
        let shaft = value_noise(along * 0.17 + slow, slow * 0.5, 61)
            * value_noise(along * 0.43 - slow * 1.6, 3.0, 67);
        let shaft = smoothstep(0.26, 0.72, shaft) * (-2.1 * depth).exp();
        let glow = Palette::foam().blend(Palette::dusk(), self.dusk * 0.6);
        colour = colour.blend(glow, shaft * 0.40 * (0.15 + 0.85 * self.day));

        // Caustic filaments just under the surface.
        let near_surface = (-4.2 * depth).exp();
        let net = self.caustic_at(x, y) * near_surface;
        colour = colour.blend(glow, net * 0.85 * (0.12 + 0.88 * self.day));

        // Cloudiness of plankton blooms.
        let bloom = self.world.plankton_at(x, y) / self.world.config.plankton_capacity.max(0.01);
        colour = colour.blend(
            Palette::bloom(),
            (bloom * 0.45).min(0.22) * (0.3 + 0.7 * self.day),
        );

        let murk = fbm(x * 0.09 + slow, y * 0.14, 71) - 0.5;
        colour = colour.scale(1.0 + murk * 0.22);

        // Foam lace along the waterline.
        let below = y - self.shore(x);
        if below < 1.6 {
            let lace = value_noise(x * 0.9 + self.swell * 0.5, y * 1.6, 73);
            let foam = smoothstep(1.6, 0.0, below) * smoothstep(0.30, 0.80, lace);
            let crest = smoothstep(0.55, 0.1, below.abs());
            let tone = Palette::foam().scale(0.35 + 0.65 * self.day.max(self.dusk));
            colour = colour.blend(tone, (foam * 0.50 + crest * 0.22).min(0.60));
        }
        colour
    }

    fn beach_pixel(&self, x: f64, y: f64) -> Rgb {
        let above = self.shore(x) - y;
        let grain = fbm(x * 0.55, y * 0.8, 5);
        let fine = value_noise(x * 2.6, y * 3.1, 6);
        let ripple = (y * 2.1 + x * 0.16 + fbm(x * 0.12, y * 0.2, 9) * 7.0).sin();
        let mut colour = Palette::sand()
            .blend(Palette::sand_light(), smoothstep(0.5, 6.0, above) * 0.65)
            .scale(0.86 + 0.20 * grain + 0.08 * fine + 0.035 * ripple);
        // Sand stays dark and glossy where the last wave reached.
        let wet = smoothstep(2.3, 0.2, above + 1.1 * (value_noise(x * 0.3, 2.0, 8) - 0.5));
        colour = colour.blend(Palette::wet_sand(), wet * 0.85);
        let sheen = smoothstep(0.9, 0.1, above) * 0.22;
        colour = colour.blend(self.water(0.0), sheen);
        colour = self.pebbles(colour, x, y, 4.6, 0.26, 91);
        self.lit(colour)
    }

    /// Scattered round stones, shaded from the upper left.
    fn pebbles(&self, under: Rgb, x: f64, y: f64, spacing: f64, share: f64, seed: u32) -> Rgb {
        let (gx, gy) = ((x / spacing).floor(), (y / spacing).floor());
        let mut colour = under;
        for oy in -1..=1 {
            for ox in -1..=1 {
                let (cx, cy) = (gx as i32 + ox, gy as i32 + oy);
                if hash2(cx, cy, seed) > share {
                    continue;
                }
                let px = (f64::from(cx) + hash2(cx, cy, seed + 1)) * spacing;
                let py = (f64::from(cy) + hash2(cx, cy, seed + 2)) * spacing;
                let r = spacing * (0.17 + 0.17 * hash2(cx, cy, seed + 3));
                let (dx, dy) = ((x - px) / r, (y - py) / (r * 0.75));
                let d = dx * dx + dy * dy;
                if d < 1.0 {
                    let tone = hash2(cx, cy, seed + 4);
                    let stone = Palette::rock()
                        .blend(Palette::rock_warm(), tone)
                        .scale(1.05 - 0.28 * (dx * 0.5 + dy * 0.85));
                    colour = colour.blend(stone, smoothstep(1.0, 0.6, d));
                } else if d < 1.9 && dy > 0.0 {
                    colour = colour.scale(0.86);
                }
            }
        }
        colour
    }

    fn lit(&self, colour: Rgb) -> Rgb {
        let night = colour.scale(0.30).blend(Rgb::from_hex(0x111a33), 0.30);
        let warm = colour.blend(Palette::dusk(), self.dusk * 0.20);
        night.blend(warm, 0.12 + 0.88 * self.day.max(self.dusk * 0.8))
    }

    /// Light that reaches something on the bottom.
    fn submerged(&self, colour: Rgb, depth: f64, veil: f64) -> Rgb {
        colour
            .scale(0.36 + 0.64 * self.day)
            .blend(self.water(depth), veil)
    }

    fn floor_pixel(&self, x: f64, y: f64, floor: f64) -> Rgb {
        let below = y - floor;
        let grain = fbm(x * 0.6, y * 0.9, 23);
        let fine = value_noise(x * 2.9, y * 3.4, 24);
        let warp = fbm(x * 0.10, y * 0.22, 27) * 9.0;
        let ripple = (below * 2.5 + x * 0.22 + warp).sin();
        let mut colour = Palette::sand()
            .blend(
                Palette::wet_sand(),
                0.10 + 0.40 * smoothstep(0.0, 4.0, below),
            )
            .scale(0.80 + 0.24 * grain + 0.07 * fine + 0.06 * ripple);
        // A lit crest where the sand meets the water.
        colour = colour.blend(Palette::sand_light(), smoothstep(0.9, 0.0, below) * 0.35);
        colour = self.pebbles(colour, x, y, 4.2, 0.30, 131);
        let net = self.caustic_at(x, y * 1.7) * smoothstep(5.0, 0.0, below);
        colour = colour.blend(Palette::foam(), net * 0.55 * self.day);
        // Detritus darkens the sand it settles on.
        let litter = self.world.detritus_at(x, floor - 0.5);
        colour = colour.blend(Palette::litter(), (litter * 0.06).min(0.18));
        self.submerged(colour, 0.9, 0.14 + 0.16 * smoothstep(0.0, 4.5, below))
    }

    fn rock_shadow(&self, rock: &Rock, x: f64, y: f64) -> f64 {
        let base = self.rock_base(rock);
        let dx = (x - rock.x - 0.6) / (rock.radius_x * 1.12);
        let dy = (y - base - rock.radius_y * 0.36) / 1.1;
        1.0 - 0.45 * smoothstep(1.0, 0.2, dx * dx + dy * dy)
    }

    fn rock_base(&self, rock: &Rock) -> f64 {
        self.world.terrain.floor_y(rock.x) + rock.radius_y * 0.1 + 1.8 * rock.tone
    }

    /// The rim of the pool: rough rock on both sides.
    fn wall(&self, x: f64, y: f64) -> Option<Rgb> {
        let edge = x.min(self.w - x);
        let depth = self.depth(y);
        let reach = 0.4
            + 2.6 * fbm(y * 0.16, if x < self.w * 0.5 { 2.0 } else { 9.0 }, 7)
            + 1.6 * depth.powi(3)
            + 1.4 * smoothstep(0.1, 0.0, depth);
        if edge >= reach {
            return None;
        }
        let texture = fbm(x * 0.8, y * 0.55, 11);
        let inward = edge / reach;
        let rock = Palette::rock_dark()
            .blend(Palette::rock(), texture)
            .blend(Palette::rock_warm(), 0.25 * value_noise(x, y * 0.4, 13))
            .scale(0.72 + 0.45 * inward * (0.6 + 0.4 * texture));
        let algae = smoothstep(0.52, 0.8, fbm(x * 0.5 + 40.0, y * 0.4, 17));
        let rock = rock.blend(Palette::algae(), algae * 0.5);
        Some(if y < self.shore(x) {
            self.lit(rock)
        } else {
            self.submerged(rock, depth, 0.30 + 0.2 * depth)
        })
    }

    fn rock_pixel(&self, rock: &Rock, x: f64, y: f64) -> Option<Rgb> {
        let base = self.rock_base(rock);
        if (x - rock.x).abs() > rock.radius_x * 1.15 || (y - base).abs() > rock.radius_y * 1.15 {
            return None;
        }
        let wobble = 1.0 + 0.22 * (fbm(x * 0.45 + rock.tone * 50.0, y * 0.45, 151) - 0.5);
        let dx = (x - rock.x) / (rock.radius_x * wobble);
        let dy = (y - base) / (rock.radius_y * wobble);
        let d = dx * dx + dy * dy;
        if d >= 1.0 || dy > 0.35 {
            // Half buried: the sand just below it lies in shadow.
            return None;
        }
        let height = (1.0 - d).sqrt();
        let light = (0.62 * height - 0.55 * dy - 0.25 * dx).clamp(0.0, 1.2);
        let texture = fbm(x * 0.9, y * 1.1, 157);
        let crack = smoothstep(0.06, 0.0, (fbm(x * 0.4, y * 0.5, 163) - 0.5).abs());
        let mut colour = Palette::rock_dark()
            .blend(Palette::rock(), rock.tone * 0.5 + 0.5)
            .blend(Palette::rock_warm(), (1.0 - rock.tone) * 0.5)
            .scale(0.55 + 0.95 * light)
            .scale(0.80 + 0.40 * texture)
            .scale(1.0 - 0.30 * crack);
        let moss = smoothstep(-0.05, -0.75, dy) * smoothstep(0.35, 0.62, texture);
        colour = colour.blend(Palette::algae(), moss * 0.65);
        let net = self.caustic_at(x, y * 1.4) * light;
        colour = colour.blend(Palette::foam(), net * 0.40 * self.day);
        Some(self.submerged(colour, self.depth(y), 0.14))
    }

    pub fn paint(&self, cols: usize, rows: usize) -> Pixels {
        let mut pixels = Pixels::new(cols, rows);
        let terrain = &self.world.terrain;
        let mut rocks: Vec<&Rock> = terrain.rocks.iter().collect();
        rocks.sort_by(|a, b| b.radius_x.total_cmp(&a.radius_x));
        for px in 0..pixels.w {
            let x = (px as f64 + 0.5) / pixels.w as f64 * self.w;
            let floor = terrain.floor_y(x);
            let shore = self.shore(x);
            for py in 0..pixels.h {
                let y = (py as f64 + 0.5) / pixels.h as f64 * self.h;
                let mut colour = self.wall(x, y).unwrap_or_else(|| {
                    if y < shore {
                        self.beach_pixel(x, y)
                    } else if y > floor {
                        self.floor_pixel(x, y, floor)
                    } else {
                        self.water_pixel(x, y)
                    }
                });
                for rock in &rocks {
                    if let Some(c) = self.rock_pixel(rock, x, y) {
                        colour = c;
                    } else if y > floor {
                        colour = colour.scale(self.rock_shadow(rock, x, y));
                    }
                }
                pixels.set(px, py, steady(colour, px, py));
            }
        }
        pixels
    }
}

/// Round to a coarser level with a fixed dither.  Gradients keep their shape,
/// but a pixel only changes when its colour has really moved, which keeps the
/// terminal traffic of an animated frame down.
fn steady(colour: Rgb, x: usize, y: usize) -> Rgb {
    const STEP: f64 = 3.0;
    let threshold = bayer(x, y);
    let level = |v: u8| ((f64::from(v) / STEP + threshold).round() * STEP).clamp(0.0, 255.0) as u8;
    Rgb::new(level(colour.r), level(colour.g), level(colour.b))
}
