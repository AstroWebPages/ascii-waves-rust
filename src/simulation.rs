use std::f64::consts::PI;
use std::sync::OnceLock;

const SIN_BITS: usize = 12;
const SIN_LEN: usize = 1 << SIN_BITS;
const SIN_MASK: usize = SIN_LEN - 1;
const SIN_SCALE: f64 = SIN_LEN as f64 / (2.0 * PI);
const ASPECT: f64 = 2.0;
pub const HEIGHT_LEVELS: usize = 48;

static SIN_TABLE: OnceLock<[f64; SIN_LEN]> = OnceLock::new();

fn sine_table() -> &'static [f64; SIN_LEN] {
    SIN_TABLE.get_or_init(|| std::array::from_fn(|i| (i as f64 * 2.0 * PI / SIN_LEN as f64).sin()))
}

fn sine(phase: i64) -> f64 {
    sine_table()[(phase as usize) & SIN_MASK]
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ColorMode {
    Truecolor,
    Ansi256,
    None,
}

impl ColorMode {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "truecolor" => Ok(Self::Truecolor),
            "256" => Ok(Self::Ansi256),
            "none" => Ok(Self::None),
            _ => Err(format!("invalid color mode '{value}'")),
        }
    }

    pub fn detect() -> Self {
        if std::env::var_os("NO_COLOR").is_some() {
            return Self::None;
        }
        let color_term = std::env::var("COLORTERM")
            .unwrap_or_default()
            .to_lowercase();
        if color_term == "truecolor" || color_term == "24bit" {
            return Self::Truecolor;
        }
        let term = std::env::var("TERM").unwrap_or_default().to_lowercase();
        if term.contains("256")
            || ["xterm", "screen", "tmux", "alacritty", "kitty"]
                .iter()
                .any(|prefix| term.starts_with(prefix))
        {
            if ["kitty", "alacritty", "wezterm"]
                .iter()
                .any(|prefix| term.starts_with(prefix))
            {
                Self::Truecolor
            } else {
                Self::Ansi256
            }
        } else if term.is_empty() || term == "dumb" {
            Self::None
        } else {
            Self::Ansi256
        }
    }
}

impl std::str::FromStr for ColorMode {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

#[derive(Clone)]
struct Rgb(u8, u8, u8);

const PALETTE_STOPS: &[(&str, &[Rgb])] = &[
    (
        "ocean",
        &[
            Rgb(2, 8, 40),
            Rgb(5, 45, 105),
            Rgb(10, 130, 180),
            Rgb(90, 215, 230),
            Rgb(235, 253, 255),
        ],
    ),
    (
        "sunset",
        &[
            Rgb(20, 8, 38),
            Rgb(95, 25, 78),
            Rgb(205, 70, 60),
            Rgb(250, 165, 55),
            Rgb(255, 242, 200),
        ],
    ),
    (
        "neon",
        &[
            Rgb(8, 0, 28),
            Rgb(75, 0, 135),
            Rgb(200, 20, 175),
            Rgb(60, 220, 255),
            Rgb(232, 255, 255),
        ],
    ),
    (
        "magma",
        &[
            Rgb(2, 2, 8),
            Rgb(85, 18, 88),
            Rgb(198, 58, 58),
            Rgb(250, 158, 38),
            Rgb(255, 252, 220),
        ],
    ),
    (
        "ice",
        &[
            Rgb(4, 10, 26),
            Rgb(28, 68, 112),
            Rgb(92, 162, 200),
            Rgb(182, 226, 246),
            Rgb(255, 255, 255),
        ],
    ),
    (
        "matrix",
        &[
            Rgb(0, 6, 0),
            Rgb(0, 55, 18),
            Rgb(0, 148, 48),
            Rgb(85, 232, 112),
            Rgb(222, 255, 222),
        ],
    ),
    (
        "ember",
        &[
            Rgb(10, 4, 4),
            Rgb(70, 18, 10),
            Rgb(168, 52, 18),
            Rgb(240, 140, 40),
            Rgb(255, 232, 170),
        ],
    ),
    (
        "mono",
        &[
            Rgb(12, 12, 12),
            Rgb(72, 72, 72),
            Rgb(140, 140, 140),
            Rgb(205, 205, 205),
            Rgb(255, 255, 255),
        ],
    ),
];

const RAMPS: &[(&str, &str)] = &[
    ("classic", " .:-=+*#%@"),
    ("ascii", " .`',:;i!lIr*+=?xXH#W%@"),
    ("blocks", " ▁▂▃▄▅▆▇█"),
    ("shade", " ·░▒▓█"),
    ("dots", " ⠁⠃⠇⠏⠟⠿⡿⣿"),
    ("sea", " .~-^=≈≡#█"),
];

pub struct Theme {
    palette: String,
    ramp: String,
    mode: ColorMode,
    escapes: Vec<String>,
    glyphs: Vec<char>,
}

impl Theme {
    pub fn new(palette: &str, ramp: &str, mode: ColorMode) -> Self {
        let stops = PALETTE_STOPS
            .iter()
            .find(|(name, _)| *name == palette)
            .map_or(PALETTE_STOPS[0].1, |(_, stops)| *stops);
        let ramp_chars: Vec<char> = RAMPS
            .iter()
            .find(|(name, _)| *name == ramp)
            .map_or(RAMPS[0].1, |(_, chars)| *chars)
            .chars()
            .collect();
        let colors = interpolate(stops);
        let mut escapes = Vec::with_capacity(HEIGHT_LEVELS);
        let mut glyphs = Vec::with_capacity(HEIGHT_LEVELS);
        for (index, Rgb(red, green, blue)) in colors.into_iter().enumerate() {
            let escape = match mode {
                ColorMode::Truecolor => format!("\x1b[38;2;{red};{green};{blue}m"),
                ColorMode::Ansi256 => format!("\x1b[38;5;{}m", rgb_to_256(red, green, blue)),
                ColorMode::None => String::new(),
            };
            escapes.push(escape);
            glyphs.push(ramp_chars[index * ramp_chars.len() / HEIGHT_LEVELS]);
        }
        Self {
            palette: palette.to_owned(),
            ramp: ramp.to_owned(),
            mode,
            escapes,
            glyphs,
        }
    }

    pub fn palette_name(&self) -> &str {
        &self.palette
    }

    pub fn ramp_name(&self) -> &str {
        &self.ramp
    }

    pub fn color_mode(&self) -> ColorMode {
        self.mode
    }

    pub fn frame(
        &self,
        rows: &[Vec<f64>],
        width: usize,
        height: usize,
        gain: f64,
        hud: Option<&str>,
    ) -> String {
        let mut output = String::with_capacity(width.saturating_mul(height).saturating_mul(8));
        output.push_str("\x1b[H");
        for (y, row) in rows.iter().take(height).enumerate() {
            let mut previous = usize::MAX;
            for value in row.iter().take(width) {
                let raw = ((*value * gain + 1.0) * (HEIGHT_LEVELS - 1) as f64 * 0.5 + 0.5) as i32;
                let level = raw.clamp(0, (HEIGHT_LEVELS - 1) as i32) as usize;
                if self.mode != ColorMode::None && level != previous {
                    output.push_str(&self.escapes[level]);
                    previous = level;
                }
                output.push(self.glyphs[level]);
            }
            output.push_str("\x1b[K");
            if y + 1 < height {
                output.push_str("\r\n");
            }
        }
        if let Some(hud) = hud {
            output.push_str(&format!(
                "\x1b[{};1H\x1b[0m\x1b[7m {} \x1b[0m\x1b[K",
                height,
                hud.chars()
                    .take(width.saturating_sub(2))
                    .collect::<String>()
            ));
        }
        output.push_str("\x1b[0m");
        output
    }
}

fn interpolate(stops: &[Rgb]) -> Vec<Rgb> {
    let segments = stops.len() - 1;
    (0..HEIGHT_LEVELS)
        .map(|index| {
            let position = index as f64 / (HEIGHT_LEVELS - 1) as f64 * segments as f64;
            let segment = (position as usize).min(segments - 1);
            let fraction = position - segment as f64;
            let a = &stops[segment];
            let b = &stops[segment + 1];
            Rgb(
                (f64::from(a.0) + f64::from(b.0 as i16 - a.0 as i16) * fraction + 0.5) as u8,
                (f64::from(a.1) + f64::from(b.1 as i16 - a.1 as i16) * fraction + 0.5) as u8,
                (f64::from(a.2) + f64::from(b.2 as i16 - a.2 as i16) * fraction + 0.5) as u8,
            )
        })
        .collect()
}

fn rgb_to_256(red: u8, green: u8, blue: u8) -> u8 {
    let (r, g, b) = (i32::from(red), i32::from(green), i32::from(blue));
    if (r - g).abs() < 12 && (g - b).abs() < 12 && (r - b).abs() < 12 {
        let gray = (r + g + b) / 3;
        if gray < 8 {
            return 16;
        }
        if gray > 248 {
            return 231;
        }
        return (232 + (gray - 8) * 24 / 240) as u8;
    }
    let quantize = |value: i32| (value * 5 + 127) / 255;
    (16 + 36 * quantize(r) + 6 * quantize(g) + quantize(b)) as u8
}

#[derive(Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9e37_79b9_7f4a_7c15
        } else {
            seed
        })
    }

    fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }

    fn range(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }

    fn choose(&mut self, choices: &[usize]) -> usize {
        choices[(self.next_u64() as usize) % choices.len()]
    }
}

#[derive(Clone)]
struct OceanWave {
    amplitude: f64,
    omega: f64,
    columns: Vec<i64>,
    rows: Vec<i64>,
}

struct Ocean {
    width: usize,
    height: usize,
    wind: f64,
    count: usize,
    chop: bool,
    waves: Vec<OceanWave>,
}

impl Ocean {
    fn new(rng: &mut Rng) -> Self {
        Self {
            width: 0,
            height: 0,
            wind: rng.range(0.0, 2.0 * PI),
            count: 5,
            chop: true,
            waves: Vec::new(),
        }
    }

    fn resize(&mut self, width: usize, height: usize, rng: &mut Rng) {
        self.width = width;
        self.height = height;
        self.rebuild(rng);
    }

    fn rebuild(&mut self, rng: &mut Rng) {
        if self.width == 0 {
            return;
        }
        let mut specs = Vec::new();
        let mut weights = Vec::new();
        for index in 0..self.count {
            let long_wave = index < (self.count / 2).max(1);
            let wavelength = if long_wave {
                rng.range(26.0, 60.0)
            } else {
                rng.range(7.0, 20.0)
            };
            let spread: f64 = if long_wave { 0.35 } else { 1.0 };
            let angle = self.wind + rng.range(-spread, spread);
            let k = 2.0 * PI / wavelength;
            let weight = wavelength.powf(0.75);
            specs.push((k, angle, 2.2 * k.sqrt(), rng.range(0.0, 2.0 * PI)));
            weights.push(weight);
        }
        if self.chop && self.count >= 3 {
            let k = 2.0 * PI / 4.5;
            specs.push((
                k,
                self.wind + rng.range(-0.4, 0.4),
                2.2 * k.sqrt(),
                rng.range(0.0, 2.0 * PI),
            ));
            weights.push(weights.iter().sum::<f64>() * 0.06);
        }
        let total: f64 = weights.iter().sum();
        self.waves = specs
            .into_iter()
            .zip(weights)
            .map(|((k, angle, omega, phase), weight)| {
                let kx = k * angle.cos();
                let ky = k * angle.sin();
                OceanWave {
                    amplitude: weight / total * 1.35,
                    omega,
                    columns: (0..self.width)
                        .map(|x| ((kx * x as f64 + phase) * SIN_SCALE) as i64)
                        .collect(),
                    rows: (0..self.height)
                        .map(|y| (ky * y as f64 * ASPECT * SIN_SCALE) as i64)
                        .collect(),
                }
            })
            .collect();
    }

    fn field(&self, out: &mut [Vec<f64>], time: f64) {
        for row in out.iter_mut().take(self.height) {
            row.fill(0.0);
        }
        for wave in &self.waves {
            let drift = (-wave.omega * time * SIN_SCALE) as i64;
            for (y, row) in out.iter_mut().take(self.height).enumerate() {
                let base = wave.rows[y] + drift;
                for (value, column_phase) in row.iter_mut().take(self.width).zip(&wave.columns) {
                    *value += wave.amplitude * sine(*column_phase + base);
                }
            }
        }
        for row in out.iter_mut().take(self.height) {
            for value in row.iter_mut().take(self.width) {
                let v = *value;
                *value = v * (0.62 + 0.38 * v * v) + 0.12 * v * v;
            }
        }
    }

    fn randomize(&mut self, rng: &mut Rng) {
        self.wind = rng.range(0.0, 2.0 * PI);
        self.rebuild(rng);
    }

    fn poke(&mut self, rng: &mut Rng) {
        self.wind += rng.range(-0.7, 0.7);
        self.rebuild(rng);
    }

    fn status(&self) -> String {
        format!(
            "wind {:3} deg  waves {}",
            self.wind.to_degrees() as i32 % 360,
            self.waves.len()
        )
    }
}

struct DropWave {
    started: f64,
    radii: Vec<Vec<f64>>,
    phases: Vec<Vec<i64>>,
    omega: f64,
    speed: f64,
    amplitude: f64,
    decay: f64,
}

struct Ripples {
    width: usize,
    height: usize,
    auto: bool,
    drops: Vec<DropWave>,
    next_drop: f64,
    envelope: Vec<f64>,
    envelope_n: usize,
    envelope_span: f64,
}

impl Ripples {
    const MAX_DROPS: usize = 7;

    fn new() -> Self {
        Self {
            width: 0,
            height: 0,
            auto: true,
            drops: Vec::new(),
            next_drop: 0.0,
            envelope: Vec::new(),
            envelope_n: 96,
            envelope_span: 26.0,
        }
    }

    fn resize(&mut self, width: usize, height: usize) {
        self.width = width;
        self.height = height;
        self.rebuild();
    }

    fn rebuild(&mut self) {
        self.drops.clear();
        self.next_drop = 0.0;
        let n = self.envelope_n;
        self.envelope = (0..=2 * n)
            .map(|i| (-((i as f64 / n as f64 - 1.0) * self.envelope_span * 0.16).powi(2)).exp())
            .collect();
    }

    fn add_drop(&mut self, time: f64, rng: &mut Rng) {
        if self.width == 0 {
            return;
        }
        let cx = rng.range(0.1, 0.9) * self.width as f64;
        let cy = rng.range(0.1, 0.9) * self.height as f64;
        let k = 2.0 * PI / rng.range(5.0, 11.0);
        let speed = rng.range(7.0, 13.0);
        let mut radii = Vec::with_capacity(self.height);
        let mut phases = Vec::with_capacity(self.height);
        for y in 0..self.height {
            let dy = (y as f64 - cy) * ASPECT;
            let mut radius_row = Vec::with_capacity(self.width);
            let mut phase_row = Vec::with_capacity(self.width);
            for x in 0..self.width {
                let dx = x as f64 - cx;
                let radius = (dx * dx + dy * dy).sqrt();
                radius_row.push(radius);
                phase_row.push((k * radius * SIN_SCALE) as i64);
            }
            radii.push(radius_row);
            phases.push(phase_row);
        }
        self.drops.push(DropWave {
            started: time,
            radii,
            phases,
            omega: k * speed,
            speed,
            amplitude: rng.range(0.75, 1.15),
            decay: rng.range(0.16, 0.3),
        });
        if self.drops.len() > Self::MAX_DROPS {
            self.drops.remove(0);
        }
    }

    fn field(&mut self, out: &mut [Vec<f64>], time: f64, rng: &mut Rng) {
        if self.auto && time >= self.next_drop {
            self.add_drop(time, rng);
            self.next_drop = time + rng.range(0.5, 1.9);
        }
        for row in out.iter_mut().take(self.height) {
            row.fill(0.0);
        }
        let scale = self.envelope_n as f64 / self.envelope_span;
        let mut alive = Vec::with_capacity(self.drops.len());
        for drop in self.drops.drain(..) {
            let age = time - drop.started;
            let level = drop.amplitude * (-drop.decay * age).exp();
            if level < 0.02 {
                continue;
            }
            let front = drop.speed * age;
            let drift = (-drop.omega * age * SIN_SCALE) as i64;
            for (y, row) in out.iter_mut().take(self.height).enumerate() {
                for (x, value) in row.iter_mut().take(self.width).enumerate() {
                    let index =
                        ((drop.radii[y][x] - front) * scale) as isize + self.envelope_n as isize;
                    if index >= 0 && (index as usize) < self.envelope.len() {
                        let envelope = self.envelope[index as usize];
                        if envelope > 0.004 {
                            *value += level * envelope * sine(drop.phases[y][x] + drift);
                        }
                    }
                }
            }
            alive.push(drop);
        }
        self.drops = alive;
    }

    fn randomize(&mut self) {
        self.rebuild();
    }

    fn status(&self) -> String {
        format!("drops {}/{}", self.drops.len(), Self::MAX_DROPS)
    }
}

struct Source {
    phases: Vec<Vec<i64>>,
    falloff: Vec<Vec<f64>>,
    omega: f64,
    amplitude: f64,
}

struct Interference {
    width: usize,
    height: usize,
    count: usize,
    sources: Vec<Source>,
}

impl Interference {
    fn new() -> Self {
        Self {
            width: 0,
            height: 0,
            count: 3,
            sources: Vec::new(),
        }
    }

    fn resize(&mut self, width: usize, height: usize, rng: &mut Rng) {
        self.width = width;
        self.height = height;
        self.rebuild(rng);
    }

    fn rebuild(&mut self, rng: &mut Rng) {
        if self.width == 0 {
            return;
        }
        self.sources.clear();
        for _ in 0..self.count {
            let cx = rng.range(0.12, 0.88) * self.width as f64;
            let cy = rng.range(0.12, 0.88) * self.height as f64;
            let k = 2.0 * PI / rng.range(6.0, 13.0);
            let omega = k * rng.range(6.0, 10.0);
            let mut phases = Vec::with_capacity(self.height);
            let mut falloff = Vec::with_capacity(self.height);
            for y in 0..self.height {
                let dy = (y as f64 - cy) * ASPECT;
                let mut phase_row = Vec::with_capacity(self.width);
                let mut falloff_row = Vec::with_capacity(self.width);
                for x in 0..self.width {
                    let dx = x as f64 - cx;
                    let radius = (dx * dx + dy * dy).sqrt();
                    phase_row.push((k * radius * SIN_SCALE) as i64);
                    falloff_row.push(1.0 / (1.0 + 0.035 * radius));
                }
                phases.push(phase_row);
                falloff.push(falloff_row);
            }
            self.sources.push(Source {
                phases,
                falloff,
                omega,
                amplitude: 1.5 / self.count as f64,
            });
        }
    }

    fn field(&self, out: &mut [Vec<f64>], time: f64) {
        for row in out.iter_mut().take(self.height) {
            row.fill(0.0);
        }
        for source in &self.sources {
            let drift = (-source.omega * time * SIN_SCALE) as i64;
            for (y, row) in out.iter_mut().take(self.height).enumerate() {
                for (x, value) in row.iter_mut().take(self.width).enumerate() {
                    *value +=
                        source.amplitude * source.falloff[y][x] * sine(source.phases[y][x] + drift);
                }
            }
        }
    }

    fn randomize(&mut self, rng: &mut Rng) {
        self.count = rng.choose(&[2, 2, 3, 3, 4, 5]);
        self.rebuild(rng);
    }

    fn poke(&mut self, rng: &mut Rng) {
        self.rebuild(rng);
    }

    fn status(&self) -> String {
        format!("sources {}", self.sources.len())
    }
}

struct Spiral {
    width: usize,
    height: usize,
    arms: usize,
    omega: f64,
    phases: Vec<Vec<i64>>,
    falloff: Vec<Vec<f64>>,
}

impl Spiral {
    fn new() -> Self {
        Self {
            width: 0,
            height: 0,
            arms: 3,
            omega: 0.0,
            phases: Vec::new(),
            falloff: Vec::new(),
        }
    }

    fn resize(&mut self, width: usize, height: usize) {
        self.width = width;
        self.height = height;
        self.rebuild();
    }

    fn rebuild(&mut self) {
        if self.width == 0 {
            return;
        }
        let cx = self.width as f64 * 0.5;
        let cy = self.height as f64 * 0.5;
        let k = 2.0 * PI / 11.0;
        self.omega = k * 7.0;
        self.phases.clear();
        self.falloff.clear();
        for y in 0..self.height {
            let dy = (y as f64 - cy) * ASPECT;
            let mut phase_row = Vec::with_capacity(self.width);
            let mut falloff_row = Vec::with_capacity(self.width);
            for x in 0..self.width {
                let dx = x as f64 - cx;
                let radius = (dx * dx + dy * dy).sqrt();
                let angle = dy.atan2(dx);
                phase_row.push(((k * radius + self.arms as f64 * angle) * SIN_SCALE) as i64);
                falloff_row.push((0.35 + radius / 30.0).min(1.0) / (1.0 + 0.012 * radius));
            }
            self.phases.push(phase_row);
            self.falloff.push(falloff_row);
        }
    }

    fn field(&self, out: &mut [Vec<f64>], time: f64) {
        let drift = (-self.omega * time * SIN_SCALE) as i64;
        for (y, row) in out.iter_mut().take(self.height).enumerate() {
            for (x, value) in row.iter_mut().take(self.width).enumerate() {
                *value = 1.25 * self.falloff[y][x] * sine(self.phases[y][x] + drift);
            }
        }
    }

    fn randomize(&mut self, rng: &mut Rng) {
        self.arms = rng.choose(&[1, 2, 2, 3, 3, 4, 5]);
        self.rebuild();
    }

    fn poke(&mut self) {
        self.arms = self.arms % 6 + 1;
        self.rebuild();
    }

    fn status(&self) -> String {
        format!("arms {}", self.arms)
    }
}

pub(super) struct Scene {
    kind: SceneKind,
    rng: Rng,
}

enum SceneKind {
    Ocean(Ocean),
    Ripples(Ripples),
    Interference(Interference),
    Spiral(Spiral),
}

impl Scene {
    pub fn new(name: &str, seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let kind = match name {
            "ripples" => SceneKind::Ripples(Ripples::new()),
            "interference" => SceneKind::Interference(Interference::new()),
            "spiral" => SceneKind::Spiral(Spiral::new()),
            _ => SceneKind::Ocean(Ocean::new(&mut rng)),
        };
        Self { kind, rng }
    }

    pub fn name(&self) -> &'static str {
        match &self.kind {
            SceneKind::Ocean(..) => "ocean",
            SceneKind::Ripples(..) => "ripples",
            SceneKind::Interference(..) => "interference",
            SceneKind::Spiral(..) => "spiral",
        }
    }

    pub fn resize(&mut self, width: usize, height: usize) {
        match &mut self.kind {
            SceneKind::Ocean(scene) => scene.resize(width, height, &mut self.rng),
            SceneKind::Ripples(scene) => scene.resize(width, height),
            SceneKind::Interference(scene) => {
                scene.resize(width, height, &mut self.rng);
            }
            SceneKind::Spiral(scene) => scene.resize(width, height),
        }
    }

    pub fn field(&mut self, out: &mut [Vec<f64>], time: f64) {
        match &mut self.kind {
            SceneKind::Ocean(scene) => scene.field(out, time),
            SceneKind::Ripples(scene) => scene.field(out, time, &mut self.rng),
            SceneKind::Interference(scene) => scene.field(out, time),
            SceneKind::Spiral(scene) => scene.field(out, time),
        }
    }

    pub fn randomize(&mut self) {
        match &mut self.kind {
            SceneKind::Ocean(scene) => scene.randomize(&mut self.rng),
            SceneKind::Ripples(scene) => scene.randomize(),
            SceneKind::Interference(scene) => scene.randomize(&mut self.rng),
            SceneKind::Spiral(scene) => scene.randomize(&mut self.rng),
        }
    }

    pub fn poke(&mut self, time: f64) {
        match &mut self.kind {
            SceneKind::Ocean(scene) => scene.poke(&mut self.rng),
            SceneKind::Ripples(scene) => scene.add_drop(time, &mut self.rng),
            SceneKind::Interference(scene) => scene.poke(&mut self.rng),
            SceneKind::Spiral(scene) => scene.poke(),
        }
    }

    pub fn status(&self) -> String {
        match &self.kind {
            SceneKind::Ocean(scene) => scene.status(),
            SceneKind::Ripples(scene) => scene.status(),
            SceneKind::Interference(scene) => scene.status(),
            SceneKind::Spiral(scene) => scene.status(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_seed_produces_repeatable_fields() {
        let mut first = Scene::new("ocean", 17);
        let mut second = Scene::new("ocean", 17);
        first.resize(24, 8);
        second.resize(24, 8);
        let mut a = vec![vec![0.0; 24]; 8];
        let mut b = vec![vec![0.0; 24]; 8];
        first.field(&mut a, 0.25);
        second.field(&mut b, 0.25);
        assert_eq!(a, b);
    }

    #[test]
    fn renderer_emits_one_color_change_per_run() {
        let theme = Theme::new("ocean", "classic", ColorMode::Truecolor);
        let frame = theme.frame(&[vec![0.0, 0.0, 0.0, 0.0]], 4, 1, 1.0, None);
        assert_eq!(frame.matches("\x1b[38;2;").count(), 1);

        let plain =
            Theme::new("mono", "classic", ColorMode::None).frame(&[vec![0.0]], 1, 1, 1.0, None);
        assert!(!plain.contains("\x1b[38;"));
    }
}
