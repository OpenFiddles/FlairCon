//! Ember 2048 — slide & merge tiles. Rust + Slint (software renderer).
//! Arrows/WASD slide, R restart, Esc/Q quit.
//! Headless: `ember-2048 --screenshot out.png`
mod shot;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel};

slint::include_modules!();

struct Rng(u64);
impl Rng {
    fn new() -> Self {
        let t = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e3779b97f4a7c15);
        Rng(t ^ 0x2545f4914f6cdd1d | 1)
    }
    fn next(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545f4914f6cdd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Dir {
    Left,
    Right,
    Up,
    Down,
}

struct Game {
    board: [u32; 16],
    pop: [bool; 16],
    score: i32,
    best: i32,
    over: bool,
    won: bool,
    rng: Rng,
}

impl Game {
    fn new() -> Self {
        let mut g = Game {
            board: [0; 16],
            pop: [false; 16],
            score: 0,
            best: 0,
            over: false,
            won: false,
            rng: Rng::new(),
        };
        g.spawn();
        g.spawn();
        g
    }
    fn restart(&mut self) {
        self.board = [0; 16];
        self.pop = [false; 16];
        self.score = 0;
        self.over = false;
        self.won = false;
        self.spawn();
        self.spawn();
    }
    fn spawn(&mut self) {
        let empty: Vec<usize> = (0..16).filter(|&i| self.board[i] == 0).collect();
        if empty.is_empty() {
            return;
        }
        let i = empty[self.rng.below(empty.len())];
        self.board[i] = if self.rng.below(10) == 0 { 4 } else { 2 };
        self.pop[i] = true;
    }
    /// Slide one line (indices into board, front = direction of travel).
    /// Returns (changed, gained, merged_indices).
    fn slide_line(&mut self, idx: [usize; 4]) -> (bool, i32, Vec<usize>) {
        let vals: Vec<u32> = idx.iter().map(|&i| self.board[i]).filter(|&v| v != 0).collect();
        let mut out: Vec<u32> = Vec::new();
        let mut merged_at: Vec<usize> = Vec::new();
        let mut gained = 0;
        let mut i = 0;
        while i < vals.len() {
            if i + 1 < vals.len() && vals[i] == vals[i + 1] {
                let v = vals[i] * 2;
                gained += v as i32;
                merged_at.push(idx[out.len()]);
                out.push(v);
                i += 2;
            } else {
                out.push(vals[i]);
                i += 1;
            }
        }
        while out.len() < 4 {
            out.push(0);
        }
        let mut changed = false;
        for (k, &cell) in idx.iter().enumerate() {
            if self.board[cell] != out[k] {
                changed = true;
            }
            self.board[cell] = out[k];
        }
        (changed, gained, merged_at)
    }
    fn slide(&mut self, dir: Dir) {
        if self.over {
            return;
        }
        self.pop = [false; 16];
        let mut changed = false;
        for line in 0..4 {
            let idx: [usize; 4] = match dir {
                Dir::Left => [line * 4, line * 4 + 1, line * 4 + 2, line * 4 + 3],
                Dir::Right => [line * 4 + 3, line * 4 + 2, line * 4 + 1, line * 4],
                Dir::Up => [line, line + 4, line + 8, line + 12],
                Dir::Down => [line + 12, line + 8, line + 4, line],
            };
            let (c, gained, merged) = self.slide_line(idx);
            changed |= c;
            self.score += gained;
            for m in merged {
                self.pop[m] = true;
                if self.board[m] >= 2048 {
                    self.won = true;
                }
            }
        }
        if !changed {
            return;
        }
        self.best = self.best.max(self.score);
        self.spawn();
        if !self.any_move() {
            self.over = true;
        }
    }
    fn any_move(&self) -> bool {
        if self.board.contains(&0) {
            return true;
        }
        for r in 0..4 {
            for c in 0..4 {
                let v = self.board[r * 4 + c];
                if c + 1 < 4 && self.board[r * 4 + c + 1] == v {
                    return true;
                }
                if r + 1 < 4 && self.board[(r + 1) * 4 + c] == v {
                    return true;
                }
            }
        }
        false
    }
    /// Deterministic mid-game board for screenshots.
    fn demo(&mut self) {
        self.board = [
            2, 4, 8, 16, //
            4, 8, 16, 32, //
            8, 16, 64, 128, //
            0, 2, 256, 512,
        ];
        self.pop = [false; 16];
        self.pop[14] = true;
        self.pop[15] = true;
        self.score = 4820;
        self.best = 9152;
        self.over = false;
        self.won = false;
    }
}

fn tile_colors(v: u32) -> (Color, Color) {
    // Sky blues for small tiles warming to ember orange for big ones.
    let (bg, fg): ((u8, u8, u8), (u8, u8, u8)) = match v {
        0 => ((0x14, 0x2a, 0x4a), (0x14, 0x2a, 0x4a)),
        2 => ((0x87, 0xce, 0xfa), (0x07, 0x14, 0x26)),
        4 => ((0x57, 0xb6, 0xf0), (0x07, 0x14, 0x26)),
        8 => ((0x2e, 0x7f, 0xc2), (0xff, 0xff, 0xff)),
        16 => ((0x2a, 0x9d, 0xc2), (0xff, 0xff, 0xff)),
        32 => ((0x1f, 0x9d, 0x8f), (0xff, 0xff, 0xff)),
        64 => ((0x4f, 0xd8, 0xc4), (0x07, 0x14, 0x26)),
        128 => ((0xff, 0xd2, 0x7a), (0x07, 0x14, 0x26)),
        256 => ((0xff, 0xb3, 0x47), (0x07, 0x14, 0x26)),
        512 => ((0xff, 0x9a, 0x50), (0xff, 0xff, 0xff)),
        1024 => ((0xff, 0x8c, 0x42), (0xff, 0xff, 0xff)),
        _ => ((0xe8, 0x6a, 0x2a), (0xff, 0xff, 0xff)), // 2048+
    };
    (
        Color::from_rgb_u8(bg.0, bg.1, bg.2),
        Color::from_rgb_u8(fg.0, fg.1, fg.2),
    )
}

fn sync(app: &AppWindow, model: &Rc<VecModel<Tile>>, g: &Game) {
    for i in 0..16 {
        let v = g.board[i];
        let (bg, fg) = tile_colors(v);
        model.set_row_data(
            i,
            Tile {
                label: if v == 0 {
                    SharedString::new()
                } else {
                    v.to_string().into()
                },
                bg,
                fg,
                font_size: match v {
                    0..=99 => 46,
                    100..=999 => 40,
                    _ => 34,
                },
                pop: g.pop[i],
            },
        );
    }
    app.set_score(g.score);
    app.set_best(g.best.max(g.score));
    app.set_over(g.over);
    app.set_won(g.won);
    app.set_status(
        if g.won {
            format!("You made the ember tile! Score {}", g.score)
        } else if g.over {
            format!("No moves left. Final score {}", g.score)
        } else {
            String::new()
        }
        .into(),
    );
}

fn wire(app: &AppWindow, game: Rc<RefCell<Game>>) -> Rc<VecModel<Tile>> {
    let model = Rc::new(VecModel::from(
        (0..16)
            .map(|_| Tile {
                label: SharedString::new(),
                bg: Color::from_rgb_u8(0x14, 0x2a, 0x4a),
                fg: Color::from_rgb_u8(0xff, 0xff, 0xff),
                font_size: 46,
                pop: false,
            })
            .collect::<Vec<_>>(),
    ));
    app.set_tiles(ModelRc::from(model.clone()));
    sync(app, &model, &game.borrow());

    let weak = app.as_weak();
    let (g2, m2) = (game.clone(), model.clone());
    app.on_key(move |k| {
        let Some(app) = weak.upgrade() else { return };
        match k.as_str() {
            "quit" => {
                let _ = slint::quit_event_loop();
            }
            "restart" => g2.borrow_mut().restart(),
            "left" => g2.borrow_mut().slide(Dir::Left),
            "right" => g2.borrow_mut().slide(Dir::Right),
            "up" => g2.borrow_mut().slide(Dir::Up),
            "down" => g2.borrow_mut().slide(Dir::Down),
            _ => return,
        }
        sync(&app, &m2, &g2.borrow());
    });

    let weak = app.as_weak();
    let (g2, m2) = (game, model.clone());
    app.on_clear_pop(move || {
        let mut g = g2.borrow_mut();
        if g.pop.iter().any(|&p| p) {
            g.pop = [false; 16];
            drop(g);
            if let Some(app) = weak.upgrade() {
                sync(&app, &m2, &g2.borrow());
            }
        }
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

// Keep Model trait in scope for set_row_data on VecModel.
#[allow(dead_code)]
fn _model_len(m: &VecModel<Tile>) -> usize {
    m.row_count()
}
