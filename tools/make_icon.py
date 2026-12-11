#!/usr/bin/env python3
"""Generate assets/icon.png: the SimpleChess app/window icon.

Design: deep-green rounded square, a 2x2 board check in the middle
(board colors match PLAN.md section 6.1), the white knight piece
centered on top. Regenerate with: py -3 tools/make_icon.py
"""
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "icon.png"
KNIGHT = ROOT / "assets" / "pieces" / "white-knight.png"

SIZE = 256
BG = (31, 92, 66, 255)        # deep green
LIGHT = (232, 216, 176, 255)  # board light square
DARK = (138, 90, 51, 255)     # board dark square


def main():
    icon = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    draw = ImageDraw.Draw(icon)
    draw.rounded_rectangle([0, 0, SIZE - 1, SIZE - 1], radius=56, fill=BG)

    # 2x2 checkerboard centered, 176px.
    x0 = (SIZE - 176) // 2
    half = 88
    draw.rectangle([x0, x0, x0 + half - 1, x0 + half - 1], fill=LIGHT)
    draw.rectangle([x0 + half, x0, x0 + 2 * half - 1, x0 + half - 1], fill=DARK)
    draw.rectangle([x0, x0 + half, x0 + half - 1, x0 + 2 * half - 1], fill=DARK)
    draw.rectangle([x0 + half, x0 + half, x0 + 2 * half - 1, x0 + 2 * half - 1], fill=LIGHT)

    knight = Image.open(KNIGHT).convert("RGBA").resize((150, 150), Image.LANCZOS)
    pos = (SIZE - 150) // 2
    icon.alpha_composite(knight, (pos, pos))

    OUT.parent.mkdir(parents=True, exist_ok=True)
    icon.save(OUT)
    print(f"wrote {OUT} ({SIZE}x{SIZE})")


if __name__ == "__main__":
    main()
