"""Build the reader's book and chapter catalog from the bundled WEB pages."""

import argparse
import json
import re
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
BIBLE = ROOT / "src/starter/bible"
OUTPUT = ROOT / "src/bible-catalog.json"
SECTIONS = {
    "Old Testament": "old",
    "Deuterocanonical books and sections": "deuterocanon",
    "New Testament": "new",
}


def build_catalog():
    books = []
    section = None
    for line in (BIBLE / "start.txt").read_text(encoding="utf-8").splitlines():
        heading = re.fullmatch(r"===== (.*?) =====", line)
        if heading:
            section = SECTIONS.get(heading[1])
        if section is None:
            continue
        for book_id, title in re.findall(r"\[\[bible:([a-z0-9_]+):start\|([^\]]+)\]\]", line):
            chapters = sorted(int(page.stem) for page in (BIBLE / book_id).glob("*.txt") if page.stem.isdecimal())
            if not chapters:
                raise ValueError(f"No chapter pages found for {book_id}")
            books.append({"id": book_id, "title": title, "chapters": chapters, "section": section})

    ids = [book["id"] for book in books]
    chapter_folders = {
        directory.name for directory in BIBLE.iterdir()
        if directory.is_dir() and any(page.stem.isdecimal() for page in directory.glob("*.txt"))
    }
    if len(ids) != len(set(ids)) or set(ids) != chapter_folders:
        raise ValueError("The WEB Bible index and chapter folders do not contain the same books")
    return "[\n" + ",\n".join("  " + json.dumps(book, separators=(",", ":"), ensure_ascii=False) for book in books) + "\n]\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="check for stale output without writing")
    args = parser.parse_args()
    catalog = build_catalog()
    if args.check:
        if not OUTPUT.exists() or OUTPUT.read_text(encoding="utf-8") != catalog:
            parser.exit(1, "The Bible catalog is out of date. Run scripts/generate-bible-catalog.py with Python 3.\n")
    else:
        OUTPUT.write_text(catalog, encoding="utf-8")


if __name__ == "__main__":
    main()
