#!/usr/bin/env python3
"""Extract a previously checksum-verified dependency into a new private path."""

import argparse
from pathlib import Path
import shutil
import tarfile
import unicodedata


def member_parts(name):
    if name.startswith("./"):
        name = name[2:]
    parts = tuple(name.split("/"))
    if not name or any(part in ("", ".", "..") or "\\" in part for part in parts):
        raise ValueError(f"Unsafe archive path: {name!r}")
    return parts


def portable_key(parts):
    # The macOS filesystem can identify differently cased or normalized paths as
    # the same file. Reject ambiguous names rather than overwriting an entry.
    return tuple(unicodedata.normalize("NFC", part).casefold() for part in parts)


def extract_php(archive, destination):
    members = archive.getmembers()
    if (len(members) != 1 or member_parts(members[0].name) != ("php",)
            or not members[0].isfile()):
        raise ValueError("PHP archive must contain exactly one regular file named php")
    with archive.extractfile(members[0]) as source, destination.open("xb") as output:
        shutil.copyfileobj(source, output)


def extract_dokuwiki(archive, root, destination):
    entries = {}
    paths = {}
    for member in archive.getmembers():
        parts = member_parts(member.name)
        if parts[0] != root or not (member.isdir() or member.isfile()):
            raise ValueError(f"Unexpected DokuWiki archive member: {member.name!r}")
        relative = parts[1:]
        if not relative and not member.isdir():
            raise ValueError("DokuWiki archive root is not a directory")
        key = portable_key(relative)
        if key in entries:
            raise ValueError(f"Duplicate archive member: {member.name!r}")
        entries[key] = (relative, member)

        for length in range(1, len(relative) + 1):
            parent = relative[:length]
            key = portable_key(parent)
            if key in paths and paths[key] != parent:
                raise ValueError(f"Ambiguous archive path: {member.name!r}")
            paths[key] = parent

    # A parent of any entry must be a directory, including parents implied by
    # the file-only vendor tar. Check before writing anything.
    for relative, member in entries.values():
        for length in range(1, len(relative)):
            parent = entries.get(portable_key(relative[:length]))
            if parent and not parent[1].isdir():
                raise ValueError(f"Archive member has a file as parent: {member.name!r}")

    destination.mkdir()
    for relative, member in entries.values():
        target = destination.joinpath(*relative)
        if member.isdir():
            target.mkdir(parents=True, exist_ok=True)
        else:
            target.parent.mkdir(parents=True, exist_ok=True)
            with archive.extractfile(member) as source, target.open("xb") as output:
                shutil.copyfileobj(source, output)
            target.chmod(0o755 if member.mode & 0o111 else 0o644)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("root", help="php or the expected DokuWiki archive root")
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    try:
        with tarfile.open(args.archive, mode="r:*") as archive:
            if args.root == "php":
                extract_php(archive, args.destination)
            else:
                extract_dokuwiki(archive, args.root, args.destination)
    except (ValueError, OSError, tarfile.TarError) as error:
        parser.exit(1, f"ERROR: Invalid dependency archive: {error}\n")


if __name__ == "__main__":
    main()
