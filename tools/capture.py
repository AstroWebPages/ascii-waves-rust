#!/usr/bin/env python3
"""Rasterize waves.py output to PNG frames, for the images in the README.

Rather than approximating the terminal, each frame's text is rendered once by
ImageMagick as a white-on-black mask using a real monospace font, then
multiplied by a per-cell color image sampled up to the same size. The result is
pixel-for-pixel what the terminal shows.

Requires ImageMagick 7 (`magick`). Set WAVES_FONT to a font file if the default
macOS path does not exist. To build an animated GIF from the frames:

    python3 tools/capture.py 64 18 /tmp/frames --mode ocean --frames 24 --fps 15
    ffmpeg -framerate 15 -i /tmp/frames/%05d.png \
      -vf "split[a][b];[a]palettegen=max_colors=48[p];[b][p]paletteuse=dither=none" \
      demo.gif

Usage: capture.py COLS ROWS OUTDIR [waves.py options...]
"""

import os
import re
import subprocess
import sys

FONT = os.environ.get("WAVES_FONT", "/System/Library/Fonts/Menlo.ttc")
POINTSIZE = 15
CELL_W, CELL_H = 9, 18  # what Menlo at 15pt measures out to

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WAVES = os.path.join(ROOT, "waves.py")


def frames(argv, cols, rows):
    """Run waves.py in batch mode and parse each frame into chars + colors."""
    proc = subprocess.run(
        [sys.executable, WAVES, "--color", "truecolor", "--no-hud",
         "--width", str(cols), "--height", str(rows)] + argv,
        capture_output=True, check=True,
    )
    out = []
    for chunk in proc.stdout.decode().split("\x1b[H"):
        if chunk.count("\r\n") < 2:
            continue
        chars, colors = [], []
        for line in chunk.split("\r\n"):
            cl, co = [], []
            cur = (255, 255, 255)
            for tok in re.split(r"(\x1b\[38;2;\d+;\d+;\d+m)", line):
                if tok.startswith("\x1b"):
                    cur = tuple(int(v) for v in re.findall(r"\d+", tok)[2:])
                elif tok:
                    # strip the erase-to-end / reset / trailing newline noise
                    for c in tok.replace("\x1b[K", "").replace("\x1b[0m", "").replace("\n", ""):
                        cl.append(c)
                        co.append(cur)
            if cl:
                chars.append("".join(cl))
                colors.append(co)
        if len(chars) == rows and all(len(c) == cols for c in chars):
            out.append((chars, colors))
    return out


def render(frame, path, tmp):
    chars, colors = frame
    rows, cols = len(chars), len(chars[0])
    w, h = cols * CELL_W, rows * CELL_H

    with open(tmp + ".txt", "w") as f:
        f.write("\n".join(chars))
    with open(tmp + ".ppm", "wb") as f:  # one pixel per character cell
        f.write(b"P6\n%d %d\n255\n" % (cols, rows))
        for row in colors:
            f.write(bytes(v for px in row for v in px))

    subprocess.run(
        ["magick", "-background", "black", "-fill", "white", "-font", FONT,
         "-pointsize", str(POINTSIZE), "label:@" + tmp + ".txt",
         "-crop", "%dx%d+0+0" % (w, h), "+repage",
         "(", tmp + ".ppm", "-sample", "%dx%d!" % (w, h), ")",
         "-compose", "Multiply", "-composite", "-depth", "8", path],
        check=True,
    )


def main():
    if len(sys.argv) < 4:
        sys.exit(__doc__.strip().splitlines()[-1])
    cols, rows, outdir = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
    os.makedirs(outdir, exist_ok=True)
    got = frames(sys.argv[4:], cols, rows)
    for i, frame in enumerate(got):
        render(frame, "%s/%05d.png" % (outdir, i), os.path.join(outdir, "tmp"))
    for leftover in ("tmp.txt", "tmp.ppm"):
        try:
            os.remove(os.path.join(outdir, leftover))
        except OSError:
            pass
    print("%d frames -> %s" % (len(got), outdir))


if __name__ == "__main__":
    main()
