# Ember Mines

Minesweeper (9×9, 10 mines) for FlairCon / FlairiumOS. Rust + Slint (software renderer), Ember palette.

- Arrows / WASD: move cursor · Enter/Space: reveal · F: flag · R: restart · Esc/Q: quit
- First reveal is always safe and opens a patch. Reveal every safe cell to win.

Run: `cargo run --release` · Screenshot: `cargo run --release -- --screenshot screenshot.png`
Packaged as `airp/ember-mines-1.0.0.airp` (see `packaging/`).
