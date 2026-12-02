#!/usr/bin/env python3
"""Generate the green text-mode ArchiveWiki branding using only the Python standard library."""

import struct
import zlib
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
BRANDING = ROOT / "assets" / "branding"
TERMINAL_BACKGROUND = (16, 27, 19, 255)
TERMINAL_SURFACE = (25, 42, 30, 255)
TERMINAL_DIVIDER = (88, 149, 92, 255)
PHOSPHOR_MUTED = (133, 186, 129, 255)
PHOSPHOR = (178, 237, 172, 255)
PHOSPHOR_BRIGHT = (205, 246, 199, 255)
TRANSPARENT = (0, 0, 0, 0)

FONT = {
    "A": ("01110", "10001", "10001", "11111", "10001", "10001", "10001"),
    "C": ("01111", "10000", "10000", "10000", "10000", "10000", "01111"),
    "E": ("11111", "10000", "10000", "11110", "10000", "10000", "11111"),
    "H": ("10001", "10001", "10001", "11111", "10001", "10001", "10001"),
    "I": ("11111", "00100", "00100", "00100", "00100", "00100", "11111"),
    "K": ("10001", "10010", "10100", "11000", "10100", "10010", "10001"),
    "R": ("11110", "10001", "10001", "11110", "10100", "10010", "10001"),
    "V": ("10001", "10001", "10001", "10001", "10001", "01010", "00100"),
    "W": ("10001", "10001", "10001", "10101", "10101", "10101", "01010"),
}


class Image:
    def __init__(self, width, height, background=TRANSPARENT):
        self.width = width
        self.height = height
        self.pixels = bytearray(background * (width * height))

    def rect(self, x, y, width, height, color):
        for row in range(max(0, y), min(self.height, y + height)):
            start = (row * self.width + max(0, x)) * 4
            end = (row * self.width + min(self.width, x + width)) * 4
            self.pixels[start:end] = bytes(color) * ((end - start) // 4)

    def png(self):
        raw = b"".join(
            b"\0" + self.pixels[row * self.width * 4 : (row + 1) * self.width * 4]
            for row in range(self.height)
        )

        def chunk(kind, data):
            return (
                struct.pack(">I", len(data))
                + kind
                + data
                + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
            )

        return (
            b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", struct.pack(">IIBBBBB", self.width, self.height, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9))
            + chunk(b"IEND", b"")
        )


def draw_mark(image, x, y, cell):
    size = 16 * cell
    image.rect(x, y, size, size, TERMINAL_DIVIDER)
    image.rect(x + cell, y + cell, size - 2 * cell, size - 2 * cell, TERMINAL_BACKGROUND)

    def cells(points, color):
        for col, row in points:
            image.rect(x + col * cell, y + row * cell, cell, cell, color)

    compass = []
    for row in (1, 2, 3):
        compass.extend(((7, row), (8, row)))
    for col in (1, 2, 3):
        compass.extend(((col, 7), (col, 8), (15 - col, 7), (15 - col, 8)))
    for row in (12, 13, 14):
        compass.extend(((7, row), (8, row)))
    cells(compass, PHOSPHOR_MUTED)

    outline = []
    outline.extend((col, 5) for col in range(4, 8))
    outline.extend((col, 5) for col in range(8, 12))
    for row in range(6, 10):
        outline.extend(((3, row), (7, row), (8, row), (12, row)))
    outline.extend((col, 10) for col in range(4, 8))
    outline.extend((col, 10) for col in range(8, 12))
    cells(outline, PHOSPHOR)

    for row in range(6, 10):
        for col in (4, 5, 6, 9, 10, 11):
            image.rect(x + col * cell, y + row * cell, cell, cell, PHOSPHOR_MUTED)
    for row in (7, 8):
        image.rect(x + 4 * cell, y + row * cell, 3 * cell, cell, TERMINAL_BACKGROUND)
        image.rect(x + 9 * cell, y + row * cell, 3 * cell, cell, TERMINAL_BACKGROUND)
    cells(((7, row) for row in range(5, 11)), PHOSPHOR_BRIGHT)
    cells(((8, row) for row in range(5, 11)), PHOSPHOR_BRIGHT)


def draw_wordmark(image, x, y, scale, color):
    for index, letter in enumerate("ARCHIVEWIKI"):
        pattern = FONT[letter]
        for row, bits in enumerate(pattern):
            for col, bit in enumerate(bits):
                if bit == "1":
                    image.rect(
                        x + index * 6 * scale + col * scale,
                        y + row * scale,
                        scale,
                        scale,
                        color,
                    )


def make_logo(wordmark_color):
    image = Image(535, 128)
    draw_mark(image, 8, 8, 7)
    draw_wordmark(image, 140, 43, 6, wordmark_color)
    return image.png()


def make_icon(size, background, margin):
    image = Image(size, size, background)
    mark_size = size - 2 * margin
    draw_mark(image, margin, margin, mark_size // 16)
    return image


def ico_from_png(png, size):
    header = struct.pack("<HHH", 0, 1, 1)
    entry = struct.pack("<BBBBHHII", size, size, 0, 0, 1, 32, len(png), 22)
    return header + entry + png


def main():
    BRANDING.mkdir(parents=True, exist_ok=True)
    (BRANDING / "logo.png").write_bytes(make_logo(PHOSPHOR))
    (BRANDING / "logo_dark.png").write_bytes(make_logo(PHOSPHOR_BRIGHT))

    favicon = make_icon(48, TERMINAL_BACKGROUND, 0)
    (BRANDING / "favicon.ico").write_bytes(ico_from_png(favicon.png(), 48))

    touch = make_icon(180, TERMINAL_SURFACE, 18)
    (BRANDING / "apple-touch-icon.png").write_bytes(touch.png())

    app_icon = make_icon(1024, TERMINAL_SURFACE, 112)
    (ROOT / "assets" / "icon.png").write_bytes(app_icon.png())


if __name__ == "__main__":
    main()
