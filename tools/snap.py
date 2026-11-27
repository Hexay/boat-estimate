"""Screenshot the dashboard: run it in a detached tmux pane, press keys, render the pane to PNG.

uv run --with pillow --with pyte tools/snap.py out.png [--cols 120 --rows 40 --wait 8 --keys Right a]
"""

import argparse
import subprocess
import time
from pathlib import Path

import pyte
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/boat-estimate"
FONT = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"
FONT_BOLD = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf"
BG, FG = (11, 17, 32), (226, 232, 240)
NAMED = {"black": (0, 0, 0), "red": (205, 49, 49), "green": (13, 188, 121), "yellow": (229, 229, 16),
         "blue": (36, 114, 200), "magenta": (188, 63, 188), "cyan": (17, 168, 205), "white": (229, 229, 229)}


def color(c, default):
    if c == "default":
        return default
    if c in NAMED:
        return NAMED[c]
    try:
        return tuple(int(c[i:i + 2], 16) for i in (0, 2, 4))
    except ValueError:
        return default


def capture(args) -> str:
    name = f"snap{int(time.time() * 1000)}"
    cmd = f"{BIN} {' '.join(args.args)}; sleep 600"
    subprocess.run(["tmux", "new-session", "-d", "-s", name, "-x", str(args.cols), "-y", str(args.rows), cmd], check=True)
    try:
        time.sleep(args.wait)
        for key in args.keys:
            subprocess.run(["tmux", "send-keys", "-t", name, key], check=True)
            time.sleep(0.4)
        return subprocess.run(["tmux", "capture-pane", "-p", "-e", "-t", name], check=True, capture_output=True, text=True).stdout
    finally:
        subprocess.run(["tmux", "kill-session", "-t", name], check=False)


def render(text: str, cols: int, rows: int, out: Path) -> None:
    screen = pyte.Screen(cols, rows)
    # A trailing newline would scroll the top row off the virtual screen.
    pyte.Stream(screen).feed(text.rstrip("\n").replace("\n", "\r\n"))
    font, bold = ImageFont.truetype(FONT, 15), ImageFont.truetype(FONT_BOLD, 15)
    cw, ch = 9, 19
    img = Image.new("RGB", (cols * cw, rows * ch), BG)
    draw = ImageDraw.Draw(img)
    for y in range(rows):
        for x in range(cols):
            cell = screen.buffer[y][x]
            fg, bg = color(cell.fg, FG), color(cell.bg, BG)
            if cell.reverse:
                fg, bg = bg, fg
            draw.rectangle([x * cw, y * ch, (x + 1) * cw - 1, (y + 1) * ch - 1], fill=bg)
            code = ord(cell.data[0]) if cell.data else 0
            if 0x2581 <= code <= 0x2588:
                top = (y + 1) * ch - round((code - 0x2580) / 8 * ch)
                draw.rectangle([x * cw, top, (x + 1) * cw - 1, (y + 1) * ch - 1], fill=fg)
            elif 0x2589 <= code <= 0x258F:
                right = x * cw + round((0x2590 - code) / 8 * cw)
                draw.rectangle([x * cw, y * ch, right - 1, (y + 1) * ch - 1], fill=fg)
            elif cell.data.strip():
                draw.text((x * cw, y * ch), cell.data, fill=fg, font=bold if cell.bold else font)
    img.save(out)


def main() -> None:
    p = argparse.ArgumentParser()
    p.add_argument("out", type=Path)
    p.add_argument("--cols", type=int, default=120)
    p.add_argument("--rows", type=int, default=40)
    p.add_argument("--wait", type=float, default=8)
    p.add_argument("--keys", nargs="*", default=[])
    p.add_argument("--args", nargs="*", default=[])
    args = p.parse_args()
    render(capture(args), args.cols, args.rows, args.out)
    print(args.out)


if __name__ == "__main__":
    main()
