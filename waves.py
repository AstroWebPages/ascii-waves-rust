#!/usr/bin/env python3
"""ASCII wave simulator with ANSI colors.

Renders animated wave fields in the terminal: open-ocean swell, expanding
droplet ripples, multi-source interference and rotating spirals. No
dependencies -- pure standard library.

Run it and press ? for the key bindings.
"""

from __future__ import annotations

import argparse
import math
import os
import random
import signal
import sys
import time

try:  # POSIX interactive input
    import select
    import termios
    import tty

    HAS_TTY = True
except ImportError:  # pragma: no cover - Windows
    HAS_TTY = False


# --------------------------------------------------------------------------
# Fast sine: a lookup table indexed by an integer phase. Because the index is
# linear in the phase, phases can be summed as plain integers, which is what
# makes the per-cell inner loops cheap.
# --------------------------------------------------------------------------

SIN_BITS = 12
SIN_N = 1 << SIN_BITS
SIN_MASK = SIN_N - 1
SIN_SCALE = SIN_N / (2.0 * math.pi)
SIN = [math.sin(i * 2.0 * math.pi / SIN_N) for i in range(SIN_N)]

# Terminal cells are about twice as tall as they are wide.
ASPECT = 2.0

LEVELS = 48  # quantization steps of the height field


# --------------------------------------------------------------------------
# Palettes
# --------------------------------------------------------------------------

PALETTES = {
    "ocean": [(2, 8, 40), (5, 45, 105), (10, 130, 180), (90, 215, 230), (235, 253, 255)],
    "sunset": [(20, 8, 38), (95, 25, 78), (205, 70, 60), (250, 165, 55), (255, 242, 200)],
    "neon": [(8, 0, 28), (75, 0, 135), (200, 20, 175), (60, 220, 255), (232, 255, 255)],
    "magma": [(2, 2, 8), (85, 18, 88), (198, 58, 58), (250, 158, 38), (255, 252, 220)],
    "ice": [(4, 10, 26), (28, 68, 112), (92, 162, 200), (182, 226, 246), (255, 255, 255)],
    "matrix": [(0, 6, 0), (0, 55, 18), (0, 148, 48), (85, 232, 112), (222, 255, 222)],
    "ember": [(10, 4, 4), (70, 18, 10), (168, 52, 18), (240, 140, 40), (255, 232, 170)],
    "mono": [(12, 12, 12), (72, 72, 72), (140, 140, 140), (205, 205, 205), (255, 255, 255)],
}

RAMPS = {
    "ascii": " .`',:;i!lIr*+=?xXH#W%@",
    "classic": " .:-=+*#%@",
    "blocks": " ▁▂▃▄▅▆▇█",
    "shade": " ·░▒▓█",
    "dots": " ⠁⠃⠇⠏⠟⠿⡿⣿",
    "sea": " .~-^=≈≡#█",
}


def lerp_stops(stops, n):
    """Expand a list of RGB stops into n interpolated RGB tuples."""
    out = []
    segs = len(stops) - 1
    for i in range(n):
        p = i / (n - 1) * segs
        s = min(int(p), segs - 1)
        f = p - s
        a, b = stops[s], stops[s + 1]
        out.append(
            (
                int(a[0] + (b[0] - a[0]) * f + 0.5),
                int(a[1] + (b[1] - a[1]) * f + 0.5),
                int(a[2] + (b[2] - a[2]) * f + 0.5),
            )
        )
    return out


def rgb_to_256(r, g, b):
    """Nearest xterm-256 index for an RGB triple."""
    if abs(r - g) < 12 and abs(g - b) < 12 and abs(r - b) < 12:
        gray = (r + g + b) // 3
        if gray < 8:
            return 16
        if gray > 248:
            return 231
        return 232 + (gray - 8) * 24 // 240
    q = lambda v: (v * 5 + 127) // 255  # noqa: E731
    return 16 + 36 * q(r) + 6 * q(g) + q(b)


class Theme:
    """Precomputed per-level escape sequence + glyph pairs."""

    def __init__(self, palette, ramp, color_mode):
        self.palette_name = palette
        self.ramp_name = ramp
        self.color_mode = color_mode
        colors = lerp_stops(PALETTES[palette], LEVELS)
        ramp_chars = RAMPS[ramp]
        self.esc = []
        self.ch = []
        for i, (r, g, b) in enumerate(colors):
            if color_mode == "truecolor":
                self.esc.append("\x1b[38;2;%d;%d;%dm" % (r, g, b))
            elif color_mode == "256":
                self.esc.append("\x1b[38;5;%dm" % rgb_to_256(r, g, b))
            else:
                self.esc.append("")
            self.ch.append(ramp_chars[i * len(ramp_chars) // LEVELS])


# --------------------------------------------------------------------------
# Scenes
# --------------------------------------------------------------------------


class Scene:
    name = "scene"

    def __init__(self, rng):
        self.rng = rng
        self.w = 0
        self.h = 0

    def resize(self, w, h):
        self.w, self.h = w, h
        self.rebuild()

    def rebuild(self):
        pass

    def randomize(self):
        self.rebuild()

    def poke(self, t=0.0):
        """User-triggered disturbance (the 'd' key)."""

    def field(self, out, t):
        """Fill `out` (a list of H row-lists) with heights in roughly [-1, 1]."""
        raise NotImplementedError

    def status(self):
        return ""


class Ocean(Scene):
    """Sum of directional sine waves with a deep-water dispersion relation."""

    name = "ocean"

    def __init__(self, rng, count=5, chop=True):
        super().__init__(rng)
        self.count = count
        self.chop = chop
        self.wind = rng.uniform(0, 2 * math.pi)
        self.waves = []

    def randomize(self):
        self.wind = self.rng.uniform(0, 2 * math.pi)
        self.rebuild()

    def poke(self, t=0.0):
        """A gust: nudge the wind and reshuffle the swell."""
        self.wind += self.rng.uniform(-0.7, 0.7)
        self.rebuild()

    def rebuild(self):
        if not self.w:
            return
        rng = self.rng
        self.waves = []
        weights = []
        specs = []
        for i in range(self.count):
            long_wave = i < max(1, self.count // 2)
            lam = rng.uniform(26.0, 60.0) if long_wave else rng.uniform(7.0, 20.0)
            spread = 0.35 if long_wave else 1.0
            ang = self.wind + rng.uniform(-spread, spread)
            k = 2.0 * math.pi / lam
            omega = 2.2 * math.sqrt(k)  # deep-water: long waves travel faster
            weight = lam ** 0.75
            specs.append((k, ang, omega, rng.uniform(0, 2 * math.pi)))
            weights.append(weight)
        if self.chop and self.count >= 3:
            # A little fine texture riding on top of the swell.
            k = 2.0 * math.pi / 4.5
            specs.append((k, self.wind + rng.uniform(-0.4, 0.4), 2.2 * math.sqrt(k),
                          rng.uniform(0, 2 * math.pi)))
            weights.append(sum(weights) * 0.06)
        total = sum(weights)
        for (k, ang, omega, phase), weight in zip(specs, weights):
            kx = k * math.cos(ang)
            ky = k * math.sin(ang)
            col = [int((kx * x + phase) * SIN_SCALE) for x in range(self.w)]
            row = [int(ky * y * ASPECT * SIN_SCALE) for y in range(self.h)]
            self.waves.append((weight / total * 1.35, omega, col, row))

    def field(self, out, t):
        for y in range(self.h):
            row = out[y]
            for i in range(self.w):
                row[i] = 0.0
        sin = SIN
        mask = SIN_MASK
        for amp, omega, col, rowidx in self.waves:
            drift = int(-omega * t * SIN_SCALE)
            for y in range(self.h):
                base = rowidx[y] + drift
                dst = out[y]
                out[y] = [v + amp * sin[(c + base) & mask] for v, c in zip(dst, col)]
        # Sharpen crests / flatten troughs, Gerstner-ish.
        for y in range(self.h):
            out[y] = [v * (0.62 + 0.38 * v * v) + 0.12 * v * v for v in out[y]]

    def status(self):
        return "wind %3d deg  waves %d" % (int(math.degrees(self.wind)) % 360, len(self.waves))


class RadialScene(Scene):
    """Base for scenes built from point sources with cached radius grids."""

    def cache(self, cx, cy):
        """Flat per-cell radius grid for a source at (cx, cy) in cell units."""
        w, h = self.w, self.h
        grid = []
        for y in range(h):
            dy2 = ((y - cy) * ASPECT) ** 2
            grid.append([math.sqrt((x - cx) ** 2 + dy2) for x in range(w)])
        return grid


class Ripples(RadialScene):
    """Expanding wave packets from droplet impacts."""

    name = "ripples"
    MAX = 7

    def __init__(self, rng, auto=True):
        super().__init__(rng)
        self.auto = auto
        self.drops = []
        self.next_drop = 0.0
        self.env = None
        self.env_span = 26.0

    def rebuild(self):
        self.drops = []
        self.next_drop = 0.0
        n = 96
        span = self.env_span
        # env[i] samples a gaussian over d = (i - n) / n * span, so the packet
        # peaks exactly on the ring front and dies off within +/- span cells.
        self.env = [math.exp(-((i / n - 1.0) * span * 0.16) ** 2) for i in range(n * 2 + 1)]
        self.env_n = n

    def randomize(self):
        self.rebuild()

    def poke(self, t=0.0, x=None, y=None):
        if not self.w:
            return
        cx = self.rng.uniform(0.1, 0.9) * self.w if x is None else x
        cy = self.rng.uniform(0.1, 0.9) * self.h if y is None else y
        lam = self.rng.uniform(5.0, 11.0)
        k = 2.0 * math.pi / lam
        speed = self.rng.uniform(7.0, 13.0)
        grid = self.cache(cx, cy)
        phase = [[int(k * r * SIN_SCALE) for r in row] for row in grid]
        self.drops.append(
            {
                "t0": t,
                "r": grid,
                "p": phase,
                "omega": k * speed,
                "speed": speed,
                "amp": self.rng.uniform(0.75, 1.15),
                "decay": self.rng.uniform(0.16, 0.3),
            }
        )
        if len(self.drops) > self.MAX:
            self.drops.pop(0)

    def field(self, out, t):
        if self.auto and t >= self.next_drop:
            self.poke(t=t)
            self.next_drop = t + self.rng.uniform(0.5, 1.9)
        for y in range(self.h):
            row = out[y]
            for i in range(self.w):
                row[i] = 0.0
        sin = SIN
        mask = SIN_MASK
        env = self.env
        n = self.env_n
        span = self.env_span
        scale = n / span
        alive = []
        for d in self.drops:
            age = t - d["t0"]
            level = d["amp"] * math.exp(-d["decay"] * age)
            if level < 0.02:
                continue
            alive.append(d)
            front = d["speed"] * age
            drift = int(-d["omega"] * age * SIN_SCALE)
            for y in range(self.h):
                rrow = d["r"][y]
                prow = d["p"][y]
                dst = out[y]
                for x in range(self.w):
                    idx = int((rrow[x] - front) * scale) + n
                    if 0 <= idx <= 2 * n:
                        e = env[idx]
                        if e > 0.004:
                            dst[x] += level * e * sin[(prow[x] + drift) & mask]
        self.drops = alive

    def status(self):
        return "drops %d/%d" % (len(self.drops), self.MAX)


class Interference(RadialScene):
    """Steady point sources beating against each other."""

    name = "interference"

    def __init__(self, rng, count=3):
        super().__init__(rng)
        self.count = count
        self.sources = []

    def randomize(self):
        self.count = self.rng.choice([2, 2, 3, 3, 4, 5])
        self.rebuild()

    def rebuild(self):
        if not self.w:
            return
        rng = self.rng
        self.sources = []
        for _ in range(self.count):
            cx = rng.uniform(0.12, 0.88) * self.w
            cy = rng.uniform(0.12, 0.88) * self.h
            lam = rng.uniform(6.0, 13.0)
            k = 2.0 * math.pi / lam
            omega = k * rng.uniform(6.0, 10.0)
            grid = self.cache(cx, cy)
            phase = [[int(k * r * SIN_SCALE) for r in row] for row in grid]
            fall = [[1.0 / (1.0 + 0.035 * r) for r in row] for row in grid]
            self.sources.append((phase, fall, omega, 1.5 / self.count))

    def poke(self, t=0.0):
        self.rebuild()

    def field(self, out, t):
        for y in range(self.h):
            row = out[y]
            for i in range(self.w):
                row[i] = 0.0
        sin = SIN
        mask = SIN_MASK
        for phase, fall, omega, amp in self.sources:
            drift = int(-omega * t * SIN_SCALE)
            for y in range(self.h):
                dst = out[y]
                out[y] = [
                    v + amp * f * sin[(p + drift) & mask]
                    for v, p, f in zip(dst, phase[y], fall[y])
                ]

    def status(self):
        return "sources %d" % len(self.sources)


class Spiral(RadialScene):
    """Rotating spiral arms -- a rotor wave."""

    name = "spiral"

    def __init__(self, rng):
        super().__init__(rng)
        self.arms = 3
        self.phase = None

    def randomize(self):
        self.arms = self.rng.choice([1, 2, 2, 3, 3, 4, 5])
        self.rebuild()

    def poke(self, t=0.0):
        self.arms = self.arms % 6 + 1
        self.rebuild()

    def rebuild(self):
        if not self.w:
            return
        cx, cy = self.w * 0.5, self.h * 0.5
        lam = 11.0
        k = 2.0 * math.pi / lam
        self.omega = k * 7.0
        self.phase = []
        self.fall = []
        for y in range(self.h):
            dy = (y - cy) * ASPECT
            prow = []
            frow = []
            for x in range(self.w):
                dx = x - cx
                r = math.sqrt(dx * dx + dy * dy)
                th = math.atan2(dy, dx)
                prow.append(int((k * r + self.arms * th) * SIN_SCALE))
                frow.append(min(1.0, 0.35 + r / 30.0) / (1.0 + 0.012 * r))
            self.phase.append(prow)
            self.fall.append(frow)

    def field(self, out, t):
        sin = SIN
        mask = SIN_MASK
        drift = int(-self.omega * t * SIN_SCALE)
        for y in range(self.h):
            out[y] = [
                1.25 * f * sin[(p + drift) & mask] for p, f in zip(self.phase[y], self.fall[y])
            ]

    def status(self):
        return "arms %d" % self.arms


SCENES = ["ocean", "ripples", "interference", "spiral"]


def make_scene(name, rng):
    if name == "ocean":
        return Ocean(rng)
    if name == "ripples":
        return Ripples(rng)
    if name == "interference":
        return Interference(rng)
    if name == "spiral":
        return Spiral(rng)
    raise ValueError(name)


# --------------------------------------------------------------------------
# Renderer
# --------------------------------------------------------------------------


class Renderer:
    def __init__(self, theme):
        self.theme = theme

    def frame(self, rows, w, h, gain, hud=None):
        esc = self.theme.esc
        ch = self.theme.ch
        half = (LEVELS - 1) * 0.5
        top = LEVELS - 1
        colored = bool(esc[0])
        parts = ["\x1b[H"]
        for y in range(h):
            prev = -1
            line = []
            add = line.append
            for v in rows[y]:
                q = int((v * gain + 1.0) * half + 0.5)
                if q < 0:
                    q = 0
                elif q > top:
                    q = top
                if colored and q != prev:
                    add(esc[q])
                    prev = q
                add(ch[q])
            parts.append("".join(line))
            parts.append("\x1b[K")
            if y != h - 1:
                parts.append("\r\n")
        out = "".join(parts)
        if hud:
            out += "\x1b[%d;1H\x1b[0m\x1b[7m %s \x1b[0m\x1b[K" % (h, hud[: max(0, w - 2)])
        return out + "\x1b[0m"


HELP = [
    "",
    "  ASCII WAVES -- keys",
    "",
    "   q / Esc   quit              space   pause",
    "   m / M     next / prev scene     r   randomize scene",
    "   c / C     next / prev palette   a   next character ramp",
    "   + -       speed                [ ]  amplitude",
    "   d         drop / re-seed sources",
    "   h         toggle status bar     ?   this help",
    "",
    "  press any key to return",
    "",
]


# --------------------------------------------------------------------------
# Terminal plumbing
# --------------------------------------------------------------------------


class RawTerminal:
    def __init__(self, stream):
        self.stream = stream
        self.fd = stream.fileno()
        self.saved = None

    def __enter__(self):
        if HAS_TTY and self.stream.isatty():
            self.saved = termios.tcgetattr(self.fd)
            tty.setcbreak(self.fd)
        return self

    def __exit__(self, *exc):
        if self.saved is not None:
            termios.tcsetattr(self.fd, termios.TCSADRAIN, self.saved)

    def keys(self):
        if self.saved is None:
            return []
        out = []
        while select.select([self.fd], [], [], 0)[0]:
            data = os.read(self.fd, 64).decode("utf-8", "replace")
            if not data:
                break
            i = 0
            while i < len(data):
                c = data[i]
                if c == "\x1b" and data[i + 1 : i + 2] == "[":
                    out.append({"A": "up", "B": "down", "C": "right", "D": "left"}.get(
                        data[i + 2 : i + 3], "esc"))
                    i += 3
                else:
                    out.append(c)
                    i += 1
        return out


def detect_color_mode(force=None):
    if force:
        return force
    if os.environ.get("NO_COLOR"):
        return "none"
    if os.environ.get("COLORTERM", "").lower() in ("truecolor", "24bit"):
        return "truecolor"
    term = os.environ.get("TERM", "")
    if "256" in term or term.startswith(("xterm", "screen", "tmux", "alacritty", "kitty")):
        return "truecolor" if term.startswith(("kitty", "alacritty", "wezterm")) else "256"
    if not term or term == "dumb":
        return "none"
    return "256"


def term_size(fallback=(80, 24)):
    try:
        size = os.get_terminal_size()
        return max(8, size.columns), max(4, size.lines)
    except OSError:
        return fallback


# --------------------------------------------------------------------------
# Main loop
# --------------------------------------------------------------------------


def run(args):
    rng = random.Random(args.seed)
    color_mode = detect_color_mode(args.color)
    theme = Theme(args.palette, args.ramp, color_mode)
    renderer = Renderer(theme)
    scene_idx = SCENES.index(args.mode)
    scene = make_scene(SCENES[scene_idx], rng)

    interactive = sys.stdout.isatty() and args.frames == 0
    w, h = term_size()
    if args.width:
        w = args.width
    if args.height:
        h = args.height

    rows = [[0.0] * w for _ in range(h)]
    scene.resize(w, h)

    speed = args.speed
    gain = args.amplitude
    paused = False
    show_hud = interactive and not args.no_hud
    helping = False
    resized = [False]
    fps_avg = args.fps  # seeded so the first readings aren't nonsense

    if HAS_TTY and interactive and hasattr(signal, "SIGWINCH"):
        signal.signal(signal.SIGWINCH, lambda *_: resized.__setitem__(0, True))

    out = sys.stdout
    if interactive:
        out.write("\x1b[?1049h\x1b[?25l")  # alt screen, hide cursor
        out.flush()

    t = 0.0
    frame_budget = 1.0 / args.fps
    last = time.perf_counter()
    deadline = last
    sleep_bias = 0.0
    frames = 0

    try:
        with RawTerminal(sys.stdin) as term:
            while True:
                now = time.perf_counter()
                wall = now - last
                # Batch renders advance on a fixed timestep so output is
                # reproducible regardless of how fast the machine is.
                dt = frame_budget if args.frames else min(wall, 0.1)
                last = now
                if not paused:
                    t += dt * speed

                for key in term.keys():
                    if helping:
                        helping = False
                        continue
                    if key in ("q", "\x1b", "esc", "\x03"):
                        return
                    elif key == " ":
                        paused = not paused
                    elif key in ("m", "M", "right", "left"):
                        step = 1 if key in ("m", "right") else -1
                        scene_idx = (scene_idx + step) % len(SCENES)
                        scene = make_scene(SCENES[scene_idx], rng)
                        scene.resize(w, h)
                    elif key in ("c", "C"):
                        names = list(PALETTES)
                        i = names.index(theme.palette_name)
                        i = (i + (1 if key == "c" else -1)) % len(names)
                        theme = Theme(names[i], theme.ramp_name, color_mode)
                        renderer.theme = theme
                    elif key in ("a", "A"):
                        names = list(RAMPS)
                        i = names.index(theme.ramp_name)
                        i = (i + (1 if key == "a" else -1)) % len(names)
                        theme = Theme(theme.palette_name, names[i], color_mode)
                        renderer.theme = theme
                    elif key == "r":
                        scene.randomize()
                    elif key == "d":
                        scene.poke(t=t)
                    elif key in ("+", "=", "up"):
                        speed = min(6.0, speed * 1.15)
                    elif key in ("-", "_", "down"):
                        speed = max(0.05, speed / 1.15)
                    elif key == "]":
                        gain = min(4.0, gain * 1.1)
                    elif key == "[":
                        gain = max(0.1, gain / 1.1)
                    elif key == "h":
                        show_hud = not show_hud
                    elif key == "?":
                        helping = True

                if resized[0]:
                    resized[0] = False
                    nw, nh = term_size((w, h))
                    if args.width:  # explicit sizes stay pinned across resizes
                        nw = args.width
                    if args.height:
                        nh = args.height
                    if (nw, nh) != (w, h):
                        w, h = nw, nh
                        rows = [[0.0] * w for _ in range(h)]
                        scene.resize(w, h)
                        out.write("\x1b[2J")

                if helping:
                    out.write("\x1b[H\x1b[2J\x1b[0m")
                    out.write("\r\n".join(HELP))
                    out.flush()
                    time.sleep(0.05)
                    continue

                scene.field(rows, t)
                hud = None
                if show_hud:
                    hud = (
                        "%-12s %-8s %-8s  x%.2f  amp %.2f  %s  %4.1f fps   "
                        "[m]ode [c]olor [a]scii [r]nd [d]rop [?]help [q]uit"
                        % (
                            scene.name,
                            theme.palette_name,
                            theme.ramp_name,
                            speed,
                            gain,
                            "||" if paused else "> ",
                            fps_avg,
                        )
                    )
                out.write(renderer.frame(rows, w, h, gain, hud))
                out.flush()

                frames += 1
                if args.frames and frames >= args.frames:
                    return

                fps_avg = fps_avg * 0.9 + (1.0 / max(wall, 1e-6)) * 0.1
                if args.frames:
                    continue

                # Pace to the target fps. time.sleep() overshoots by several
                # milliseconds on some platforms (~8ms on macOS), so track the
                # error and ask for that much less next time.
                deadline += frame_budget
                delay = deadline - time.perf_counter() - sleep_bias
                if delay > 0:
                    mark = time.perf_counter()
                    time.sleep(delay)
                    over = (time.perf_counter() - mark) - delay
                    sleep_bias = min(frame_budget * 0.9, max(0.0, sleep_bias * 0.8 + over * 0.2))
                elif time.perf_counter() > deadline + frame_budget:
                    deadline = time.perf_counter()  # fell behind, resync
    except KeyboardInterrupt:
        pass
    finally:
        if interactive:
            out.write("\x1b[0m\x1b[?25h\x1b[?1049l")
        else:
            out.write("\x1b[0m\n")
        out.flush()


def main(argv=None):
    p = argparse.ArgumentParser(
        prog="waves",
        description="Animated ASCII wave simulator with ANSI colors.",
        epilog="Keys: q quit, space pause, m mode, c palette, a ramp, r randomize, "
        "d drop, +/- speed, [/] amplitude, ? help",
    )
    p.add_argument("-m", "--mode", choices=SCENES, default="ocean", help="starting scene")
    p.add_argument("-p", "--palette", choices=sorted(PALETTES), default="ocean")
    p.add_argument("-a", "--ramp", choices=sorted(RAMPS), default="classic")
    p.add_argument("--color", choices=["truecolor", "256", "none"], help="force color mode")
    p.add_argument("--fps", type=float, default=30.0)
    p.add_argument("-s", "--speed", type=float, default=1.0)
    p.add_argument("--amplitude", type=float, default=1.0)
    p.add_argument("--seed", type=int, default=None)
    p.add_argument("--width", type=int, help="override terminal width")
    p.add_argument("--height", type=int, help="override terminal height")
    p.add_argument("--frames", type=int, default=0, help="render N frames then exit (non-interactive)")
    p.add_argument("--no-hud", action="store_true", help="hide the status bar")
    args = p.parse_args(argv)
    run(args)


if __name__ == "__main__":
    main()
