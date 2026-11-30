//! Rune Lab: rune-light and rune-fx composited live inside Rune's renderer, with knobs.

#![cfg_attr(not(test), forbid(unsafe_code))]

mod gfx;
mod knobs;
mod reshow;
mod stage;
mod timings;
mod ui;

use knobs::{ALL, Scene, specs};
use reshow::{Gone, Reshow};
use rune::{AppSpec, Key, KeyEvent, Modifier, Tx};
use rune_motion::{Animated, Spring, Vec2, VelocityTracker};

/// What the pointer is holding on the stage.
#[derive(Clone, Copy, Debug)]
pub enum Grab {
    Lamp([f32; 2]),
    Card([f32; 2]),
    Lens([f32; 2]),
    Key(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShotKind {
    /// A ripple across the whole canvas.
    Ripple,
    /// A ripple confined to the inbox card.
    RippleCard,
    /// The send button's ping to the inbox (which ripples on arrival).
    Ping,
    Shockwave,
    /// A lightning strike from the nearer electrode to the click.
    Zap,
    /// A burst of sparkles off the PRO badge.
    Sparkles,
}

#[derive(Clone, Copy, Debug)]
pub struct Shot {
    pub kind: ShotKind,
    /// Canvas points.
    pub at: [f32; 2],
    pub t0: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Perf {
    pub cpu_ms: f32,
    pub gpu_ms: Option<f32>,
    pub draws: u32,
    pub live: bool,
}

pub struct Lab {
    pub scene: Scene,
    pub reduced: bool,
    pub vals: Vec<Vec<f32>>,
    /// Rune's animation clock at the last drawn frame (handlers stamp one-shots with it).
    pub now: f64,
    pub perf: Perf,
    pub lamp: [f32; 2],
    pub keys: Vec<Animated<f32>>,
    pub recording: bool,
    pub uploading: bool,
    pub neon_on: bool,
    /// Taps, pings and shockwaves: each overlaps the ones still running (a bounded pool).
    pub shots: rune_fx::OneShots<Shot>,
    /// The motion card's top-left in canvas points.
    pub card: Animated<Vec2>,
    pub card_vt: VelocityTracker<Vec2>,
    pub lens: [f32; 2],
    pub grab: Option<Grab>,
    pub reshow: Reshow,
}

impl Lab {
    fn new() -> Lab {
        Lab {
            scene: Scene::Lamp,
            reduced: false,
            vals: knobs::defaults(),
            now: 0.0,
            perf: Perf::default(),
            lamp: stage::LAMP_REST,
            keys: (0..stage::KEY_COUNT).map(|_| Animated::new(0.0f32)).collect(),
            recording: true,
            uploading: true,
            neon_on: true,
            shots: rune_fx::OneShots::new(8),
            card: Animated::new(Vec2 { x: stage::CARD_REST[0], y: stage::CARD_REST[1] }),
            card_vt: VelocityTracker::new(),
            lens: stage::LENS_REST,
            grab: None,
            reshow: Reshow::Off,
        }
    }

    /// The current value of `scene`'s knob `id`.
    pub fn k(&self, scene: Scene, id: &str) -> f32 {
        let i = specs(scene).iter().position(|k| k.id == id).unwrap_or_else(|| panic!("no knob {id} in {scene:?}"));
        self.vals[scene.idx()][i]
    }

    pub fn on(&self, scene: Scene, id: &str) -> bool {
        self.k(scene, id) > 0.5
    }

    fn select(&mut self, scene: Scene) {
        if self.scene != scene {
            self.scene = scene;
            self.grab = None;
        }
    }
}

fn on_key(s: &mut Lab, e: &KeyEvent, tx: &mut Tx) -> bool {
    let i = s.scene.idx();
    match e.key {
        Key::Up => s.select(ALL[(i + ALL.len() - 1) % ALL.len()]),
        Key::Down => s.select(ALL[(i + 1) % ALL.len()]),
        _ if e.is_command('r') && s.reshow.ask(tx) => {}
        // Modifier keys alone play the bottom row of the Keys scene, each side its own key.
        Key::Modifier { modifier, pressed } if s.scene == Scene::Keys => {
            let Some(key) = modifier_pad(modifier) else { return false };
            let (to, spring) = if pressed { (1.0, Spring::new(0.1, 0.0)) } else { (0.0, Spring::new(0.25, 0.0)) };
            s.keys[key].animate_to(to, spring, s.now);
        }
        _ => return false,
    }
    true
}

fn modifier_pad(modifier: Modifier) -> Option<usize> {
    let row = stage::KEY_COLS;
    Some(row + match modifier {
        Modifier::ShiftLeft => 0,
        Modifier::Fn => 1,
        Modifier::ControlLeft => 2,
        Modifier::AltLeft => 3,
        Modifier::SuperLeft => 4,
        Modifier::SuperRight => 5,
        Modifier::AltRight => 6,
        Modifier::ControlRight => 7,
        Modifier::ShiftRight => 9,
        _ => return None,
    })
}

/// A throw already in flight at t = 0, for snapshots without a script.
fn thrown(s: &mut Lab) {
    s.scene = Scene::Motion;
    s.card.set(Vec2 { x: -60.0, y: 300.0 });
    s.card.release(Vec2 { x: 2400.0, y: -900.0 }, Vec2 { x: 470.0, y: 160.0 }, Spring::new(0.6, 0.0), 0.0);
}

type SceneSet = (&'static str, fn(&mut Lab));

static SCENES: &[SceneSet] = &[
    ("lamp", |s| s.scene = Scene::Lamp),
    ("flashlight", |s| s.scene = Scene::Flashlight),
    ("gi", |s| s.scene = Scene::Gi),
    ("keys", |s| s.scene = Scene::Keys),
    ("godrays", |s| s.scene = Scene::GodRays),
    ("glow", |s| s.scene = Scene::Glow),
    ("pulses", |s| s.scene = Scene::Pulses),
    ("electric", |s| s.scene = Scene::Electric),
    ("fire", |s| s.scene = Scene::Fire),
    ("motion", |s| s.scene = Scene::Motion),
    ("lens", |s| s.scene = Scene::Lens),
    ("lens-frost", |s| {
        s.scene = Scene::Lens;
        let i = specs(Scene::Lens).iter().position(|k| k.id == "frost").unwrap();
        s.vals[Scene::Lens.idx()][i] = 1.0;
    }),
    ("lens-veil", |s| {
        s.scene = Scene::Lens;
        let set = |vals: &mut [f32], id: &str, v: f32| {
            let i = specs(Scene::Lens).iter().position(|k| k.id == id).unwrap();
            vals[i] = v;
        };
        let row = &mut s.vals[Scene::Lens.idx()];
        set(row, "frost", 1.0);
        set(row, "frost_sigma", 28.0);
        set(row, "veil", 0.6);
    }),
    ("extras", |s| s.scene = Scene::Extras),
    ("motion-thrown", thrown),
    ("fire-reduced", |s| {
        s.scene = Scene::Fire;
        s.reduced = true;
    }),
];

fn poll(s: &mut Lab, _: f64, tx: &mut Tx) -> bool {
    s.reshow.poll(tx);
    false
}

fn spec(title: &'static str) -> AppSpec<Lab> {
    AppSpec::<Lab> {
        min_size: Some((1080.0, 640.0)),
        scenes: SCENES,
        fonts: &[
            include_bytes!("../../../crates/rune/assets/Inter-Regular.ttf"),
            include_bytes!("../../../crates/rune/assets/Inter-Medium.ttf"),
            include_bytes!("../../../crates/rune/assets/Inter-SemiBold.ttf"),
            include_bytes!("../../../themes/opencode/assets/fonts/IBMPlexMono-Medium.ttf"),
        ],
        families: ("Inter", "IBM Plex Mono"),
        on_key: Some(on_key),
        poll: Some(poll),
        ..AppSpec::new(title, (1320.0, 800.0), Lab::new, ui::view)
    }
}

fn main() {
    let started = rune::time::now();
    let mut app = rune::App::new(spec("Rune Lab")).compositor(gfx::LabGfx::named("main")).modifier_keys();
    if let Some(set) = rune::env::var("LAB_SECOND").and_then(|name| SCENES.iter().find(|(n, _)| *n == name).map(|(_, f)| *f)) {
        let at = |name: &str| rune::env::var(name).and_then(|v| std::time::Duration::try_from_secs_f64(v.parse().ok()?).ok());
        let first = match (at("LAB_RESHOW_AT"), at("LAB_REOPEN_AT")) {
            (Some(after), _) => Reshow::Hide(started + after, Gone::Hidden),
            (None, Some(after)) => Reshow::Hide(started + after, Gone::Closed),
            (None, None) => Reshow::Idle,
        };
        let mut second = rune::App::new(spec("Rune Lab 2"))
            .init(move || {
                let mut s = Lab::new();
                set(&mut s);
                s
            })
            .compositor(gfx::LabGfx::named("second"))
            .modifier_keys();
        if matches!(first, Reshow::Hide(_, Gone::Closed)) { second = second.release_gpu_when_closed(); }
        let (_, window) = app.window(rune::WindowSpec::from_app("second", second));
        reshow::set_second(window);
        app = app.init(move || Lab { reshow: first, ..Lab::new() });
    }
    app.run();
}
