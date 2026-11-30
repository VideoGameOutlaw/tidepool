//! Panel frames, the population chart and the event log.

use tidepool_core::{EventKind, Guild, World};

use crate::canvas::{Glyphs, Merge};
use crate::colour::{species_colour, Palette, Rgb};
use crate::screen::{Rect, Screen};

const SPARK: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
/// Days shown by charts and sparklines.
const WINDOW: usize = 160;

/// Draw a framed panel; returns the content rectangle and its background.
pub fn frame(screen: &mut Screen, rect: Rect, title: &str, focus: bool) -> Option<(Rect, Rgb)> {
    if rect.w < 14 || rect.h < 3 {
        return None;
    }
    let (bg, border, ink) = if focus {
        (
            Palette::panel_bg_focus(),
            Palette::accent().blend(Palette::rule(), 0.45),
            Palette::accent(),
        )
    } else {
        (Palette::panel_bg(), Palette::rule(), Palette::muted())
    };
    screen.fill_rect(rect, ' ', Palette::text(), bg);
    screen.draw_box(rect, border, bg);
    let marker = if focus { "●" } else { "·" };
    screen.put_str_clipped(
        rect.x + 2,
        rect.y,
        rect.w - 4,
        &format!(" {marker} {title} "),
        ink,
        Some(bg),
    );
    Some((rect.inset(2, 1), bg))
}

pub fn guild_colour(guild: Guild) -> Rgb {
    match guild {
        Guild::Grazer => Palette::good(),
        Guild::Scavenger => Palette::litter_light(),
        Guild::Omnivore => Palette::biolume().blend(Palette::muted(), 0.4),
        Guild::Predator => Palette::danger(),
    }
}

pub fn draw_population(screen: &mut Screen, rect: Rect, world: &World, focus: bool) {
    let Some((inner, bg)) = frame(screen, rect, "populations", focus) else {
        return;
    };
    let mut y = inner.y;
    let counts = world.guild_counts();
    let mut x = inner.x;
    for guild in [
        Guild::Grazer,
        Guild::Scavenger,
        Guild::Predator,
        Guild::Omnivore,
    ] {
        let label = format!("{} {}s", counts[guild.index()], guild.name());
        let width = label.chars().count();
        if x + width > inner.right() || (guild == Guild::Omnivore && counts[guild.index()] == 0) {
            break;
        }
        screen.put_str(x, y, &label, guild_colour(guild), Some(bg));
        x += width + 2;
    }
    y += 1;

    let mut species: Vec<_> = world.phylogeny.alive_species().collect();
    species.sort_by(|a, b| b.population.cmp(&a.population).then(a.id.cmp(&b.id)));
    let left = inner.bottom().saturating_sub(y);
    let chart_h = if left >= 8 {
        (left - species.len().min(left - 4)).clamp(3, 7)
    } else {
        0
    };
    if chart_h > 0 {
        guild_chart(screen, Rect::new(inner.x, y, inner.w, chart_h), world, bg);
        y += chart_h;
    }
    if species.is_empty() && y < inner.bottom() {
        screen.put_str_clipped(
            inner.x,
            y,
            inner.w,
            "no animals are left",
            Palette::danger(),
            Some(bg),
        );
        return;
    }

    let name_w = 20.min(inner.w.saturating_sub(12));
    let spark_w = inner.w.saturating_sub(name_w + 6);
    let rows = inner.bottom().saturating_sub(y);
    for (row, s) in species.iter().take(rows).enumerate() {
        let y = y + row;
        let colour = species_colour(s.colour);
        screen.put_str(inner.x, y, &truncate(&s.name, name_w), colour, Some(bg));
        screen.put_str(
            inner.x + name_w,
            y,
            &format!("{:>4}", s.population),
            Palette::text(),
            Some(bg),
        );
        let recent = tail(&s.population_history, WINDOW);
        let spark = sparkline(recent, WINDOW, spark_w);
        screen.put_str(inner.x + name_w + 6, y, &spark, colour, Some(bg));
    }
}

/// Predators and prey over the recent past, as braille lines on one scale with
/// predators magnified so that their delayed response can be read.
fn guild_chart(screen: &mut Screen, rect: Rect, world: &World, bg: Rgb) {
    let history = tail(&world.guild_history, WINDOW);
    let (w, h) = (rect.w * 2, rect.h * 4);
    if history.len() < 2 || w < 8 {
        return;
    }
    let series =
        |g: Guild| -> Vec<f64> { history.iter().map(|d| f64::from(d[g.index()])).collect() };
    let plots = [Guild::Scavenger, Guild::Grazer, Guild::Predator].map(|g| (g, series(g)));
    let max = |v: &[f64]| v.iter().copied().fold(1.0, f64::max);
    let prey_max = max(&plots[0].1).max(max(&plots[1].1));
    let mut glyphs = Glyphs::new(rect.w, rect.h);
    for (guild, values) in &plots {
        let top = if *guild == Guild::Predator {
            max(values)
        } else {
            prey_max
        };
        let colour = guild_colour(*guild);
        let point = |sx: usize| {
            let t = sx as f64 / (w - 1) as f64 * (values.len() - 1) as f64;
            let i = t as usize;
            let next = values[(i + 1).min(values.len() - 1)];
            let v = values[i] + (next - values[i]) * t.fract();
            (h as f64 - 1.0) * (1.0 - v / top)
        };
        for sx in 1..w {
            glyphs.line(sx as f64 - 1.0, point(sx - 1), sx as f64, point(sx));
        }
        glyphs.commit(colour, colour, 0.0, Merge::Blend);
    }
    glyphs.stamp(screen, rect.x, rect.y);
    let label = format!("last {} days", history.len() - 1);
    let lx = rect.right().saturating_sub(label.len());
    let free = (lx..rect.right()).all(|x| screen.get(x, rect.y).is_some_and(|c| c.ch == ' '));
    if free {
        screen.put_str(lx, rect.y, &label, Palette::faint(), Some(bg));
    }
}

pub fn draw_events(screen: &mut Screen, rect: Rect, world: &World, focus: bool) {
    let Some((inner, bg)) = frame(screen, rect, "events", focus) else {
        return;
    };
    if world.events.is_empty() {
        screen.put_str_clipped(
            inner.x,
            inner.y,
            inner.w,
            "nothing has happened yet",
            Palette::muted(),
            Some(bg),
        );
        return;
    }
    let mut y = inner.y;
    let day_length = world.config.day_length.max(1);
    for event in world.events.iter().rev() {
        let (ink, mark) = match event.kind {
            EventKind::Extinction => (Palette::danger(), '†'),
            EventKind::Speciation => (Palette::good(), '●'),
            EventKind::Arrival => (Palette::accent(), '→'),
            EventKind::Action => (Palette::muted(), '·'),
        };
        let lines = wrap(&event.message, inner.w.saturating_sub(9));
        if y + lines.len() > inner.bottom() {
            return;
        }
        let day = event.tick / day_length;
        screen.put_str(
            inner.x,
            y,
            &format!("d{day:<5}"),
            Palette::faint(),
            Some(bg),
        );
        screen.put_str(inner.x + 6, y, &mark.to_string(), ink, Some(bg));
        for line in lines {
            screen.put_str(inner.x + 8, y, &line, ink, Some(bg));
            y += 1;
        }
    }
}

pub fn tail<T>(values: &[T], n: usize) -> &[T] {
    &values[values.len().saturating_sub(n)..]
}

pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let last = lines.last().map_or(0, |l| l.chars().count());
        if last > 0 && last + 1 + word.chars().count() > width {
            lines.push(String::new());
        }
        if let Some(line) = lines.last_mut() {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines.iter().map(|l| truncate(l, width)).collect()
}

pub fn truncate(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let mut out: String = text.chars().take(width.saturating_sub(1)).collect();
    if width > 0 {
        out.push('…');
    }
    out
}

pub fn bar(value: f64, width: usize) -> String {
    let filled = (value.clamp(0.0, 1.0) * width as f64).round() as usize;
    (0..width)
        .map(|i| if i < filled { '█' } else { '░' })
        .collect()
}

/// A sparkline over a fixed window of samples, aligned to its right end.
pub fn sparkline(values: &[u32], window: usize, width: usize) -> String {
    let max = values.iter().copied().max().unwrap_or(0).max(1);
    let missing = window.saturating_sub(values.len());
    (0..width)
        .map(|i| {
            let from = i * window / width;
            let to = ((i + 1) * window / width).max(from + 1);
            let peak = (from..to)
                .filter_map(|k| k.checked_sub(missing).and_then(|k| values.get(k)))
                .max();
            match peak {
                None => ' ',
                Some(0) => ' ',
                Some(&v) => SPARK[(v * 8).div_ceil(max) as usize],
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparkline_scales_to_its_peak_and_aligns_right() {
        assert_eq!(sparkline(&[1, 2, 4, 8], 4, 4), "▁▂▄█");
        assert_eq!(sparkline(&[8], 4, 4), "   █");
        assert_eq!(sparkline(&[0, 0, 8, 0], 4, 4), "  █ ");
        assert_eq!(sparkline(&[], 4, 3), "   ");
        // Even one animal among a thousand leaves a mark.
        assert_eq!(sparkline(&[1, 1000], 2, 2), "▁█");
    }

    #[test]
    fn bar_endpoints() {
        assert_eq!(bar(-1.0, 4), "░░░░");
        assert_eq!(bar(0.5, 4), "██░░");
        assert_eq!(bar(2.0, 4), "████");
    }

    #[test]
    fn text_is_wrapped_and_truncated_by_width() {
        assert_eq!(truncate("Velia stranda", 13), "Velia stranda");
        assert_eq!(truncate("Velia stranda", 6), "Velia…");
        assert_eq!(wrap("one two three", 7), vec!["one two", "three"]);
        for line in wrap("Littorina sedentaria branched from Littorina minor", 18) {
            assert!(line.chars().count() <= 18);
        }
    }
}
