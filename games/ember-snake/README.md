# Ember Snake

Snake for FlairCon / FlairiumOS. Rust + Slint (software renderer), Ember palette.

- Arrows / WASD: steer · P/Space: pause · R: restart · Esc/Q: quit
- Eat embers to grow and score; speed rises every 3 embers (170ms → 70ms tick).
- Walls and your own body end the game.

Run: `cargo run --release` · Screenshot: `cargo run --release -- --screenshot screenshot.png`
Packaged as `airp/ember-snake-1.0.0.airp` (see `packaging/`).
