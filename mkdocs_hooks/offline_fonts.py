"""Keeps only the font files the documentation needs, in the copy that ships with the app.

Material's privacy plugin (on with SIMULANCER_OFFLINE_DOCS=true) downloads every
subset Google Fonts offers: Cyrillic, Vietnamese and so on. After the build,
this drops the @font-face rules whose characters no page uses, and their files.
A page that starts using new characters keeps the subsets they need on the
next build; a character outside the kept subsets would show in a system font.

That copy also gets THIRD-PARTY-LICENSES.txt: the licenses of the theme and the fonts.
"""

import os
import re
from importlib import metadata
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


def _licenses():
    """The licenses of what the copy ships besides SimuLancer's own pages."""
    theme = metadata.distribution("mkdocs-material")
    files = [f for f in theme.files if f.name.upper().startswith("LICENSE")]
    own = next(f for f in files if ".dist-info" in str(f))
    icons = sorted({f.read_text().strip() for f in files if f != own})
    font = (Path(__file__).parent / "OFL-1.1.txt").read_text(encoding="utf-8")
    rule = "\n\n" + "-" * 80 + "\n\n"
    return rule.join([
        "This documentation is part of SimuLancer (MIT or Apache-2.0). It's built with the\n"
        "software and fonts below, under the licenses that follow.",
        f"Material for MkDocs {theme.version} (MIT), https://squidfunk.github.io/mkdocs-material/\n"
        "Its scripts include clipboard.js, escape-html, Lunr and lunr-languages (MIT), RxJS (Apache-2.0),\n"
        "focus-visible (W3C) and tslib (0BSD).\n\n" + own.read_text().strip(),
        "mkdocstrings (ISC), https://mkdocstrings.github.io/\n"
        "Its stylesheet, for the Python package's reference.\n\n"
        + metadata.distribution("mkdocstrings-python").read_text("licenses/LICENSE").strip(),
        *(f"An icon set that comes with the theme\n\n{text}" for text in icons),
        "Roboto. Copyright 2011 The Roboto Project Authors (https://github.com/googlefonts/roboto-classic)\n"
        "Roboto Mono. Copyright 2015 The Roboto Mono Project Authors (https://github.com/googlefonts/robotomono)\n\n"
        + font.strip(),
    ]) + "\n"


def on_post_build(config, **kwargs):
    if os.environ.get("SIMULANCER_OFFLINE_DOCS", "").lower() != "true":
        return
    site = Path(config["site_dir"])
    (site / "THIRD-PARTY-LICENSES.txt").write_text(_licenses(), encoding="utf-8")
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
