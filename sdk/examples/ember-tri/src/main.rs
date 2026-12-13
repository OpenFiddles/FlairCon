//! Ember Tri — FlairCon SDK example.
//! Spinning ember triangle + textured quad. Move with WASD/arrows,
//! D-pad or left stick (any standard controller). Space/A = spin
//! burst + tone. Esc/B = quit.
//!
//! Modes:
//!   ember-tri                          window (vsync on)
//!   ember-tri --backend vulkan|gl|software|auto
//!   ember-tri --screenshot out.png     headless frame + exit
//!   ember-tri --no-vsync

use flaircon_sdk::achievements::Achievements;
use flaircon_sdk::airp_meta::AchievementDef;
use flaircon_sdk::audio::Audio;
use flaircon_sdk::input::{Button, Controller, InputState, Key};
use flaircon_sdk::save::SaveStore;
use flaircon_sdk::{acct, presence, toast, BackendPreference, Renderer, Scene};
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

const GAME: &str = "ember-tri";

fn achievement_defs() -> Vec<AchievementDef> {
    vec![
        AchievementDef {
            id: "first-spin".into(),
            title: "First Spin".into(),
            description: "Launch Ember Tri".into(),
            target: None,
        },
        AchievementDef {
            id: "burst-10".into(),
            title: "Burst x10".into(),
            description: "Trigger 10 spin bursts".into(),
            target: Some(10),
        },
    ]
}

/// Exercise SDK services: presence, save, achievements, audio, toast.
fn sdk_services_demo() -> (Audio, Achievements, SaveStore, u64) {
    let player = acct::current_player();
    println!("player: {} ({})", player.username, player.id);
    let _ = presence::set_now_playing(GAME);

    let saves = SaveStore::new(GAME, &player.id);
    let bursts = saves
        .load::<serde_json::Value>(0)
        .ok()
        .flatten()
        .and_then(|f| f.data["bursts"].as_u64())
        .unwrap_or(0);
    println!("save slot 0: {bursts} bursts so far");

    let mut achievements = Achievements::open(GAME, &player.id, achievement_defs());
    if let Ok(true) = achievements.unlock("first-spin") {
        let _ = toast::toast(GAME, "Achievement unlocked", "First Spin");
        println!("achievement unlocked: First Spin");
    }

    let mut audio = Audio::new();
    println!("audio device: {}", audio.device_name());
    audio.play_tone(660.0, 0.15);
    audio.pump_null(4800);

    (audio, achievements, saves, bursts)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut pref = BackendPreference::Auto;
    let mut screenshot: Option<String> = None;
    let mut vsync = true;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--backend" => {
                i += 1;
                pref = args
                    .get(i)
                    .and_then(|s| BackendPreference::parse(s))
                    .unwrap_or(BackendPreference::Auto);
            }
            "--screenshot" => {
                i += 1;
                screenshot = args.get(i).cloned();
            }
            "--no-vsync" => vsync = false,
            other => eprintln!("unknown arg: {other}"),
        }
        i += 1;
    }

    let (mut audio, mut achievements, saves, mut bursts) = sdk_services_demo();

    if let Some(path) = screenshot {
        let mut renderer = Renderer::new_headless(pref, 1280, 720).expect("renderer");
        println!("backend: {}", renderer.capabilities().summary());
        let scene = Scene { angle: 0.6, ..Default::default() };
        renderer.draw(&scene);
        renderer
            .save_png(std::path::Path::new(&path))
            .expect("save screenshot");
        println!("screenshot: {path}");
        presence::clear_now_playing();
        return;
    }

    let event_loop = EventLoop::new().expect("event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        pref,
        vsync,
        window: None,
        renderer: None,
        input: InputState::default(),
        controller: Controller::open_first(),
        start: Instant::now(),
        last_frame: Instant::now(),
        frames: 0,
        fps_timer: Instant::now(),
        angle: 0.0,
        offset: [0.0, 0.0],
        audio: &mut audio,
        achievements: &mut achievements,
        saves: &saves,
        bursts: &mut bursts,
        confirm_was_down: false,
    };
    event_loop.run_app(&mut app).expect("run");
    presence::clear_now_playing();
}

struct App<'a> {
    pref: BackendPreference,
    vsync: bool,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    input: InputState,
    controller: Controller,
    start: Instant,
    last_frame: Instant,
    frames: u32,
    fps_timer: Instant,
    angle: f32,
    offset: [f32; 2],
    audio: &'a mut Audio,
    achievements: &'a mut Achievements,
    saves: &'a SaveStore,
    bursts: &'a mut u64,
    confirm_was_down: bool,
}

impl ApplicationHandler for App<'_> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let window = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Ember Tri — FlairCon SDK")
                        .with_inner_size(winit::dpi::LogicalSize::new(1280, 720)),
                )
                .expect("window"),
        );
        let renderer = Renderer::new_window(self.pref, window.clone(), self.vsync)
            .expect("renderer");
        println!("backend: {}", renderer.capabilities().summary());
        println!(
            "controller: {}",
            if self.controller.state.connected {
                self.controller.state.name.clone()
            } else {
                "none (keyboard works)".into()
            }
        );
        self.window = Some(window);
        self.renderer = Some(renderer);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(r) = &mut self.renderer {
                    r.resize(size.width, size.height);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    let key = match code {
                        KeyCode::ArrowUp => Some(Key::Up),
                        KeyCode::ArrowDown => Some(Key::Down),
                        KeyCode::ArrowLeft => Some(Key::Left),
                        KeyCode::ArrowRight => Some(Key::Right),
                        KeyCode::Enter => Some(Key::Enter),
                        KeyCode::Escape => Some(Key::Escape),
                        KeyCode::Space => Some(Key::Space),
                        KeyCode::KeyW => Some(Key::W),
                        KeyCode::KeyA => Some(Key::A),
                        KeyCode::KeyS => Some(Key::S),
                        KeyCode::KeyD => Some(Key::D),
                        KeyCode::KeyQ => Some(Key::Q),
                        KeyCode::KeyE => Some(Key::E),
                        _ => None,
                    };
                    if let Some(key) = key {
                        match event.state {
                            ElementState::Pressed => {
                                self.input.keys.insert(key);
                            }
                            ElementState::Released => {
                                self.input.keys.remove(&key);
                            }
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.05);
                self.last_frame = now;

                self.input.controller = self.controller.poll().clone();
                if self.input.back() {
                    event_loop.exit();
                    return;
                }
                let mv = self.input.move_axis();
                self.offset[0] = (self.offset[0] + mv[0] * dt * 0.8).clamp(-0.7, 0.7);
                self.offset[1] = (self.offset[1] + mv[1] * dt * 0.8).clamp(-0.5, 0.5);

                let confirm = self.input.confirm()
                    || self.input.controller.pressed(Button::A);
                if confirm && !self.confirm_was_down {
                    *self.bursts += 1;
                    self.audio.play_tone(880.0, 0.12);
                    let _ = self.saves.save(
                        0,
                        1,
                        &serde_json::json!({"bursts": *self.bursts}),
                    );
                    if let Ok(true) = self.achievements.add_progress("burst-10", 1) {
                        let _ = toast::toast(GAME, "Achievement unlocked", "Burst x10");
                    }
                }
                self.confirm_was_down = confirm;
                self.audio.pump_null(800);

                self.angle = self.start.elapsed().as_secs_f32() * 1.2
                    + *self.bursts as f32 * 0.7;
                let scene = Scene {
                    angle: self.angle,
                    offset: self.offset,
                    ..Default::default()
                };
                if let Some(r) = &mut self.renderer {
                    r.draw(&scene);
                }
                self.frames += 1;
                if self.fps_timer.elapsed().as_secs_f32() >= 1.0 {
                    println!("fps: {}", self.frames);
                    self.frames = 0;
                    self.fps_timer = Instant::now();
                }
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}
