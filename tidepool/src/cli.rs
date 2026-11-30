//! A minimal argument parser.  No dependencies, strict about malformed input.

use tidepool_render::ui::KEYS;
use tidepool_render::ColourMode;

#[derive(Clone, Debug, PartialEq)]
pub struct RenderSvg {
    pub width: u32,
    pub height: u32,
    pub days: u64,
    /// Hour of the simulated day at which to take the picture.
    pub hour: f64,
    pub panels: bool,
    pub out: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Args {
    pub seed: u64,
    pub seed_given: bool,
    pub colour: Option<ColourMode>,
    pub show_fps: bool,
    pub headless: bool,
    pub days: u64,
    pub json: bool,
    pub screensaver: bool,
    pub load: Option<String>,
    pub render_svg: Option<RenderSvg>,
    pub help: bool,
    pub version: bool,
    pub panic_test: bool,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            seed: 2026,
            seed_given: false,
            colour: None,
            show_fps: false,
            headless: false,
            days: 100,
            json: false,
            screensaver: false,
            load: None,
            render_svg: None,
            help: false,
            version: false,
            panic_test: false,
        }
    }
}

pub fn parse() -> Result<Args, String> {
    let args: Vec<String> = std::env::args().collect();
    parse_from(&args)
}

pub fn parse_from(args: &[String]) -> Result<Args, String> {
    let mut parsed = Args::default();
    let mut i = 1usize;

    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--seed" => {
                let value = value_after(args, &mut i, "--seed")?;
                parsed.seed_given = true;
                parsed.seed = value
                    .parse()
                    .map_err(|_| format!("--seed expects a non-negative integer, got '{value}'"))?;
            }
            "--colour" | "--color" => {
                let value = value_after(args, &mut i, arg)?;
                parsed.colour = Some(ColourMode::parse(value).ok_or_else(|| {
                    format!("--colour expects truecolor, 256, 16 or none, got '{value}'")
                })?);
            }
            "--fps" => parsed.show_fps = true,
            "--headless" => parsed.headless = true,
            "--days" => {
                let value = value_after(args, &mut i, "--days")?;
                parsed.days = value
                    .parse()
                    .map_err(|_| format!("--days expects a non-negative integer, got '{value}'"))?;
            }
            "--json" => parsed.json = true,
            "--screensaver" => parsed.screensaver = true,
            "--render-svg" => {
                let width = value_after(args, &mut i, "--render-svg")?;
                let height = value_after(args, &mut i, "--render-svg")?;
                let days = value_after(args, &mut i, "--render-svg")?;
                let width = width
                    .parse::<u32>()
                    .map_err(|_| "--render-svg expects a pixel width".to_string())?;
                let height = height
                    .parse::<u32>()
                    .map_err(|_| "--render-svg expects a pixel height".to_string())?;
                let days = days
                    .parse::<u64>()
                    .map_err(|_| "--render-svg expects a day count".to_string())?;
                if !(9..=8192).contains(&width) || !(18..=8192).contains(&height) {
                    return Err("--render-svg dimensions must be between 9x18 and 8192".to_string());
                }
                parsed.render_svg = Some(RenderSvg {
                    width,
                    height,
                    days,
                    hour: 16.0,
                    panels: false,
                    out: None,
                });
            }
            "--panels" => {
                let render = parsed
                    .render_svg
                    .as_mut()
                    .ok_or_else(|| "--panels requires --render-svg".to_string())?;
                render.panels = true;
            }
            "--hour" => {
                let value = value_after(args, &mut i, "--hour")?;
                let render = parsed
                    .render_svg
                    .as_mut()
                    .ok_or_else(|| "--hour requires --render-svg".to_string())?;
                render.hour = value
                    .parse()
                    .ok()
                    .filter(|h| (0.0..24.0).contains(h))
                    .ok_or_else(|| format!("--hour expects 0 to 24, got '{value}'"))?;
            }
            "--out" => {
                let value = value_after(args, &mut i, "--out")?;
                let render = parsed
                    .render_svg
                    .as_mut()
                    .ok_or_else(|| "--out requires --render-svg".to_string())?;
                render.out = Some(value.to_string());
            }
            "--help" | "-h" => parsed.help = true,
            "--version" | "-V" => parsed.version = true,
            "--panic-test" => parsed.panic_test = true,
            "load" => {
                let value = value_after(args, &mut i, "load")?;
                parsed.load = Some(value.to_string());
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option '{other}'"));
            }
            other => {
                if parsed.load.is_some() {
                    return Err("only one save file can be loaded".to_string());
                }
                parsed.load = Some(other.to_string());
            }
        }
        i += 1;
    }

    Ok(parsed)
}

fn value_after<'a>(args: &'a [String], i: &mut usize, flag: &str) -> Result<&'a str, String> {
    *i += 1;
    args.get(*i)
        .map(String::as_str)
        .ok_or_else(|| format!("{flag} expects a value"))
}

pub fn print_usage() {
    println!(
        "tidepool {}, a living ecosystem in your terminal

Usage: tidepool [OPTIONS] [load] [FILE]

Options:
  --seed N        random seed (default 2026)
  --fps           show the frame rate
  --colour MODE   truecolor, 256, 16 or none (default: detect)
  --headless      run without the terminal interface
  --days N        days to simulate with --headless (default 100)
  --json          print headless statistics as JSON
  --screensaver   no panels, a fresh seed, any key quits
  -h, --help      this help
  -V, --version   the version

Keys:",
        env!("CARGO_PKG_VERSION")
    );
    for (key, what) in KEYS {
        println!("  {key:<14}  {what}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn defaults() {
        let parsed = parse_from(&args(&["tidepool"])).unwrap();
        assert_eq!(parsed, Args::default());
    }

    #[test]
    fn parses_seed_days_and_flags() {
        let parsed = parse_from(&args(&[
            "tidepool",
            "--seed",
            "9",
            "--headless",
            "--days",
            "250",
            "--json",
            "--fps",
        ]))
        .unwrap();
        assert_eq!(parsed.seed, 9);
        assert!(parsed.seed_given);
        assert!(parsed.headless);
        assert_eq!(parsed.days, 250);
        assert!(parsed.json);
        assert!(parsed.show_fps);
    }

    #[test]
    fn parses_positional_and_explicit_load() {
        let parsed = parse_from(&args(&["tidepool", "pool.tpool"])).unwrap();
        assert_eq!(parsed.load.as_deref(), Some("pool.tpool"));

        let parsed = parse_from(&args(&["tidepool", "load", "other.tpool"])).unwrap();
        assert_eq!(parsed.load.as_deref(), Some("other.tpool"));
    }

    #[test]
    fn parses_render_svg_options() {
        let parsed = parse_from(&args(&[
            "tidepool",
            "--render-svg",
            "1440",
            "900",
            "220",
            "--panels",
            "--out",
            "art.svg",
        ]))
        .unwrap();
        let render = parsed.render_svg.unwrap();
        assert_eq!(render.width, 1440);
        assert_eq!(render.height, 900);
        assert_eq!(render.days, 220);
        assert!(render.panels);
        assert_eq!(render.out.as_deref(), Some("art.svg"));
    }

    #[test]
    fn rejects_unknown_options() {
        assert!(parse_from(&args(&["tidepool", "--watch"])).is_err());
    }

    #[test]
    fn parses_colour_modes() {
        let mode = |m: &str| parse_from(&args(&["tidepool", "--colour", m])).map(|a| a.colour);
        assert_eq!(mode("16"), Ok(Some(ColourMode::Colour16)));
        assert_eq!(mode("none"), Ok(Some(ColourMode::NoColour)));
        assert!(mode("sepia").is_err());
    }

    #[test]
    fn rejects_missing_values() {
        assert!(parse_from(&args(&["tidepool", "--seed"])).is_err());
        assert!(parse_from(&args(&["tidepool", "--render-svg", "10", "10"])).is_err());
    }

    #[test]
    fn rejects_bad_numbers() {
        assert!(parse_from(&args(&["tidepool", "--seed", "lots"])).is_err());
        assert!(parse_from(&args(&["tidepool", "--days", "-3"])).is_err());
    }

    #[test]
    fn panels_requires_render_svg() {
        assert!(parse_from(&args(&["tidepool", "--panels"])).is_err());
    }

    #[test]
    fn help_and_version_flags() {
        assert!(parse_from(&args(&["tidepool", "-h"])).unwrap().help);
        assert!(
            parse_from(&args(&["tidepool", "--version"]))
                .unwrap()
                .version
        );
    }
}
