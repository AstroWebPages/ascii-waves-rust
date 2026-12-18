# ascii-waves

An animated ASCII wave simulator for the terminal, ported to Rust. The Rust
binary uses only the standard library and has no Cargo dependencies.

## Build and run

```sh
cargo build --release
cargo run --release
```

Choose a scene, palette, and character ramp:

```sh
cargo run --release -- --mode ripples --palette ice --ramp blocks
cargo run --release -- --mode spiral --palette magma --speed 0.4 --no-hud
cargo run --release -- --mode beach --fps 60
```

The `beach` scene draws a moving shoreline with advancing foam and pale yellow
ASCII sand. It uses ASCII characters even when a Unicode ramp is selected.

`--frames N` renders a fixed number of frames and exits, which is useful for
capturing output and automated checks:

```sh
cargo run --release -- --frames 10 --no-hud
```

The original `waves.py` is retained as a behavioral reference; the Rust
executable does not invoke Python or use the image-capture tools.

## Options

| Option | Values / default |
| --- | --- |
| `-h`, `--help` | Show this help |
| `-m`, `--mode` | `ocean`, `ripples`, `interference`, `spiral`, `beach` (`ocean`) |
| `-p`, `--palette` | `ocean`, `sunset`, `neon`, `magma`, `ice`, `matrix`, `ember`, `mono` (`ocean`) |
| `-a`, `--ramp` | `classic`, `ascii`, `blocks`, `shade`, `dots`, `sea` (`classic`) |
| `--color` | `truecolor`, `256`, `none` (auto-detected; `NO_COLOR` is honored) |
| `--fps` | Target frame rate (`30`) |
| `-s`, `--speed` | Animation speed multiplier (`1`) |
| `--amplitude` | Wave height multiplier (`1`) |
| `--seed` | Seed for reproducible wave sets |
| `--width`, `--height` | Override the detected terminal dimensions |
| `--frames` | Render this many frames, then exit |
| `--no-hud` | Hide the interactive status line |

`--color` explicitly overrides automatic color detection. Without it, color
depth is inferred from `COLORTERM` and `TERM`; setting `NO_COLOR` disables
color output.

## Controls

| Key | Action |
| --- | --- |
| `q` / `Esc` | Quit |
| `space` | Pause or resume |
| `m` / `M` | Next / previous scene |
| `c` / `C` | Next / previous palette |
| `a` / `A` | Next / previous character ramp |
| `r` | Randomize the current scene |
| `d` | Disturb the current scene |
| `+` / `-` | Increase / decrease speed |
| `]` / `[` | Increase / decrease amplitude |
| `h` | Toggle the status line |
| `?` | Show help |

Interactive input uses the platform terminal facilities: `stty` on POSIX
systems and the Windows console API on Windows. The terminal mode, cursor, and
alternate screen are restored when the application exits.

## Implementation

The renderer uses a 4096-entry sine lookup table with integer phase
accumulation, 48 quantized height levels, run-length ANSI color output, and a
2:1 vertical aspect correction. Frame pacing tracks sleep overshoot to stay
near the requested FPS. A supplied seed and fixed `--frames` timestep make
batch output reproducible.

## License

MIT; see [LICENSE](LICENSE).
