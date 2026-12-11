#!/usr/bin/env python3
"""Generate the chess piece PNGs in assets/pieces/ from a system font
with chess glyphs (Arial Unicode on macOS, DejaVu Sans on Linux).

White pieces: filled glyph, near-white fill, black outline.
Black pieces: filled glyph, near-black fill, light outline.
Regenerate with: python3 tools/make_pieces.py
Requires Pillow. Output: 256x256 transparent PNGs in assets/pieces/
plus a checkerboard contact sheet at /tmp/simplechess-preview.png.
"""
import os
import sys

from PIL import Image, ImageDraw, ImageFont

FONT_CANDIDATES = [
    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    "/System/Library/Fonts/Arial Unicode.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
]

# Filled chess glyphs, one per kind.
GLYPHS = {
    "king": "\u265a",
    "queen": "\u265b",
    "rook": "\u265c",
    "bishop": "\u265d",
    "knight": "\u265e",
    "pawn": "\u265f",
}

SIZE = 256
FONT_SIZE = 205
BASELINE_Y = 218  # shared baseline so pieces sit on the same bottom line

STYLES = {
    "white": {"fill": (250, 250, 250, 255), "stroke": (12, 12, 12, 255), "stroke_width": 9},
    "black": {"fill": (18, 18, 18, 255), "stroke": (228, 228, 228, 255), "stroke_width": 6},
}


def find_font():
    for path in FONT_CANDIDATES:
        if os.path.exists(path):
            return path
    sys.exit(f"error: no chess-capable font found in {FONT_CANDIDATES}")


def render(font_path, glyph, style):
    font = ImageFont.truetype(font_path, FONT_SIZE)
    img = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    draw.text(
        (SIZE // 2, BASELINE_Y),
        glyph,
        font=font,
        anchor="ms",
        fill=style["fill"],
        stroke_width=style["stroke_width"],
        stroke_fill=style["stroke"],
    )
    return img


def main():
    font_path = find_font()
    out_dir = os.path.join(os.path.dirname(__file__), "..", "assets", "pieces")
    os.makedirs(out_dir, exist_ok=True)
    made = {}
    for color, style in STYLES.items():
        for kind, glyph in GLYPHS.items():
            img = render(font_path, glyph, style)
            name = f"{color}-{kind}.png"
            img.save(os.path.join(out_dir, name))
            made[(color, kind)] = img
            print("wrote", name)

    # Checkerboard contact sheet for a quick visual audit.
    sheet = Image.new("RGBA", (6 * 128, 2 * 128), (255, 255, 255, 255))
    sd = ImageDraw.Draw(sheet)
    for y in range(2):
        for x in range(6):
            if (x + y) % 2 == 0:
                sd.rectangle([x * 128, y * 128, (x + 1) * 128, (y + 1) * 128], fill=(138, 90, 51, 255))
            else:
                sd.rectangle([x * 128, y * 128, (x + 1) * 128, (y + 1) * 128], fill=(232, 216, 176, 255))
    for j, color in enumerate(["white", "black"]):
        for i, kind in enumerate(GLYPHS):
            piece = made[(color, kind)].resize((128, 128), Image.LANCZOS)
            sheet.paste(piece, (i * 128, j * 128), piece)
    preview_path = "/tmp/simplechess-preview.png"
    sheet.save(preview_path)
    print("wrote", preview_path)


if __name__ == "__main__":
    main()
