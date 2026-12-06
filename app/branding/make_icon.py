"""Draws the Sunshine Scanner app icon: a sun ring above three lines of water.

Run `py branding/make_icon.py` from the `app` folder, then `npm run tauri -- icon branding/icon.png`
to regenerate every icon size. Only the standard library is used.
"""

import struct
import sys
import zlib
from pathlib import Path

SIZE = 1024
BASALT = (0x26, 0x34, 0x3A)
GLASS = (0xDC, 0xE9, 0xE5)
KELP = (0x47, 0x70, 0x5D)


def coverage(distance: float) -> float:
    """Anti-aliased edge: 1 inside, 0 outside, with a one-pixel ramp."""
    return max(0.0, min(1.0, 0.5 - distance))


def blend(base, color, amount):
    return tuple(round(b + (c - b) * amount) for b, c in zip(base, color))


def rounded_rect_distance(x, y, left, top, right, bottom, radius):
    cx = min(max(x, left + radius), right - radius)
    cy = min(max(y, top + radius), bottom - radius)
    return ((x - cx) ** 2 + (y - cy) ** 2) ** 0.5 - radius


def render():
    rows = []
    sun_x, sun_y, sun_r, sun_w = 512, 400, 190, 54
    lines = [(640, 150, 874, GLASS), (736, 250, 774, GLASS), (832, 360, 664, KELP)]
    line_h = 56
    for py in range(SIZE):
        row = bytearray([0])
        for px in range(SIZE):
            # Transparent outside the rounded square so the icon has soft corners.
            shape = coverage(rounded_rect_distance(px, py, 0, 0, SIZE, SIZE, 210))
            color = BASALT
            d = abs(((px - sun_x) ** 2 + (py - sun_y) ** 2) ** 0.5 - sun_r) - sun_w / 2
            color = blend(color, GLASS, coverage(d))
            for top, left, right, line_color in lines:
                dist = rounded_rect_distance(px, py, left, top, right, top + line_h, line_h / 2)
                color = blend(color, line_color, coverage(dist))
            row.extend((*color, round(255 * shape)))
        rows.append(bytes(row))
    return b"".join(rows)


def png(width, height, raw_rgba):
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(raw_rgba, 9))
        + chunk(b"IEND", b"")
    )


def main():
    out = Path(__file__).with_name("icon.png")
    out.write_bytes(png(SIZE, SIZE, render()))
    print(f"wrote {out}", file=sys.stderr)


if __name__ == "__main__":
    main()
