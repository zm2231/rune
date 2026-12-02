#[cfg(target_os = "macos")]
mod mac;

use rune::{App, AppSpec, Color, El, LoopSpec, col, el, row, text};
use rune_kit::{Kit, Spinner};

pub const ROWS: usize = 16;
pub const ROW_H: f32 = 36.0;
pub const LEAD: f32 = 14.0;
pub const PAD: f32 = 8.0;
const FAINT: f32 = 1.0 / 255.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Dots,
    Rotate,
    Layer,
}

#[derive(Clone, Copy, Debug)]
pub struct Args {
    pub spinners: usize,
    pub kind: Kind,
    pub fps: f32,
    pub linear: bool,
    pub warmup: f64,
    pub seconds: f64,
}

impl Args {
    pub fn parse() -> Args {
        let argv: Vec<String> = std::env::args().collect();
        let get = |name: &str| argv.iter().position(|a| a == name).and_then(|i| argv.get(i + 1)).cloned();
        let kind = match get("--kind").as_deref().unwrap_or("dots") {
            "dots" => Kind::Dots,
            "rotate" => Kind::Rotate,
            "layer" => Kind::Layer,
            other => panic!("--kind {other}: expected dots, rotate or layer"),
        };
        let num = |name: &str, default: f64| get(name).map_or(default, |v| v.parse().unwrap_or_else(|_| panic!("{name} takes a number, not {v}")));
        let args = Args {
            spinners: num("--spinners", 1.0) as usize,
            kind,
            fps: num("--fps", 0.0) as f32,
            linear: match get("--blend").as_deref().unwrap_or("srgb") {
                "srgb" => false,
                "linear" => true,
                other => panic!("--blend {other}: expected srgb or linear"),
            },
            warmup: num("--warmup", 3.0),
            seconds: num("--seconds", 20.0),
        };
        assert!(args.spinners <= ROWS, "--spinners at most {ROWS}");
        args
    }
}

fn ink() -> Color {
    Kit::neutral(true).c.std_text.alpha(FAINT)
}

fn lead(args: Args, i: usize, k: &Kit) -> El {
    if i >= args.spinners || args.kind == Kind::Layer {
        return el().size(LEAD, LEAD);
    }
    match args.kind {
        Kind::Dots => Spinner::new().size(LEAD).color(ink()).build(k),
        _ => el().size(LEAD, LEAD).radius(3.0).fill(ink()).looping(LoopSpec::rotation(1.0)),
    }
}

fn view(args: &Args, _: &mut rune::Cx<Args>) -> El {
    let k = Kit::neutral(true);
    let rows = (0..ROWS).map(|i| {
        row().key(format!("row{i}")).w_full().h(ROW_H).gap(PAD).padding(PAD)
            .child(lead(*args, i, &k))
            .child(col().gap(2.0)
                .child(text(format!("Session {i}")).color(ink()))
                .child(text(format!("Working on step {} of 12: reading crates/rune/src/frame and running the tests", i % 12)).color(ink())))
            .child(el().w_full())
            .child(el().size(48.0, 20.0).radius(6.0).fill(ink()).child(text("Open").color(ink())))
    });
    col().key("list").w_full().h_full().children(rows)
}

fn main() {
    if cfg!(debug_assertions) {
        eprintln!("spinner-cost: build with --profile perf");
        std::process::exit(2);
    }
    let args = Args::parse();
    #[cfg(target_os = "macos")]
    let probe = mac::Probe::start(args);
    let spec = AppSpec::new("Spinner cost", (480.0, ROWS as f32 * ROW_H), Args::parse, view);
    let options = rune::WindowOptions {
        transparent: true, borderless: true, click_through: true, always_on_top: true, resizable: false,
        ..Default::default()
    };
    let mut app = App::new(spec)
        .accessory()
        .configured_options(options.macos(rune::MacWindowOptions::default().shadow(false)));
    if args.fps > 0.0 && args.kind != Kind::Layer {
        app = app.ambient_fps(args.fps);
    }
    if args.linear {
        app = app.srgb_blend(false);
    }
    #[cfg(target_os = "macos")]
    let app = app.on_ready(move |window| probe.ready(window));
    app.run();
}
