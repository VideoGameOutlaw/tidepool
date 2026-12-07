# Tidepool

A living ecosystem in your terminal: animals with evolving neural brains graze, hunt, breed, split into species and die out in a tide pool while you work.

![A tide pool drawn in terminal cells](docs/hero.png)

> Built by DeepSeek V4 Pro, DeepSeek V4.1 Flash and Claude Opus 5.5, published as an experiment.

## Features

- A seeded simulation that repeats exactly. Saves continue to the same future.
- Plankton, detritus and dissolved nutrient on a grid, driven by tide, daylight and season.
- A genome for body size, speed, vision, diet, foraging style, colour and mutation rate, and 195 brain weights.
- Matter and energy ledgers that close to rounding error.
- Speciation by clustering, Latin-ish names, and a phylogeny drawn against time.
- A hand-written renderer: half-block water, sand and rock, braille animals and kelp, a diffing double buffer, and 24-bit, 256, 16 and no-colour output.
- SVG export of the exact cell buffer, with every glyph drawn as vector shapes.
- One dependency, crossterm, for raw mode, input and terminal size.

![All four panels](docs/panels.png)

The same frames as vectors: [hero.svg](docs/hero.svg), [panels.svg](docs/panels.svg).

## Run

```sh
cargo run --release
cargo run --release -- --seed 7
cargo run --release -- --screensaver
cargo run --release -- load tidepool.tpool
cargo run --release -- --headless --days 300
cargo run --release -- --headless --days 300 --json
```

`--colour truecolor|256|16|none` overrides detection, and `--fps` shows the frame rate. At least 24x8 cells are needed. From 110 columns the panels form a sidebar; below that they start hidden and open as a drawer.

| Key | Action |
| --- | --- |
| `space` | pause or resume |
| `+` `-` | faster or slower, up to 64 times |
| `n` `N` | follow the next or previous animal |
| `1` `2` `3` `4` | populations, phylogeny, inspector, events |
| `tab` | focus the next panel |
| `p` | show or hide all panels |
| `t` | tide and season readout |
| `f` | sprinkle nutrients |
| `d` | drop in a predator |
| `s` `l` | save or load `tidepool.tpool`, or the file given on the command line |
| `x` | write the frame as SVG and ANSI |
| `r` | repaint the screen |
| `?` `h` | help |
| `q` `esc` | quit |

## How it works

### Water

Light follows the day and falls off exponentially with depth. Plankton grows by

```text
growth = r * warmth * light * N / (N + K) * (1 - P / capacity) * P
```

and is capped by the nutrient that is there. It respires back to nutrient and sheds detritus. Detritus sinks and is mineralised to nutrient. Plankton and nutrient diffuse with a five-point stencil; the test suite checks that the variance of a point source grows as 2Dt. The tide has two cycles per day under a fourteen-day spring-neap envelope.

### Ledgers

One unit of matter is one unit of carbon. At every tick

```text
plankton + detritus + nutrient + animals = initial + injected
plankton + detritus + animals + heat     = initial + sunlight + injected
```

Photosynthesis is the only gain. Respiration and mineralisation are the only losses to heat. Feeding, birth, carcasses and scraps only move matter between stores. Animals that arrive from outside are booked as injected. A test checks both identities every 100 ticks over 10,000 ticks, with outside input, to 1e-11 relative.

### Animals

Each brain is an Elman network with 12 inputs, 8 recurrent hidden units and 3 outputs. The inputs are the direction and nearness of food, prey and threat, plus energy, light and depth. The outputs are turn, thrust and attack. Founders are given three weak reflexes (toward food, toward prey, away from threats) on top of random weights. Nothing protects the reflexes from mutation.

Basal metabolism scales as `mass^0.75` and swimming cost as `mass * speed^2`. Hunters pay an upkeep and slow down when starving. Filtering plankton and picking detritus trade off convexly, so a half-and-half feeder is worse at both. Grazing saturates with food density and leaves a refuge. A strike succeeds more often on prey about a third of the hunter's mass, less often in kelp, and less often with rival hunters nearby. Killing costs digestion time.

A child's body and yolk come out of its mother. If a sufficiently similar adult of the same species is near, its genome is crossed with hers; otherwise she breeds alone. Both cases mutate.

### Species

Offspring belong to their mother's species. Every two days each species is examined as a cloud in trait space. Two-means splits the cloud, and the smaller part becomes a named daughter only if both parts hold at least six animals, their centres are far enough apart, and the gap is large against the spread. The required separation grows for small samples, where chance alone opens gaps; a test feeds 1,600 normal clouds of 12 to 400 points through it and none is split. Real trait clouds are not normal, so some splits may still be accidents. A single mutant never makes a species. Species do not interbreed. Brain weights are left out of the distance because 195 nearly neutral numbers would drown the traits that matter.

### Picture

The backdrop is computed per half-block pixel in world coordinates: depth gradient, light shafts, caustics from an iterated domain warp, sand, rocks and foam. Animals are implicit shapes filled on the 2x4 braille grid, drawn according to diet and genes. Between ticks they are interpolated. Kelp is both scenery and shelter, and plankton specks follow the plankton field. Anemones, pebbles and sand grains are only scenery.

The diff renderer sends only cells that changed. A test feeds its output to a virtual terminal for 200 random frames in each colour mode and compares every cell. Sixteen-colour output is dithered along fixed ramps, because that palette has no dark teal.

## Measured

Eight seeds, 300 days each, default settings. Population columns are the mean daily count with its minimum and maximum. The last column is the lag in days, searched from 0 to 40 after day 30, at which predators correlate best with earlier prey.

| seed | animals | grazers | scavengers | omnivores | predators | species alive | ever | kills | arrivals | predator lag, r |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 342 (126-532) | 134 (47-232) | 181 (37-294) | 1 (0-2) | 27 (7-63) | 6 | 11 | 5102 | 0 | 40, 0.17 |
| 2 | 382 (137-513) | 133 (41-221) | 221 (41-279) | 0 (0-2) | 27 (15-41) | 5 | 12 | 5308 | 0 | 16, 0.14 |
| 3 | 433 (127-601) | 119 (14-217) | 292 (42-372) | 0 (0-2) | 22 (6-56) | 7 | 16 | 4183 | 0 | 21, 0.26 |
| 4 | 394 (135-556) | 131 (50-234) | 231 (43-313) | 0 (0-3) | 32 (12-67) | 3 | 11 | 6040 | 0 | 29, 0.35 |
| 7 | 409 (134-546) | 126 (53-217) | 262 (39-331) | 0 (0-2) | 21 (4-55) | 5 | 11 | 3925 | 0 | 40, -0.13 |
| 11 | 159 (102-305) | 48 (16-155) | 99 (39-157) | 0 (0-2) | 12 (0-49) | 5 | 11 | 1041 | 5 | 35, 0.70 |
| 42 | 360 (140-511) | 140 (40-239) | 192 (39-296) | 0 (0-1) | 28 (14-53) | 4 | 10 | 4395 | 0 | 40, 0.25 |
| 2026 | 244 (113-370) | 132 (49-230) | 93 (29-161) | 0 (0-2) | 18 (0-61) | 4 | 10 | 2643 | 10 | 40, 0.46 |

- Grazers, scavengers and predators were all present in the daily count on every day in six of the eight runs. In seeds 11 and 2026 predators died out and returned as 5 and 10 larvae.
- 3 to 7 species were alive at the end and 10 to 16 had existed, including the 7 founders.
- Predator counts swing widely, about four to fourteen fold between their lowest and highest day in the runs where they never died out, except seed 2 at under three fold. The lag statistic is weak: r ranges from -0.13 to 0.70 and four lags sit at the search limit. Read it as large fluctuations that predators take part in, not as clean Lotka-Volterra cycles.
- The largest relative error was 2e-15 for matter and 1e-12 for energy.

Reproduce it with `cargo run --release -p tidepool-core --example survey -- 300`. The `oscillation` line that `--headless` prints is computed over every day, including the first 30 that this table leaves out as the founders settle in, so its lag and r differ from the table for the same seed (seed 11: 30 days and 0.78 there, 35 and 0.70 here). The pictures show seed 4 at day 200.

## Test

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
cargo build --release
python3 scripts/pty_smoke.py target/release/tidepool
```

`pty_smoke.py` runs the real binary in a pseudo-terminal, keeps the screen a user would see, and checks the effect of every key on it. It also checks quitting, panicking, resizing and colour fallbacks. `scripts/gen_docs.sh` regenerates the two SVG files.

## Limitations

- The pool is not closed. If plankton feeders, bottom feeders or hunters are all gone, five larvae of the last such species drift back in at a ten-day check. The table counts those arrivals.
- Founders are hand-designed. Seven lineages start in three viable roles, and several of them usually go extinct early.
- Omnivores rarely last. The diet trade-off leaves the middle poor.
- Seasons drive much of the population swing. The lag column is a correlation and does not separate seasonal forcing from predation.
- Species are clusters of traits, and a split is not a test of any reproductive barrier other than the mating rule.
- Runs repeat exactly for one build on one platform. Trigonometric functions come from the system maths library, so another platform may diverge.
- The terminal is restored on quit, Ctrl-C and panic, but not after SIGKILL or SIGTERM.
- The picture needs a font with braille and block characters. 16-colour and `NO_COLOR` output lose most of the atmosphere.

## Licence

MIT
