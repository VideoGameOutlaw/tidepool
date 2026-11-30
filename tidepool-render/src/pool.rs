//! The pool scene: backdrop, flora and fauna composed into a screen region.

use std::collections::HashMap;

use tidepool_core::{Environment, World};

use crate::backdrop::Scene;
use crate::canvas::Glyphs;
use crate::fauna::{self, Pose};
use crate::flora;
use crate::screen::{Rect, Screen};

/// Where the previous tick left every animal, by id.
pub type Poses = HashMap<u64, Pose>;

/// Presentation state that is not part of the simulation.
pub struct View<'a> {
    pub environment: Environment,
    /// Seconds of animation, for swaying kelp and moving light.
    pub clock: f64,
    /// Positions before the latest tick, with the fraction of the way from
    /// them to the current ones.
    pub previous: Option<(&'a Poses, f64)>,
    /// Id of the animal to mark.
    pub followed: Option<u64>,
}

impl View<'_> {
    /// A still view of the world as it is now.
    pub fn still(world: &World) -> View<'static> {
        View {
            environment: Environment::at(&world.config, world.tick as f64),
            clock: world.tick as f64 * 0.25,
            previous: None,
            followed: None,
        }
    }
}

/// World to subpixel mapping.
#[derive(Clone, Copy, Debug)]
pub struct Map {
    pub cols: usize,
    pub rows: usize,
    scale_x: f64,
    scale_y: f64,
}

impl Map {
    pub fn new(world: &World, cols: usize, rows: usize) -> Self {
        Self {
            cols,
            rows,
            scale_x: cols as f64 * 2.0 / world.config.world_width,
            scale_y: rows as f64 * 4.0 / world.config.world_height,
        }
    }

    /// Dot coordinates of a world position.
    pub fn dots(&self, x: f64, y: f64) -> (f64, f64) {
        (x * self.scale_x, y * self.scale_y)
    }

    /// World position of a dot.
    pub fn world(&self, sx: f64, sy: f64) -> (f64, f64) {
        (sx / self.scale_x, sy / self.scale_y)
    }

    /// Dots per world unit, the same on both axes so shapes keep their form.
    pub fn unit(&self) -> f64 {
        (self.scale_x * self.scale_y)
            .sqrt()
            .min(self.scale_x * 1.15)
    }
}

pub fn paint_pool(screen: &mut Screen, rect: Rect, world: &World, view: &View) {
    if rect.w == 0 || rect.h == 0 {
        return;
    }
    let scene = Scene::new(world, view);
    let map = Map::new(world, rect.w, rect.h);
    let pixels = scene.paint(rect.w, rect.h);
    let mut glyphs = Glyphs::new(rect.w, rect.h);

    flora::specks(&scene, &map, &pixels, &mut glyphs);
    flora::kelp(&scene, &map, &mut glyphs, false);
    flora::anemones(&scene, &map, &mut glyphs);

    // Small animals in front, so that a hunter does not hide its prey.
    let mut order: Vec<usize> = (0..world.creatures.len()).collect();
    order.sort_by(|&a, &b| {
        world.creatures[b]
            .body_mass()
            .total_cmp(&world.creatures[a].body_mass())
            .then(a.cmp(&b))
    });
    let mut marked = None;
    for i in order {
        let c = &world.creatures[i];
        let now = Pose::of(c);
        let pose = match view.previous {
            Some((poses, t)) => poses.get(&c.id).map_or(now, |&p| Pose::between(p, now, t)),
            None => now,
        };
        if view.followed == Some(c.id) {
            let lift = fauna::standing(&scene, c, pose);
            let at = Pose {
                y: pose.y + lift,
                ..pose
            };
            marked = Some((at, fauna::half_length(c)));
        }
        fauna::draw(&scene, &map, &mut glyphs, c, pose);
    }
    flora::kelp(&scene, &map, &mut glyphs, true);
    if let Some((pose, half)) = marked {
        fauna::reticle(&map, &mut glyphs, pose, half);
    }
    glyphs.compose(&pixels, screen, rect.x, rect.y);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colour::Rgb;
    use tidepool_core::{Config, Creature, Genome, Rng};

    const W: usize = 120;
    const H: usize = 40;

    fn empty() -> World {
        let config = Config {
            initial_creatures: 0,
            initial_plankton: 0.0,
            ..Config::default()
        };
        let mut world = World::new(config, 5);
        world.tick = 62; // early afternoon, high tide
        world
    }

    fn paint(world: &World, clock: f64) -> Screen {
        let mut screen = Screen::new(W, H);
        let mut view = View::still(world);
        view.clock = clock;
        paint_pool(&mut screen, Rect::new(0, 0, W, H), world, &view);
        screen
    }

    fn row_luminance(screen: &Screen, y: usize) -> f64 {
        let row = &screen.cells[y * W + 12..(y + 1) * W - 12];
        row.iter()
            .map(|c| {
                let top = if c.ch == '▀' { c.fg } else { c.bg };
                top.blend(c.bg, 0.5).luminance()
            })
            .sum::<f64>()
            / row.len() as f64
    }

    fn dots(screen: &Screen) -> u32 {
        screen
            .cells
            .iter()
            .filter(|c| ('\u{2801}'..='\u{28ff}').contains(&c.ch))
            .map(|c| (c.ch as u32 - 0x2800).count_ones())
            .sum()
    }

    #[test]
    fn water_darkens_smoothly_with_depth() {
        let screen = paint(&empty(), 0.0);
        let rows: Vec<f64> = (5..30).map(|y| row_luminance(&screen, y)).collect();
        assert!(rows[0] > 2.0 * rows[24], "{} {}", rows[0], rows[24]);
        for pair in rows.windows(2) {
            assert!((pair[0] - pair[1]).abs() < 0.07, "a band edge: {pair:?}");
        }
    }

    #[test]
    fn beach_is_smooth_and_small_at_high_tide() {
        let world = empty();
        let line = View::still(&world).environment.water_line / world.config.world_height;
        assert!(line < 0.15, "beach takes {line}");
        let screen = paint(&world, 0.0);
        let (top, next) = (row_luminance(&screen, 0), row_luminance(&screen, 1));
        // Sand only darkens toward the water; a stripe would reverse.
        assert!(top >= next && top - next < 0.15, "{top} {next}");
        // Apart from pebble edges, both halves of a cell are one texture.
        let smooth = (20..100)
            .map(|x| screen.get(x, 0).unwrap())
            .filter(|c| c.ch != '▀' || (c.fg.luminance() - c.bg.luminance()).abs() < 0.12)
            .count();
        assert!(smooth >= 72, "only {smooth} of 80 cells are smooth");
    }

    #[test]
    fn sea_floor_is_continuous() {
        let screen = paint(&empty(), 0.0);
        let mut sandy = 0;
        for x in 8..W - 8 {
            for y in H - 2..H {
                let c = screen.get(x, y).unwrap();
                // Pebbles may be grey, but nothing shows the dark water through.
                assert!(c.bg.luminance() > 0.12, "a hole at {x},{y}: {:?}", c.bg);
                sandy += usize::from(c.bg.r > c.bg.b);
            }
        }
        assert!(sandy > (W - 16) * 2 * 8 / 10, "only {sandy} sandy cells");
    }

    #[test]
    fn specks_follow_the_plankton_field() {
        let mut world = empty();
        let bare = dots(&paint(&world, 0.0));
        world.plankton.fill(0.2);
        let some = dots(&paint(&world, 0.0));
        world.plankton.fill(0.6);
        let many = dots(&paint(&world, 0.0));
        assert!(
            some > bare + 60 && many > some + 100,
            "{bare} {some} {many}"
        );
    }

    #[test]
    fn kelp_sways_and_has_two_greens() {
        let world = empty();
        let a = paint(&world, 0.0);
        let b = paint(&world, 2.0);
        let moved = a.cells.iter().zip(&b.cells).filter(|(p, q)| p.ch != q.ch);
        assert!(moved.count() > 60);
        let greens: std::collections::HashSet<Rgb> = a
            .cells
            .iter()
            .filter(|c| c.ch >= '\u{2801}' && c.fg.g > c.fg.r && c.fg.g > c.fg.b)
            .map(|c| c.fg)
            .collect();
        assert!(greens.len() > 8, "only {} greens", greens.len());
    }

    fn portrait(diet: f64, benthic: f64, heading: f64) -> Glyphs {
        let mut genome = Genome::random(&mut Rng::new(3));
        genome.diet = diet;
        genome.benthic = benthic;
        let c = Creature::new(0, 0, 0.0, 0.0, heading, genome, 1.0);
        let mut glyphs = Glyphs::new(20, 10);
        fauna::draw_shape(&mut glyphs, &c, 19.5, 19.5, 14.0, heading, 0.0);
        let ink = Rgb::new(9, 9, 9);
        glyphs.commit(ink, ink, 0.0, crate::canvas::Merge::Cover);
        glyphs
    }

    fn mass(g: &Glyphs, left: bool) -> u32 {
        (0..10)
            .flat_map(|y| (0..20).map(move |x| (x, y)))
            .filter(|&(x, _)| (x < 10) == left)
            .map(|(x, y)| g.mask(x, y).count_ones())
            .sum()
    }

    #[test]
    fn fish_face_the_way_they_swim() {
        // The body is heavier ahead of the middle than the narrow tail stem.
        let east = portrait(1.0, 0.0, 0.0);
        let west = portrait(1.0, 0.0, std::f64::consts::PI);
        assert!(mass(&east, false) > mass(&east, true));
        assert!(mass(&west, true) > mass(&west, false));
    }

    #[test]
    fn guilds_have_different_silhouettes() {
        let print = |d, b| -> Vec<u8> {
            let g = portrait(d, b, 0.0);
            (0..200).map(|i| g.mask(i % 20, i / 20)).collect()
        };
        let shapes = [
            print(1.0, 0.0),
            print(1.0, 1.0),
            print(0.0, 0.0),
            print(-1.0, 0.0),
        ];
        for i in 0..4 {
            for j in 0..i {
                let differ: u32 = shapes[i]
                    .iter()
                    .zip(&shapes[j])
                    .map(|(a, b)| (a ^ b).count_ones())
                    .sum();
                assert!(differ > 40, "guilds {i} and {j} look alike ({differ})");
            }
        }
    }

    #[test]
    fn poses_interpolate_the_short_way_round() {
        let a = Pose {
            x: 0.0,
            y: 0.0,
            heading: 3.0,
        };
        let b = Pose {
            x: 2.0,
            y: 4.0,
            heading: -3.0,
        };
        let mid = Pose::between(a, b, 0.5);
        assert_eq!((mid.x, mid.y), (1.0, 2.0));
        assert!((mid.heading - std::f64::consts::PI).abs() < 1e-9);
        assert_eq!(Pose::between(a, b, 0.0), a);
    }
}
