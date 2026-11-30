//! The phylogeny panel: lineages drawn against time.

use tidepool_core::{Species, World};

use crate::colour::{species_colour, Palette};
use crate::panels::{frame, truncate};
use crate::screen::{Rect, Screen};

/// One row of the tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: usize,
    /// Row index of the parent, when it is shown.
    pub parent: Option<usize>,
}

/// Choose and order the lineages to show in `rows` lines.
///
/// Living species and their ancestors come first, then the extinct lineages
/// that were once most numerous.  Within a parent the latest daughter is drawn
/// nearest to it, so branch lines never cross lineages.
pub fn layout(species: &[Species], rows: usize) -> Vec<Row> {
    let mut ranked: Vec<&Species> = species.iter().collect();
    ranked.sort_by_key(|s| (!s.is_alive(), std::cmp::Reverse(s.peak_population), s.id));
    let mut shown = std::collections::BTreeSet::new();
    for s in ranked {
        // Adding a lineage also adds the ancestors that connect it.
        let mut chain = vec![s.id];
        let mut current = s.parent;
        while let Some(id) = current {
            if shown.contains(&id) || chain.contains(&id) {
                break;
            }
            chain.push(id);
            current = species.iter().find(|p| p.id == id).and_then(|p| p.parent);
        }
        chain.retain(|id| !shown.contains(id));
        if shown.len() + chain.len() <= rows {
            shown.extend(chain);
        }
    }
    let mut out = Vec::new();
    let roots = species
        .iter()
        .filter(|s| shown.contains(&s.id) && s.parent.is_none_or(|p| !shown.contains(&p)));
    for root in roots {
        place(root, None, species, &shown, &mut out);
    }
    out
}

fn place(
    s: &Species,
    parent: Option<usize>,
    species: &[Species],
    shown: &std::collections::BTreeSet<usize>,
    out: &mut Vec<Row>,
) {
    let row = out.len();
    out.push(Row { id: s.id, parent });
    let mut children: Vec<&Species> = species
        .iter()
        .filter(|c| c.parent == Some(s.id) && shown.contains(&c.id))
        .collect();
    children.sort_by_key(|c| std::cmp::Reverse((c.birth_tick, c.id)));
    for child in children {
        place(child, Some(row), species, shown, out);
    }
}

pub fn draw(screen: &mut Screen, rect: Rect, world: &World, focus: bool) {
    let title = format!(
        "phylogeny  {} living of {}",
        world.phylogeny.alive_species_count(),
        world.phylogeny.species_count()
    );
    let Some((inner, bg)) = frame(screen, rect, &title, focus) else {
        return;
    };
    let name_w = 20.min(inner.w / 2);
    let chart_w = inner.w.saturating_sub(name_w + 6);
    if chart_w < 4 || inner.h < 2 {
        return;
    }
    let rows = layout(world.phylogeny.species_list(), inner.h - 1);
    let now = world.tick.max(1);
    let column = |tick: u64| inner.x + (tick.min(now) as usize * (chart_w - 1)) / now as usize;

    for (i, row) in rows.iter().enumerate() {
        let Some(s) = world.phylogeny.get(row.id) else {
            continue;
        };
        let y = inner.y + i;
        let colour = if s.is_alive() {
            species_colour(s.colour)
        } else {
            species_colour(s.colour).blend(bg, 0.55)
        };
        let start = column(s.birth_tick);
        let end = column(s.death_tick.unwrap_or(now));
        for x in start..=end {
            screen.set(x, y, '─', colour, bg);
        }
        if let Some(parent) = row.parent {
            for yy in inner.y + parent + 1..y {
                let over = screen.get(start, yy).map_or(' ', |c| c.ch);
                let ch = match over {
                    ' ' => '│',
                    '╰' => '├',
                    other => other,
                };
                screen.set(start, yy, ch, colour, bg);
            }
            screen.set(start, y, '╰', colour, bg);
            if let Some(joint) = screen.get(start, inner.y + parent).copied() {
                if joint.ch == '─' {
                    screen.set(start, inner.y + parent, '┬', joint.fg, bg);
                }
            }
        }
        let end_mark = if s.is_alive() { '●' } else { '†' };
        screen.set(end, y, end_mark, colour, bg);
        let label_x = inner.x + chart_w + 1;
        screen.put_str(label_x, y, &truncate(&s.name, name_w), colour, Some(bg));
        if s.is_alive() {
            screen.put_str(
                label_x + name_w,
                y,
                &format!("{:>4}", s.population),
                Palette::text(),
                Some(bg),
            );
        }
    }

    // Time axis.
    let y = inner.bottom() - 1;
    screen.put_str(inner.x, y, "day 0", Palette::faint(), Some(bg));
    let today = format!("{}", world.day());
    let x = (inner.x + chart_w).saturating_sub(today.len());
    if x > inner.x + 6 {
        screen.put_str(x, y, &today, Palette::faint(), Some(bg));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tidepool_core::{Config, Genome, Phylogeny, Rng};

    fn family() -> Vec<Species> {
        let mut rng = Rng::new(1);
        let g = Genome::random(&mut rng);
        let mut p = Phylogeny::new(0.3);
        let a = p.found(&g, 0, None, &mut rng);
        let b = p.found(&g, 10, Some(a), &mut rng);
        let c = p.found(&g, 20, Some(a), &mut rng);
        let d = p.found(&g, 30, Some(b), &mut rng);
        p.update_populations(|id| usize::from(id == c || id == d), 40);
        p.species_list().to_vec()
    }

    #[test]
    fn daughters_follow_their_parent_latest_first() {
        let rows = layout(&family(), 10);
        let ids: Vec<usize> = rows.iter().map(|r| r.id).collect();
        assert_eq!(ids, vec![0, 2, 1, 3]);
        assert_eq!(rows[3].parent, Some(2));
    }

    #[test]
    fn living_lineages_keep_their_ancestors_when_space_is_short() {
        // Species 2 needs only its root; 3 would need two more rows.
        let ids: Vec<usize> = layout(&family(), 2).iter().map(|r| r.id).collect();
        assert_eq!(ids, vec![0, 2]);
        for n in 0..6 {
            assert!(layout(&family(), n).len() <= n);
        }
    }

    #[test]
    fn a_real_tree_is_drawn_for_every_size() {
        let mut world = World::new(Config::default(), 2);
        for _ in 0..300 {
            world.tick();
        }
        for (w, h) in [(14, 3), (30, 6), (46, 12), (90, 40)] {
            let mut screen = Screen::new(w, h);
            draw(&mut screen, Rect::new(0, 0, w, h), &world, true);
        }
    }
}
