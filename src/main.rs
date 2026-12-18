mod simulation;
mod terminal;

use simulation::{ColorMode, Scene, Theme};
use std::env;
use std::io::{self, IsTerminal, Write};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SCENES: [&str; 5] = ["ocean", "ripples", "interference", "spiral", "beach"];
const PALETTES: [&str; 8] = [
    "ocean", "sunset", "neon", "magma", "ice", "matrix", "ember", "mono",
];
const RAMPS: [&str; 6] = ["classic", "ascii", "blocks", "shade", "dots", "sea"];

struct Options {
    mode: String,
    palette: String,
    ramp: String,
    color: Option<ColorMode>,
    fps: f64,
    speed: f64,
    amplitude: f64,
    seed: Option<u64>,
    width: Option<usize>,
    height: Option<usize>,
    frames: usize,
    no_hud: bool,
}

struct Runtime {
    theme: Theme,
    scene: Scene,
    rows: Vec<Vec<f64>>,
    width: usize,
    height: usize,
    speed: f64,
    gain: f64,
    paused: bool,
    show_hud: bool,
    helping: bool,
    fps_avg: f64,
    frame_budget: Duration,
    last: Instant,
    deadline: Instant,
    sleep_bias: Duration,
    elapsed: f64,
}

fn main() {
    match parse_args(env::args().skip(1)) {
        Ok(Some(options)) => {
            if let Err(error) = run(options) {
                eprintln!("waves: {error}");
                std::process::exit(1);
            }
        }
        Ok(None) => println!("{}", usage()),
        Err(error) => {
            eprintln!("waves: {error}\n\n{}", usage());
            std::process::exit(2);
        }
    }
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Option<Options>, String> {
    let mut options = Options {
        mode: "ocean".to_owned(),
        palette: "ocean".to_owned(),
        ramp: "classic".to_owned(),
        color: None,
        fps: 30.0,
        speed: 1.0,
        amplitude: 1.0,
        seed: None,
        width: None,
        height: None,
        frames: 0,
        no_hud: false,
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--no-hud" => options.no_hud = true,
            "-m" | "--mode" => options.mode = value(&mut args, &arg)?,
            "-p" | "--palette" => options.palette = value(&mut args, &arg)?,
            "-a" | "--ramp" => options.ramp = value(&mut args, &arg)?,
            "--color" => {
                options.color = Some(
                    value(&mut args, &arg)?
                        .parse()
                        .map_err(|error: String| error)?,
                )
            }
            "--fps" => options.fps = parse_value(&mut args, &arg)?,
            "-s" | "--speed" => options.speed = parse_value(&mut args, &arg)?,
            "--amplitude" => options.amplitude = parse_value(&mut args, &arg)?,
            "--seed" => options.seed = Some(parse_value(&mut args, &arg)?),
            "--width" => options.width = Some(parse_value(&mut args, &arg)?),
            "--height" => options.height = Some(parse_value(&mut args, &arg)?),
            "--frames" => options.frames = parse_value(&mut args, &arg)?,
            _ if arg.starts_with("--") && arg.contains('=') => {
                let (name, value) = arg.split_once('=').unwrap_or_default();
                match name {
                    "--mode" => options.mode = value.to_owned(),
                    "--palette" => options.palette = value.to_owned(),
                    "--ramp" => options.ramp = value.to_owned(),
                    "--color" => options.color = Some(value.parse()?),
                    "--fps" => options.fps = parse_inline(value, name)?,
                    "--speed" => options.speed = parse_inline(value, name)?,
                    "--amplitude" => options.amplitude = parse_inline(value, name)?,
                    "--seed" => options.seed = Some(parse_inline(value, name)?),
                    "--width" => options.width = Some(parse_inline(value, name)?),
                    "--height" => options.height = Some(parse_inline(value, name)?),
                    "--frames" => options.frames = parse_inline(value, name)?,
                    _ => return Err(format!("unknown option: {name}")),
                }
            }
            _ => return Err(format!("unknown option: {arg}")),
        }
    }

    if !SCENES.contains(&options.mode.as_str()) {
        return Err(format!("invalid mode '{}'", options.mode));
    }
    if !PALETTES.contains(&options.palette.as_str()) {
        return Err(format!("invalid palette '{}'", options.palette));
    }
    if !RAMPS.contains(&options.ramp.as_str()) {
        return Err(format!("invalid ramp '{}'", options.ramp));
    }
    if !options.fps.is_finite() || options.fps <= 0.0 {
        return Err("--fps must be a positive finite number".to_owned());
    }
    if Duration::try_from_secs_f64(1.0 / options.fps).is_err() {
        return Err("--fps is outside the supported range".to_owned());
    }
    if !options.speed.is_finite() {
        return Err("--speed must be finite".to_owned());
    }
    if !options.amplitude.is_finite() {
        return Err("--amplitude must be finite".to_owned());
    }
    if options.width.is_some_and(|width| width < 8) {
        return Err("--width must be at least 8".to_owned());
    }
    if options.height.is_some_and(|height| height < 4) {
        return Err("--height must be at least 4".to_owned());
    }
    Ok(Some(options))
}

fn value(args: &mut impl Iterator<Item = String>, option: &str) -> Result<String, String> {
    args.next()
        .ok_or_else(|| format!("{option} requires a value"))
}

fn parse_value<T: std::str::FromStr>(
    args: &mut impl Iterator<Item = String>,
    option: &str,
) -> Result<T, String> {
    let raw = value(args, option)?;
    raw.parse()
        .map_err(|_| format!("invalid value '{raw}' for {option}"))
}

fn parse_inline<T: std::str::FromStr>(raw: &str, option: &str) -> Result<T, String> {
    raw.parse()
        .map_err(|_| format!("invalid value '{raw}' for {option}"))
}

fn run(options: Options) -> io::Result<()> {
    let interactive = io::stdout().is_terminal() && options.frames == 0;
    let (terminal_width, terminal_height) = terminal::size();
    let width = options.width.unwrap_or(terminal_width);
    let height = options.height.unwrap_or(terminal_height);
    let color = options.color.unwrap_or_else(ColorMode::detect);
    let theme = Theme::new(&options.palette, &options.ramp, color);
    let mut scene = Scene::new(&options.mode, random_seed(options.seed));
    scene.resize(width, height);
    let last = Instant::now();
    let frame_budget = Duration::from_secs_f64(1.0 / options.fps);
    let runtime = Runtime {
        theme,
        scene,
        rows: vec![vec![0.0; width]; height],
        width,
        height,
        speed: options.speed,
        gain: options.amplitude,
        paused: false,
        show_hud: interactive && !options.no_hud,
        helping: false,
        fps_avg: options.fps,
        frame_budget,
        last,
        deadline: last,
        sleep_bias: Duration::ZERO,
        elapsed: 0.0,
    };
    if interactive {
        let session = terminal::TerminalSession::enter(true)?;
        run_interactive(options, session, runtime)
    } else {
        let session = terminal::TerminalSession::enter(false)?;
        run_batch(options, session, runtime)
    }
}

fn run_batch(
    options: Options,
    mut session: terminal::TerminalSession,
    mut state: Runtime,
) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    let mut rendered = 0usize;
    loop {
        let now = Instant::now();
        let wall = now.duration_since(state.last).as_secs_f64();
        let dt = if options.frames > 0 {
            state.frame_budget.as_secs_f64()
        } else {
            wall.min(0.1)
        };
        state.last = now;
        if !state.paused {
            state.elapsed += dt * state.speed;
        }
        if state.helping {
            stdout.write_all(help_text().as_bytes())?;
            stdout.flush()?;
            state.helping = false;
            continue;
        }
        let hud = state.show_hud.then(|| {
            hud_text(
                &state.scene,
                &state.theme,
                state.speed,
                state.gain,
                state.paused,
                state.fps_avg,
            )
        });
        let frame = state.scene.render(
            &state.theme,
            &mut state.rows,
            (state.width, state.height),
            state.elapsed,
            state.gain,
            hud.as_deref(),
        );
        stdout.write_all(frame.as_bytes())?;
        stdout.flush()?;
        rendered += 1;
        if options.frames > 0 && rendered >= options.frames {
            break;
        }
        state.fps_avg = state.fps_avg * 0.9 + (1.0 / wall.max(1e-6)) * 0.1;
        if options.frames > 0 {
            continue;
        }
        state.deadline += state.frame_budget;
        let now = Instant::now();
        let delay = state
            .deadline
            .saturating_duration_since(now)
            .saturating_sub(state.sleep_bias);
        if !delay.is_zero() {
            let mark = Instant::now();
            thread::sleep(delay);
            let overshoot = Instant::now().duration_since(mark).saturating_sub(delay);
            state.sleep_bias = duration_scale(state.sleep_bias, 0.8)
                .saturating_add(duration_scale(overshoot, 0.2))
                .min(duration_scale(state.frame_budget, 0.9));
        } else if Instant::now() > state.deadline + state.frame_budget {
            state.deadline = Instant::now();
        }
    }
    session.finish(&mut stdout)?;
    Ok(())
}

fn run_interactive(
    options: Options,
    mut session: terminal::TerminalSession,
    mut state: Runtime,
) -> io::Result<()> {
    let (key_tx, key_rx) = mpsc::channel();
    let _input_thread = terminal::spawn_input_thread(key_tx);
    let mut stdout = io::stdout().lock();
    'animation: loop {
        let now = Instant::now();
        let wall = now.duration_since(state.last).as_secs_f64();
        state.last = now;
        if !state.paused {
            state.elapsed += wall.min(0.1) * state.speed;
        }
        for key in key_rx.try_iter() {
            if state.helping {
                state.helping = false;
                continue;
            }
            match key {
                'q' | '\u{1b}' | '\u{3}' => break 'animation,
                ' ' => state.paused = !state.paused,
                'm' | 'M' => {
                    let step = if key == 'm' { 1isize } else { -1 };
                    let index = SCENES
                        .iter()
                        .position(|name| *name == state.scene.name())
                        .unwrap_or(0) as isize;
                    let next = (index + step).rem_euclid(SCENES.len() as isize) as usize;
                    state.scene = Scene::new(SCENES[next], random_seed(options.seed));
                    state.scene.resize(state.width, state.height);
                }
                'c' | 'C' => {
                    let index = PALETTES
                        .iter()
                        .position(|name| *name == state.theme.palette_name())
                        .unwrap_or(0);
                    let next = cycle_index(index, key == 'c', PALETTES.len());
                    state.theme = Theme::new(
                        PALETTES[next],
                        state.theme.ramp_name(),
                        state.theme.color_mode(),
                    );
                }
                'a' | 'A' => {
                    let index = RAMPS
                        .iter()
                        .position(|name| *name == state.theme.ramp_name())
                        .unwrap_or(0);
                    let next = cycle_index(index, key == 'a', RAMPS.len());
                    state.theme = Theme::new(
                        state.theme.palette_name(),
                        RAMPS[next],
                        state.theme.color_mode(),
                    );
                }
                'r' => state.scene.randomize(),
                'd' => state.scene.poke(state.elapsed),
                '+' | '=' => state.speed = (state.speed * 1.15).min(6.0),
                '-' | '_' => state.speed = (state.speed / 1.15).max(0.05),
                ']' => state.gain = (state.gain * 1.1).min(4.0),
                '[' => state.gain = (state.gain / 1.1).max(0.1),
                'h' => state.show_hud = !state.show_hud,
                '?' => state.helping = true,
                _ => {}
            }
        }
        if state.helping {
            stdout.write_all(b"\x1b[H\x1b[2J\x1b[0m")?;
            stdout.write_all(help_text().as_bytes())?;
            stdout.flush()?;
            thread::sleep(Duration::from_millis(50));
            continue;
        }
        let hud = state.show_hud.then(|| {
            hud_text(
                &state.scene,
                &state.theme,
                state.speed,
                state.gain,
                state.paused,
                state.fps_avg,
            )
        });
        let frame = state.scene.render(
            &state.theme,
            &mut state.rows,
            (state.width, state.height),
            state.elapsed,
            state.gain,
            hud.as_deref(),
        );
        stdout.write_all(frame.as_bytes())?;
        stdout.flush()?;
        state.fps_avg = state.fps_avg * 0.9 + (1.0 / wall.max(1e-6)) * 0.1;
        state.deadline += state.frame_budget;
        let now = Instant::now();
        let delay = state
            .deadline
            .saturating_duration_since(now)
            .saturating_sub(state.sleep_bias);
        if !delay.is_zero() {
            let mark = Instant::now();
            thread::sleep(delay);
            let overshoot = Instant::now().duration_since(mark).saturating_sub(delay);
            state.sleep_bias = duration_scale(state.sleep_bias, 0.8)
                .saturating_add(duration_scale(overshoot, 0.2))
                .min(duration_scale(state.frame_budget, 0.9));
        } else if Instant::now() > state.deadline + state.frame_budget {
            state.deadline = Instant::now();
        }
    }
    session.finish(&mut stdout)?;
    Ok(())
}

fn cycle_index(index: usize, forward: bool, len: usize) -> usize {
    if forward {
        (index + 1) % len
    } else {
        (index + len - 1) % len
    }
}

fn duration_scale(duration: Duration, factor: f64) -> Duration {
    Duration::from_secs_f64(duration.as_secs_f64() * factor)
}

fn random_seed(seed: Option<u64>) -> u64 {
    seed.unwrap_or_else(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos() as u64)
            ^ u64::from(std::process::id())
    })
}

fn hud_text(scene: &Scene, theme: &Theme, speed: f64, gain: f64, paused: bool, fps: f64) -> String {
    format!(
        "{:<12} {:<8} {:<8}  x{speed:.2}  amp {gain:.2}  {}  {fps:4.1} fps   [m]ode [c]olor [a]scii [r]nd [d]rop [?]help [q]uit  {}",
        scene.name(),
        theme.palette_name(),
        theme.ramp_name(),
        if paused { "||" } else { "> " },
        scene.status()
    )
}

fn help_text() -> String {
    [
        "",
        "  ASCII WAVES -- keys",
        "",
        "   q / Esc   quit                 space   pause",
        "   m / M     next / previous scene",
        "   c / C     next / previous palette",
        "   a / A     next / previous character ramp",
        "   r         randomize scene      d       disturb",
        "   + / -     speed                 [ / ]   amplitude",
        "   h         toggle status bar     ?       this help",
        "",
        "  press any key to return",
        "",
    ]
    .join("\r\n")
}

fn usage() -> &'static str {
    "Usage: waves [OPTIONS]\n\
     \n\
     -m, --mode MODE       ocean | ripples | interference | spiral | beach\n\
     -p, --palette NAME    ocean | sunset | neon | magma | ice | matrix | ember | mono\n\
     -a, --ramp NAME       classic | ascii | blocks | shade | dots | sea\n\
         --color MODE      truecolor | 256 | none (NO_COLOR is honored)\n\
         --fps N           target frame rate (default: 30)\n\
     -s, --speed N         time multiplier (default: 1)\n\
         --amplitude N     wave height multiplier (default: 1)\n\
         --seed N          reproducible wave sets\n\
         --width N         override terminal width\n\
         --height N        override terminal height\n\
         --frames N        render N frames and exit\n\
         --no-hud          hide the status bar"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_options_and_rejects_invalid_values() {
        let options = parse_args(
            ["-m", "spiral", "--seed", "42", "--frames", "10"]
                .into_iter()
                .map(str::to_owned),
        )
        .expect("valid options")
        .expect("not help");
        assert_eq!(options.mode, "spiral");
        assert_eq!(options.seed, Some(42));
        assert_eq!(options.frames, 10);

        assert!(parse_args(["--fps", "0"].into_iter().map(str::to_owned)).is_err());
        assert!(parse_args(["--palette", "unknown"].into_iter().map(str::to_owned)).is_err());
        assert!(parse_args(["--help"].into_iter().map(str::to_owned))
            .expect("help option")
            .is_none());
    }

    #[test]
    fn cycles_in_both_directions() {
        assert_eq!(cycle_index(0, false, 4), 3);
        assert_eq!(cycle_index(3, true, 4), 0);
    }
}
