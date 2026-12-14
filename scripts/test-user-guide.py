#!/usr/bin/env python3
"""Test the deterministic, offline user-guide generator."""
import importlib.util
from pathlib import Path
import unittest
import re
from urllib.parse import urlsplit
from html.parser import HTMLParser

path = Path(__file__).with_name('render-user-guide.py')
spec = importlib.util.spec_from_file_location('guide', path)
guide = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guide)


class GuideParser(HTMLParser):
    def __init__(self):
        super().__init__()
        self.ids = set()
        self.local_links = []
        self.tags = []
        self.remote_resources = []

    def handle_starttag(self, tag, attrs):
        self.tags.append(tag)
        attrs = dict(attrs)
        if 'id' in attrs:
            if attrs['id'] in self.ids:
                raise AssertionError('Duplicate HTML id')
            self.ids.add(attrs['id'])
        if tag == 'a' and attrs.get('href', '').startswith('#'):
            self.local_links.append(attrs['href'][1:])
        if 'src' in attrs or tag in {'script', 'iframe', 'link', 'object', 'embed'}:
            self.remote_resources.append(tag)


class UserGuideTests(unittest.TestCase):
    def test_semantic_structure_and_offline_document(self):
        document = guide.render('# Guide\n\n## Find a page\n\n**Start** here & type `text`.\n\n1. First\n2. Second\n\n- A link [Docs](https://example.org/doc)\n- [Back](#find-a-page)\n')
        self.assertIn('<strong>Start</strong> here &amp; type <code>text</code>', document)
        self.assertIn('<ol>\n<li>First</li>\n<li>Second</li>\n</ol>', document)
        self.assertIn('<html lang="en">', document)
        html = GuideParser()
        html.feed(document)
        self.assertEqual(html.tags.count('h1'), 1)
        self.assertIn('nav', html.tags)
        self.assertIn('main', html.tags)
        self.assertFalse(set(html.local_links) - html.ids)
        self.assertFalse(html.remote_resources)

    def test_safety_and_duplicate_headings(self):
        for href in ('javascript:alert(1)', 'file:///tmp/a', 'http://example.org', 'https://user@example.org', '#missing'):
            with self.subTest(href=href), self.assertRaises(ValueError):
                guide.render(f'# Guide\n\n## Start\n\n[Link]({href})\n')
        with self.assertRaises(ValueError):
            guide.render('# Guide\n\n## Start\n\n## Start\n')
        self.assertEqual(guide.inline('Text <img src=x onerror=bad>'), 'Text &lt;img src=x onerror=bad&gt;')

    def test_actual_guide_matches_checked_in_html(self):
        document = guide.render(guide.SOURCE.read_text(encoding='utf-8'))
        self.assertEqual(guide.OUTPUT.read_bytes(), document.encode('utf-8'))
        html = GuideParser()
        html.feed(document)
        self.assertFalse(html.remote_resources)
        self.assertFalse(set(html.local_links) - html.ids)
        self.assertGreater(html.tags.count('h2'), 10)

    def test_local_documentation_links_exist(self):
        documents = [guide.ROOT / name for name in ('README.md', 'SECURITY.md', 'CONTRIBUTING.md', 'THIRD_PARTY_NOTICES.md')]
        documents.extend((guide.ROOT / 'docs').glob('*.md'))
        for document in documents:
            for destination in re.findall(r'\[[^\]\n]+\]\(([^)\n]+)\)', document.read_text(encoding='utf-8')):
                url = urlsplit(destination)
                if not url.scheme and not url.netloc and url.path:
                    with self.subTest(document=document.name, destination=destination):
                        self.assertTrue((document.parent / url.path).exists())


if __name__ == '__main__':
    unittest.main()
