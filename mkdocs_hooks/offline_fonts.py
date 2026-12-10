"""Keeps only the font files the documentation needs, in the copy that ships with the app.

Material's privacy plugin (on with SIMULANCER_OFFLINE_DOCS=true) downloads every
subset Google Fonts offers: Cyrillic, Vietnamese and so on. After the build,
this drops the @font-face rules whose characters no page uses, and their files.
A page that starts using new characters keeps the subsets they need on the
next build; a character outside the kept subsets would show in a system font.
"""

import os
import re
from pathlib import Path

FACE = re.compile(r"(?:/\* [\w-]+ \*/\s*)?@font-face\s*\{(?P<body>.*?)\}\s*", re.S)
RANGE = re.compile(r"unicode-range:\s*([^;]+);")
URL = re.compile(r"url\(([^)]+)\)")


def _code_points(unicode_range):
    """The code points of a CSS unicode-range (U+0400-045F, U+20B4, U+4??)."""
    points = set()
    for part in unicode_range.split(","):
        part = part.strip().upper().removeprefix("U+")
        if "-" in part:
            low, high = part.split("-")
        elif "?" in part:
            low, high = part.replace("?", "0"), part.replace("?", "F")
        else:
            low = high = part
        points.update(range(int(low, 16), int(high, 16) + 1))
    return points


def _used_characters(site):
    """Every character in the text of the site's pages, and all of ASCII."""
    used = set(range(0x20, 0x7F))
    for page in site.rglob("*.html"):
        used.update(ord(c) for c in page.read_text(encoding="utf-8"))
    return used


def on_post_build(config, **kwargs):
    if os.environ.get("SIMULANCER_OFFLINE_DOCS", "").lower() != "true":
        return
    site = Path(config["site_dir"])
    external = site / "assets" / "external"
    used = _used_characters(site)
    kept_files = set()
    for css in (external / "fonts.googleapis.com").glob("*.css"):
        kept = []
        for face in FACE.finditer(css.read_text(encoding="utf-8")):
            unicode_range = RANGE.search(face["body"])
            if unicode_range and not used & _code_points(unicode_range[1]):
                continue
            kept.append(face[0])
            kept_files.update((css.parent / u).resolve() for u in URL.findall(face["body"]))
        css.write_text("".join(kept), encoding="utf-8")
    for font in (external / "fonts.gstatic.com").rglob("*.woff2"):
        if font.resolve() not in kept_files:
            font.unlink()
