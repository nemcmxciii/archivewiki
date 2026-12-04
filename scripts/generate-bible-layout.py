#!/usr/bin/env python3
"""Generate layout metadata for the bundled WEB chapters without replacing their text.

To regenerate: python3 scripts/generate-bible-layout.py /path/to/WEB.zip
To check the metadata against the bundled chapters: python3 scripts/generate-bible-layout.py --check
"""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path
import re
import xml.etree.ElementTree as ET
from zipfile import ZipFile


ROOT = Path(__file__).resolve().parents[1]
BIBLE = ROOT / "src/starter/bible"
OUTPUT = ROOT / "src/bible-layout.json"
USFX_MEMBER = "WEB/engwebu_usfx/engwebu_usfx.xml"
USFX_SHA256 = "a2afeb244e9cf826c91ee075f4b3403091e5113da0c3634f96607a19e51f3c63"


def normalize(text):
    return " ".join(text.split())


def read_chapters():
    chapters = {}
    for path in sorted(BIBLE.glob("*/*.txt")):
        if not path.stem.isdecimal():
            continue
        _, body, _ = path.read_text(encoding="utf-8").split("\n----\n")
        rows = []
        for line in body.splitlines():
            row = normalize(re.sub(r"\(\(.*?\)\)", "", line).replace("**", "").replace("''", ""))
            if row:
                rows.append(row)
        chapters[f"{path.parent.name}:{path.stem}"] = rows
    return chapters


def fingerprint(rows):
    value = 0x811C9DC5
    for byte in "\n".join(rows).replace("…", "...").encode("utf-8"):
        value = ((value ^ byte) * 0x01000193) & 0xFFFFFFFF
    return f"{value:08x}"


def source_text(element, pad_footnotes, include_cross_references):
    if element.tag in {"f", "fe"}:
        return " " if pad_footnotes else ""
    if element.tag == "x" and not include_cross_references:
        return ""

    chunks = []
    if element.tag == "v":
        chunks.append(f" {element.get('id', '')} ")
    chunks.append(element.text or "")
    for child in element:
        chunks.append(source_text(child, pad_footnotes, include_cross_references))
        chunks.append(child.tail or "")
    return "".join(chunks)


def block_code(element, chapter):
    style = element.get("style", element.tag)
    if style == "qa" or (style == "d" and chapter == "psalms:119"):
        return "a"
    if style == "d":
        return "d"
    poetry = re.fullmatch(r"qm?([1-4])", style)
    if poetry:
        return poetry[1]
    if re.fullmatch(r"m?s[1-5]?", style):
        return "s"
    if re.fullmatch(r"li[1-4]?", style):
        return "l"
    return "p"


def align(rows, blocks, chapter):
    # The canonical and Deuterocanonical imports used different padding around footnotes.
    # Both alternatives omit the notes themselves, and can match an existing printed reference.
    candidates = defaultdict(set)
    stanza = False
    for block in blocks:
        if block.tag == "b":
            stanza = True
            continue
        readings = {
            normalize(source_text(block, pad, references))
            for pad in (False, True) for references in (False, True)
        } - {""}
        if not readings:
            continue
        code = block_code(block, chapter)
        for reading in readings:
            candidates[reading].add((code, stanza))
        stanza = False

    codes = []
    counts = Counter()
    for row in rows:
        layouts = candidates.get(row) or set()
        styles = {code for code, _ in layouts}
        if len(styles) != 1:
            counts["fallback"] += 1
            codes.append("p")
            continue
        code = next(iter(styles))
        counts[code] += 1
        if all(stanza for _, stanza in layouts):
            codes.append("|")
            counts["stanza"] += 1
        codes.append(code)
    return "".join(codes), counts


def read_usfx(path, chapter_ids):
    with ZipFile(path) as archive:
        xml = archive.read(USFX_MEMBER)
    if hashlib.sha256(xml).hexdigest() != USFX_SHA256:
        raise ValueError("The USFX archive does not match the bundled WEB edition.")

    slugs = {chapter.split(":", 1)[0] for chapter in chapter_ids}
    chapters = {}
    for book in ET.fromstring(xml).findall("book"):
        if book.get("id") in {"FRT", "GLO"}:
            continue
        heading = book.findtext("h").lower()
        slug = normalize(heading.replace("(", " ").replace(")", " ")).replace(" ", "_")
        if slug == "wisdom_of_solomon":
            slug = "wisdom"
        if slug not in slugs:
            raise ValueError(f"Unknown book in WEB source: {slug}")
        chapter = None
        for element in book:
            if element.tag == "c":
                chapter = f"{slug}:{element.get('id')}"
                if chapter in chapters:
                    raise ValueError(f"Repeated chapter in WEB source: {chapter}")
                chapters[chapter] = []
            elif chapter is not None:
                chapters[chapter].append(element)
    if chapters.keys() != chapter_ids:
        raise ValueError("The WEB source and bundled Bible contain different chapters.")
    return chapters


def build(chapters, source):
    metadata = {}
    counts = Counter()
    for chapter, rows in chapters.items():
        codes, matched = align(rows, source[chapter], chapter)
        metadata[chapter] = [fingerprint(rows), codes]
        counts.update(matched)
    return metadata, counts


def verify(chapters, metadata):
    if chapters.keys() != metadata.keys():
        raise ValueError("The layout metadata and bundled Bible contain different chapters.")
    for chapter, rows in chapters.items():
        digest, codes = metadata[chapter]
        if (digest != fingerprint(rows) or not re.fullmatch(r"(?:\|?[p1234dasl])+", codes)
                or len(codes.replace("|", "")) != len(rows)):
            raise ValueError(f"Layout metadata does not match the bundled chapter: {chapter}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", nargs="?", type=Path, help="original WEB source ZIP")
    parser.add_argument("--check", action="store_true", help="verify the bundled layout without changing files")
    args = parser.parse_args()
    if not args.archive and not args.check:
        parser.error("provide the original source ZIP or use --check")
    chapters = read_chapters()
    if args.check:
        existing = json.loads(OUTPUT.read_text(encoding="utf-8"))
        verify(chapters, existing)
    if args.archive:
        source = read_usfx(args.archive, chapters.keys())
        generated, counts = build(chapters, source)
        if args.check:
            if existing != generated:
                raise SystemExit("The bundled layout differs from the original WEB source.")
        else:
            entries = [f"  {json.dumps(chapter)}: {json.dumps(layout)}" for chapter, layout in generated.items()]
            OUTPUT.write_text("{\n" + ",\n".join(entries) + "\n}\n", encoding="utf-8")
        print(f"{len(chapters)} chapters: " + ", ".join(f"{code}={count}" for code, count in sorted(counts.items())))
    else:
        print(f"Verified layout metadata against {len(chapters)} bundled chapters.")


if __name__ == "__main__":
    main()
