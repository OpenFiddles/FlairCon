//! Ember Mines — Minesweeper, 9x9 with 10 mines.
//! Rust + Slint (software renderer). Keyboard cursor, Enter/Space reveal,
//! F flag, R restart, Esc/Q quit. First reveal is always safe.
//! Headless: `ember-mines --screenshot out.png`
mod shot;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel};

slint::include_modules!();

const N: i32 = 9;
const MINES: usize = 10;

struct Rng(u64);
impl Rng {
    fn new() -> Self {
        let t = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e3779b97f4a7c15);
        Rng(t ^ 0x2545f4914f6cdd1d | 1)
    }
    fn below(&mut self, n: usize) -> usize {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545f4914f6cdd1d) % n as u64) as usize
    }
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Playing,
    Won,
    Lost,
}

struct Game {
    mine: [bool; 81],
    revealed: [bool; 81],
    flagged: [bool; 81],
    planted: bool,
    cursor: (i32, i32),
    state: State,
    rng: Rng,
}

fn idx(x: i32, y: i32) -> usize {
    (y * N + x) as usize
}
fn neighbors(x: i32, y: i32) -> impl Iterator<Item = (i32, i32)> {
    (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| (x + dx, y + dy))).filter(move |&(nx, ny)| {
        (nx, ny) != (x, y) && (0..N).contains(&nx) && (0..N).contains(&ny)
    })
}

impl Game {
    fn new() -> Self {
        Game {
            mine: [false; 81],
            revealed: [false; 81],
            flagged: [false; 81],
            planted: false,
            cursor: (4, 4),
            state: State::Playing,
            rng: Rng::new(),
        }
    }
    fn restart(&mut self) {
        *self = Game::new();
    }
    fn count(&self, x: i32, y: i32) -> usize {
        neighbors(x, y).filter(|&(nx, ny)| self.mine[idx(nx, ny)]).count()
    }
    fn flags(&self) -> i32 {
        self.flagged.iter().filter(|&&f| f).count() as i32
    }
    /// Plant mines after the first reveal, keeping the clicked cell and its
    /// neighbours clear so the opening always opens a patch.
    fn plant(&mut self, safe: (i32, i32)) {
        let mut banned = [false; 81];
        banned[idx(safe.0, safe.1)] = true;
        for (nx, ny) in neighbors(safe.0, safe.1) {
            banned[idx(nx, ny)] = true;
        }
        let mut placed = 0;
        while placed < MINES {
            let i = self.rng.below(81);
            if !banned[i] && !self.mine[i] {
                self.mine[i] = true;
                placed += 1;
            }
        }
        self.planted = true;
    }
    fn reveal(&mut self) {
        if self.state != State::Playing {
            return;
        }
        let (x, y) = self.cursor;
        let i = idx(x, y);
        if self.flagged[i] || self.revealed[i] {
            return;
        }
        if !self.planted {
            self.plant((x, y));
        }
        if self.mine[i] {
            self.revealed[i] = true;
            self.state = State::Lost;
            return;
        }
        // Flood-fill empty region.
        let mut stack = vec![(x, y)];
        while let Some((cx, cy)) = stack.pop() {
            let ci = idx(cx, cy);
            if self.revealed[ci] || self.flagged[ci] || self.mine[ci] {
                continue;
            }
            self.revealed[ci] = true;
            if self.count(cx, cy) == 0 {
                stack.extend(neighbors(cx, cy));
            }
        }
        let safe_revealed = (0..81).filter(|&i| self.revealed[i] && !self.mine[i]).count();
        if safe_revealed == 81 - MINES {
            self.state = State::Won;
        }
    }
    fn flag(&mut self) {
        if self.state != State::Playing {
            return;
        }
        let i = idx(self.cursor.0, self.cursor.1);
        if !self.revealed[i] {
            self.flagged[i] = !self.flagged[i];
        }
    }
    fn move_cursor(&mut self, dx: i32, dy: i32) {
        self.cursor.0 = (self.cursor.0 + dx).clamp(0, N - 1);
        self.cursor.1 = (self.cursor.1 + dy).clamp(0, N - 1);
    }
    /// Deterministic mid-game board for screenshots.
    fn demo(&mut self) {
        self.restart();
        // Fixed mine layout, then reveal from a safe corner + flag two mines.
        for &(x, y) in &[(1, 1), (4, 0), (7, 2), (2, 4), (6, 5), (0, 7), (3, 7), (8, 8), (5, 3), (8, 0)] {
            self.mine[idx(x, y)] = true;
        }
        self.planted = true;
        for &(x, y) in &[(6, 0), (0, 3), (5, 7), (8, 4)] {
            self.cursor = (x, y);
            self.reveal();
        }
        self.flagged[idx(6, 5)] = true;
        self.flagged[idx(2, 4)] = true;
        self.cursor = (5, 6);
        self.state = State::Playing;
    }
}

fn number_color(n: usize) -> Color {
    let (r, g, b) = match n {
        1 => (0x87, 0xce, 0xfa), // sky
        2 => (0x4f, 0xd8, 0xc4),
        3 => (0xff, 0xb3, 0x47),
        4 => (0xff, 0x8c, 0x42), // ember
        5 => (0xe8, 0x6a, 0x2a),
        6 => (0xf0, 0x7f, 0xae),
        7 => (0xa1, 0x7f, 0xe8),
        _ => (0xff, 0xff, 0xff),
    };
    Color::from_rgb_u8(r, g, b)
}

fn sync(app: &AppWindow, model: &Rc<VecModel<Cell>>, g: &Game) {
    for y in 0..N {
        for x in 0..N {
            let i = idx(x, y);
            let show_mine = g.mine[i] && (g.state == State::Lost || (g.state == State::Won && !g.flagged[i]));
            let (label, bg, fg): (String, Color, Color) = if show_mine {
                (
                    "🔥".into(),
                    Color::from_rgb_u8(0xe8, 0x6a, 0x2a),
                    Color::from_rgb_u8(0xff, 0xff, 0xff),
                )
            } else if g.flagged[i] && !g.revealed[i] {
                (
                    "⚑".into(),
                    Color::from_rgb_u8(0x2e, 0x7f, 0xc2),
                    Color::from_rgb_u8(0xff, 0xb3, 0x47),
                )
            } else if g.revealed[i] {
                let n = g.count(x, y);
                (
                    if n == 0 { String::new() } else { n.to_string() },
                    Color::from_rgb_u8(0x14, 0x2a, 0x4a),
                    number_color(n),
                )
            } else {
                // Covered: sky-tinted slab.
                (
                    String::new(),
                    Color::from_rgb_u8(0x1d, 0x3f, 0x66),
                    Color::from_rgb_u8(0xff, 0xff, 0xff),
                )
            };
            model.set_row_data(
                i,
                Cell {
                    label: if label.is_empty() {
                        SharedString::new()
                    } else {
                        label.into()
                    },
                    bg,
                    fg,
                    cursor: g.cursor == (x, y),
                    revealed: g.revealed[i],
                },
            );
        }
    }
    app.set_flags(g.flags());
    app.set_mines_left((MINES as i32 - g.flags()).max(0));
    app.set_over(g.state == State::Lost);
    app.set_won(g.state == State::Won);
    app.set_status(
        match g.state {
            State::Playing if !g.planted => "First reveal is always safe. Good luck!",
            State::Playing => "Find the 10 hidden embers — don't step on one.",
            State::Won => "Field cleared. Every ember found.",
            State::Lost => "That one was an ember mine.",
        }
        .into(),
    );
}

fn wire(app: &AppWindow, game: Rc<RefCell<Game>>) -> Rc<VecModel<Cell>> {
    let model = Rc::new(VecModel::from(
        (0..81)
            .map(|_| Cell {
                label: SharedString::new(),
                bg: Color::from_rgb_u8(0x1d, 0x3f, 0x66),
                fg: Color::from_rgb_u8(0xff, 0xff, 0xff),
                cursor: false,
                revealed: false,
            })
            .collect::<Vec<_>>(),
    ));
    app.set_cells(ModelRc::from(model.clone()));
    sync(app, &model, &game.borrow());

    let weak = app.as_weak();
    let (g2, m2) = (game, model.clone());
    app.on_key(move |k| {
        let Some(app) = weak.upgrade() else { return };
        {
            let mut g = g2.borrow_mut();
            match k.as_str() {
                "quit" => {
                    let _ = slint::quit_event_loop();
                    return;
                }
                "restart" => g.restart(),
                "left" => g.move_cursor(-1, 0),
                "right" => g.move_cursor(1, 0),
                "up" => g.move_cursor(0, -1),
                "down" => g.move_cursor(0, 1),
                "reveal" => g.reveal(),
                "flag" => g.flag(),
                _ => return,
            }
        }
        sync(&app, &m2, &g2.borrow());
    });
    model
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--screenshot") {
        let path = args.get(pos + 1).cloned().unwrap_or_else(|| "screenshot.png".into());
        return shot::screenshot(&path, |app| {
            let game = Rc::new(RefCell::new(Game::new()));
            game.borrow_mut().demo();
            let model = wire(app, game.clone());
            sync(app, &model, &game.borrow());
            app.set_intro(1.0);
        });
    }
    let app = AppWindow::new()?;
    let game = Rc::new(RefCell::new(Game::new()));
    let _model = wire(&app, game);
    app.set_intro(1.0);
    app.run()?;
    Ok(())
}
