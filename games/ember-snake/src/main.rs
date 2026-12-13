//! Ember Snake — eat embers, speed up, don't bite yourself.
//! Rust + Slint (software renderer), Timer-driven game clock.
//! Arrows/WASD steer, P/Space pause, R restart, Esc/Q quit.
//! Headless: `ember-snake --screenshot out.png`
mod shot;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use slint::{ComponentHandle, Model, ModelRc, VecModel};

slint::include_modules!();

const W: i32 = 24;
const H: i32 = 16;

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

struct Game {
    snake: VecDeque<(i32, i32)>, // head first
    dir: (i32, i32),
    next_dir: (i32, i32),
    food: (i32, i32),
    score: i32,
    best: i32,
    eaten: i32,
    over: bool,
    playing: bool,
    rng: Rng,
}

impl Game {
    fn new() -> Self {
        let mut g = Game {
            snake: VecDeque::new(),
            dir: (1, 0),
            next_dir: (1, 0),
            food: (18, 8),
            score: 0,
            best: 0,
            eaten: 0,
            over: false,
            playing: true,
            rng: Rng::new(),
        };
        g.reset_body();
        g.place_food();
        g
    }
    fn reset_body(&mut self) {
        self.snake = [(8, 8), (7, 8), (6, 8), (5, 8)].into_iter().collect();
        self.dir = (1, 0);
        self.next_dir = (1, 0);
    }
    fn restart(&mut self) {
        self.reset_body();
        self.score = 0;
        self.eaten = 0;
        self.over = false;
        self.playing = true;
        self.place_food();
    }
    fn place_food(&mut self) {
        loop {
            let p = (self.rng.below(W as usize) as i32, self.rng.below(H as usize) as i32);
            if !self.snake.contains(&p) {
                self.food = p;
                return;
            }
        }
    }
    /// Speed level 1..=10; tick shrinks from 170ms to 70ms.
    fn speed_level(&self) -> i32 {
        (1 + self.eaten / 3).min(10)
    }
    fn tick_ms(&self) -> u64 {
        (170 - (self.speed_level() as u64 - 1) * 11).max(70)
    }
    fn steer(&mut self, d: (i32, i32)) {
        // No instant 180° turns into your own neck.
        if d != (-self.dir.0, -self.dir.1) {
            self.next_dir = d;
        }
    }
    fn tick(&mut self) {
        if self.over || !self.playing {
            return;
        }
        self.dir = self.next_dir;
        let head = self.snake[0];
        let next = (head.0 + self.dir.0, head.1 + self.dir.1);
        let hits_wall = next.0 < 0 || next.0 >= W || next.1 < 0 || next.1 >= H;
        let eats = next == self.food;
        // Tail cell frees up this tick unless we're growing.
        let body_hits = self
            .snake
            .iter()
            .take(if eats { self.snake.len() } else { self.snake.len() - 1 })
            .any(|&p| p == next);
        if hits_wall || body_hits {
            self.over = true;
            self.best = self.best.max(self.score);
            return;
        }
        self.snake.push_front(next);
        if eats {
            self.eaten += 1;
            self.score += 10;
            self.best = self.best.max(self.score);
            self.place_food();
        } else {
            self.snake.pop_back();
        }
    }
    /// Deterministic mid-game pose for screenshots.
    fn demo(&mut self) {
        self.snake = [
            (14, 7), (13, 7), (12, 7), (11, 7), (11, 8), (11, 9), (10, 9), (9, 9), (8, 9),
            (8, 10),
        ]
        .into_iter()
        .collect();
        self.dir = (1, 0);
        self.next_dir = (1, 0);
        self.food = (18, 7);
        self.score = 60;
        self.best = 140;
        self.eaten = 6;
        self.over = false;
        self.playing = false; // frozen pose; overlay suppressed in screenshot sync below
    }
}

fn sync(app: &AppWindow, model: &Rc<VecModel<Seg>>, g: &Game, freeze_overlay: bool) {
    let segs: Vec<Seg> = g
        .snake
        .iter()
        .enumerate()
        .map(|(i, &(x, y))| Seg { x, y, head: i == 0 })
        .collect();
    // Rebuild rows in place so element identity (and x/y animation) survives.
    while model.row_count() > segs.len() {
        model.remove(model.row_count() - 1);
    }
    for (i, s) in segs.iter().enumerate() {
        if i < model.row_count() {
            model.set_row_data(i, s.clone());
        } else {
            model.push(s.clone());
        }
    }
    app.set_food_x(g.food.0);
    app.set_food_y(g.food.1);
    app.set_score(g.score);
    app.set_best(g.best.max(g.score));
    app.set_speed(g.speed_level());
    app.set_over(g.over);
    app.set_playing(g.playing || freeze_overlay);
    app.set_tick_interval(g.tick_ms() as i64); // duration property = ms
    app.set_status(
        if g.over {
            format!("Score {} · length {}", g.score, g.snake.len())
        } else if !g.playing {
            "Take a breath.".into()
        } else {
            String::new()
        }
        .into(),
    );
}

fn wire(app: &AppWindow, game: Rc<RefCell<Game>>, freeze_overlay: bool) -> Rc<VecModel<Seg>> {
    let model = Rc::new(VecModel::<Seg>::default());
    app.set_segments(ModelRc::from(model.clone()));
    sync(app, &model, &game.borrow(), freeze_overlay);

    let weak = app.as_weak();
    let (g2, m2) = (game.clone(), model.clone());
    app.on_tick(move || {
        g2.borrow_mut().tick();
        if let Some(app) = weak.upgrade() {
            sync(&app, &m2, &g2.borrow(), freeze_overlay);
        }
    });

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
                "pause" => {
                    if !g.over {
                        g.playing = !g.playing;
                    }
                }
                "left" => g.steer((-1, 0)),
                "right" => g.steer((1, 0)),
                "up" => g.steer((0, -1)),
                "down" => g.steer((0, 1)),
                _ => return,
            }
        }
        sync(&app, &m2, &g2.borrow(), freeze_overlay);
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
            // freeze_overlay=true: playing=false stops the Timer in the
            // headless render, but no "Paused" overlay covers the board.
            let model = wire(app, game.clone(), true);
            sync(app, &model, &game.borrow(), true);
            app.set_intro(1.0);
        });
    }
    let app = AppWindow::new()?;
    let game = Rc::new(RefCell::new(Game::new()));
    let _model = wire(&app, game, false);
    app.set_intro(1.0);
    app.run()?;
    Ok(())
}
