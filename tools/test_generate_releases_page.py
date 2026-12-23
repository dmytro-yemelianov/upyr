#!/usr/bin/env python3
"""Regression tests for the escaping of the generated releases page."""

import unittest

from tools.generate_releases_page import parse_changelog, render_inline, render_release


class LinkEscapingTests(unittest.TestCase):
    def test_a_link_cannot_leave_its_attribute(self) -> None:
        rendered = render_inline('[x](https://example.com/"onclick="alert)')
        self.assertIn('href="https://example.com/&quot;onclick=&quot;alert"', rendered)
        self.assertEqual(rendered.count('"'), 4)

    def test_only_web_and_relative_links_are_rendered(self) -> None:
        for target in ("https://example.com/a?b=1&c=2", "docs/quality.md", "#top"):
            self.assertIn("<a ", render_inline(f"[x]({target})"), target)
        for target in ("javascript:alert`1`", "JavaScript:void", "data:text/html,x", "//example.com"):
            self.assertNotIn("<a ", render_inline(f"[x]({target})"), target)

    def test_a_release_reference_is_checked_too(self) -> None:
        for url, shown in (("https://example.com/r", True), ("javascript:alert`1`", False)):
            release = parse_changelog(f"## [1.0.0] - 2026-01-01\n\nText.\n\n[1.0.0]: {url}\n")[0]
            self.assertEqual("release-actions" in render_release(release), shown, url)

    def test_text_is_still_escaped_and_code_kept(self) -> None:
        self.assertEqual(render_inline("`a < b` & c"), "<code>a &lt; b</code> &amp; c")


if __name__ == "__main__":
    unittest.main()
