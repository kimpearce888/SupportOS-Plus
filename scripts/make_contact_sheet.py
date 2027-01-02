#!/usr/bin/env python3
"""Tile screenshots into contact sheets so many pages can be reviewed at once.

Usage: make_contact_sheet.py <out.png> <img1> <img2> ... [--cols N] [--label]
"""
import sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont


def main() -> None:
    args = sys.argv[1:]
    cols = 2
    label = True
    files: list[str] = []
    i = 0
    while i < len(args):
        a = args[i]
        if a == "--cols":
            cols = int(args[i + 1]); i += 2
        elif a == "--nolabel":
            label = False; i += 1
        else:
            files.append(a); i += 1
    args_out, files = files[0], files[1:]

    imgs = []
    for f in files:
        p = Path(f)
        im = Image.open(p)
        imgs.append((p.name, im))

    cell_w = 700
    label_h = 26 if label else 0
    scaled = []
    for name, im in imgs:
        r = cell_w / im.width
        h = int(im.height * r)
        scaled.append((name, im.resize((cell_w, h), Image.LANCZOS)))

    rows = (len(scaled) + cols - 1) // cols
    row_heights = []
    for r in range(rows):
        row = scaled[r * cols:(r + 1) * cols]
        row_heights.append(max(im.height for _, im in row) + label_h)

    W = cols * cell_w + (cols + 1) * 8
    H = sum(row_heights) + (rows + 1) * 8
    sheet = Image.new("RGB", (W, H), (24, 24, 28))
    draw = ImageDraw.Draw(sheet)
    try:
        font = ImageFont.truetype(
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 16)
    except OSError:
        font = ImageFont.load_default()

    y = 8
    idx = 0
    for r in range(rows):
        for c in range(cols):
            if idx >= len(scaled):
                break
            name, im = scaled[idx]
            x = 8 + c * (cell_w + 8)
            if label:
                draw.text((x + 2, y + 2), name, fill=(220, 220, 225), font=font)
                sheet.paste(im, (x, y + label_h))
            else:
                sheet.paste(im, (x, y))
            idx += 1
        y += row_heights[r] + 8

    sheet.save(args_out)


if __name__ == "__main__":
    args_out = sys.argv[1] if len(sys.argv) > 1 else "sheet.png"
    main()
