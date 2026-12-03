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


def draw_mark(image, x, y, cell, ink=PHOSPHOR):
    """Draw the book inside terminal brackets, with a block cursor beneath it."""
    def rule(col, row, width, height, color):
        image.rect(x + col * cell, y + row * cell, width * cell, height * cell, color)

    rule(0, 0, 16, 16, TERMINAL_DIVIDER)
    rule(1, 1, 14, 14, TERMINAL_BACKGROUND)

    for col, rail in ((2, 2), (12, 13)):
        rule(col, 3, 2, 1, PHOSPHOR_MUTED)
        rule(rail, 4, 1, 8, PHOSPHOR_MUTED)
        rule(col, 12, 2, 1, PHOSPHOR_MUTED)

    for col in (4, 9):
        rule(col, 4, 3, 1, ink)
        rule(col, 10, 3, 1, ink)
    rule(4, 5, 1, 5, ink)
    rule(11, 5, 1, 5, ink)
    rule(7, 5, 2, 6, ink)
    rule(5, 7, 1, 1, PHOSPHOR_MUTED)
    rule(10, 7, 1, 1, PHOSPHOR_MUTED)
    rule(9, 12, 2, 1, ink)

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
    image = Image(525, 128)
    draw_mark(image, 8, 16, 6, wordmark_color)
    draw_wordmark(image, 124, 43, 6, wordmark_color)
    return image.png()


def make_icon(size, background, margin):
    image = Image(size, size, background)
    cell = (size - 2 * margin) // 16
    inset = (size - 16 * cell) // 2
    draw_mark(image, inset, inset, cell)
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
