#!/usr/bin/env python3
"""Render the canonical user guide into deterministic, script-free offline HTML.

Only the guide's documented, small Markdown subset is supported; never pass raw
HTML through or load external scripts, fonts, styles, images or network resources.
"""
import argparse
from html import escape
from pathlib import Path
import re
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / 'docs/USER_GUIDE.md'
OUTPUT = ROOT / 'docs/USER_GUIDE.html'
INLINE = re.compile(r'\[([^\]\n]+)\]\(([^)\n]*)\)|\*\*([^*\n]+)\*\*|`([^`\n]+)`')
HEADING = re.compile(r'^(#{1,3}) (.+)$')
ITEM = re.compile(r'^(?:([-])|([0-9]+)\.) (.+)$')

STYLE = '''
:root { color-scheme: dark; --bg: #101b13; --panel: #17281b; --ink: #d5efd1; --muted: #b2d6ad; --link: #c9f7bd; --line: #58955c; --focus: #e2ffb8; }
@media (prefers-color-scheme: light) { :root { color-scheme: light; --bg: #f4f9f1; --panel: #e3efdf; --ink: #182d18; --muted: #355435; --link: #164b1b; --line: #517752; --focus: #1c4c20; } }
* { box-sizing: border-box; }
html { scroll-behavior: auto; }
body { margin: 0; background: var(--bg); color: var(--ink); font: 1rem/1.65 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; overflow-wrap: anywhere; }
main { max-width: 76ch; margin: 0 auto; padding: 1.25rem clamp(.85rem, 4vw, 2rem) 3rem; }
header { border-bottom: 1px solid var(--line); margin-bottom: 1rem; }
.brand { font-size: .9rem; color: var(--muted); letter-spacing: .05em; }
h1, h2, h3 { line-height: 1.3; }
h1 { font-size: 1.75rem; margin: .45rem 0 .8rem; }
h2 { font-size: 1.3rem; margin: 2rem 0 .8rem; padding-bottom: .3em; border-bottom: 1px solid var(--line); }
h3 { font-size: 1.1rem; margin: 1rem 0 .4rem; }
p { margin: .65rem 0; }
ul, ol { padding-inline-start: 1.6rem; }
li { margin: .3rem 0; }
a { color: var(--link); text-decoration: underline; text-underline-offset: .18rem; }
a:focus-visible { outline: 3px solid var(--focus); outline-offset: 3px; }
nav { border: 1px solid var(--line); background: var(--panel); padding: .6rem 1rem; }
nav h2 { margin: .3rem 0; border: 0; }
nav ul { margin: .4rem 0; }
nav a { display: inline-block; padding-block: .15rem; }
code { background: var(--panel); padding: .15em .2em; font: inherit; }
.skip { position: absolute; top: .5rem; left: .5rem; padding: .4rem; background: var(--panel); transform: translateY(-200%); }
.skip:focus { transform: none; }
footer { margin-top: 2rem; border-top: 1px solid var(--line); padding-top: 1rem; color: var(--muted); }
@media print { :root { color-scheme: light; --bg: #fff; --panel: #fff; --ink: #111; --link: #111; --muted: #444; --line: #555; } nav, .skip { display: none; } main { max-width: none; padding: 0; } }
'''.strip()


def safe_href(value):
    if re.fullmatch(r'#[a-z0-9-]+', value):
        return value
    # A link is allowed only to an explicit HTTPS origin. This is a user-clicked
    # destination, never a resource loaded as part of the offline document.
    if any(ord(c) <= 0x20 or c in '\\<>"\'' for c in value):
        raise ValueError(f'Unsafe link: {value!r}')
    parsed = urlsplit(value)
    if parsed.scheme != 'https' or not parsed.netloc or not parsed.hostname or parsed.username or parsed.password:
        raise ValueError(f'Expected an HTTPS or local heading link: {value!r}')
    return value


def inline(value):
    output = []
    end = 0
    for m in INLINE.finditer(value):
        output.append(escape(value[end:m.start()]))
        label, href, bold, code = m.groups()
        if label is not None:
            output.append(f'<a href="{escape(safe_href(href), quote=True)}">{escape(label)}</a>')
        elif bold is not None:
            output.append(f'<strong>{escape(bold)}</strong>')
        else:
            output.append(f'<code>{escape(code)}</code>')
        end = m.end()
    output.append(escape(value[end:]))
    return ''.join(output)


def heading_id(title):
    slug = re.sub(r'[^a-z0-9]+', '-', title.lower()).strip('-')
    if not slug:
        raise ValueError('Headings need a stable readable identifier')
    return slug


def render(source):
    lines = source.splitlines()
    if not lines or not lines[0].startswith('# ') or lines[0].startswith('## '):
        raise ValueError('The guide must begin with a single title heading')
    title = lines[0][2:]
    seen = {'contents', 'guide-title', 'guide'}
    headings = []
    body = []
    paragraph = []
    active_list = None
    anchors = set()

    def flush_paragraph():
        if paragraph:
            body.append('<p>' + inline(' '.join(paragraph)) + '</p>')
            paragraph.clear()

    def close_list():
        nonlocal active_list
        if active_list:
            body.append(f'</{active_list}>')
            active_list = None

    for line in lines[1:]:
        line = line.rstrip()
        if not line.strip():
            flush_paragraph()
            close_list()
            continue
        if line.startswith(('```', '    ', '|', '>', '<', '![', '---')):
            raise ValueError(f'Unsupported guide block: {line[:40]}')
        heading = HEADING.match(line)
        item = ITEM.match(line)
        if heading:
            flush_paragraph()
            close_list()
            level = len(heading[1])
            if level == 1:
                raise ValueError('The guide may have only one title')
            name = heading[2]
            identifier = heading_id(name)
            if identifier in seen:
                raise ValueError(f'Duplicate heading: {name}')
            seen.add(identifier)
            if level == 2:
                headings.append((identifier, name))
            body.append(f'<h{level} id="{identifier}">{inline(name)}</h{level}>')
        elif item:
            flush_paragraph()
            tag = 'ul' if item[1] else 'ol'
            if tag != active_list:
                close_list()
                active_list = tag
                body.append(f'<{tag}>')
            body.append(f'<li>{inline(item[3])}</li>')
        else:
            close_list()
            paragraph.append(line)
    flush_paragraph()
    close_list()
    if not headings:
        raise ValueError('The guide must have task headings for navigation')
    toc = '\n'.join(f'<li><a href="#{identifier}">{escape(name)}</a></li>' for identifier, name in headings)
    text = '\n'.join(body)
    # Fail rather than bundle a dead local-fragment link.
    for frag in re.findall(r'href="#([a-z0-9-]+)"', text):
        anchors.add(frag)
    if anchors - seen:
        raise ValueError('Unknown heading links: ' + ', '.join(sorted(anchors - seen)))
    return f'''<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="referrer" content="no-referrer">
<title>{escape(title)}</title>
<style>
{STYLE}
</style>
</head>
<body>
<a class="skip" href="#guide-title">Skip to guide</a>
<main id="guide" aria-labelledby="guide-title">
<header><p class="brand">ARCHIVEWIKI / HELP</p><h1 id="guide-title" tabindex="-1">{escape(title)}</h1><p>This guide is available offline. Internet links open only if you choose them.</p></header>
<nav id="contents" aria-labelledby="contents-heading"><h2 id="contents-heading">Contents</h2><ul>
{toc}
</ul></nav>
{text}
<footer><a href="#contents">Back to contents</a><p>Return to your ArchiveWiki window when you are ready to continue.</p></footer>
</main>
</body>
</html>
'''


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true', help='require the checked-in HTML to match the Markdown')
    args = parser.parse_args()
    result = render(SOURCE.read_text(encoding='utf-8'))
    if args.check:
        if not OUTPUT.is_file() or OUTPUT.read_bytes() != result.encode('utf-8'):
            parser.exit(1, 'Offline guide is missing or stale. Run python3 scripts/render-user-guide.py.\n')
        print('Offline user guide matches its Markdown source.')
    else:
        OUTPUT.write_bytes(result.encode('utf-8'))
        print('Generated docs/USER_GUIDE.html')


if __name__ == '__main__':
    main()
