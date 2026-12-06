# /// script
# requires-python = ">=3.11"
# dependencies = ["fonttools>=4.50"]
# ///
"""The download buttons for SongFu's GitHub release notes.

GitHub shows release notes as Markdown with no CSS or web fonts, so each button is an SVG image with its text
drawn as outlines (Sofia Sans, the site's text face). The glyphs are the site's own (download/index.html), not
the Apple or Windows logos, which their owners only license to their partners.

    uv run tools/release/make_buttons.py path/to/SofiaSans-VF.ttf

Sofia Sans is on Google Fonts (SIL Open Font License); the variable font is the one to give.
"""

import sys
from pathlib import Path

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

OUT = Path(__file__).resolve().parents[2] / ".github" / "release-assets"
FONT = None

BLUE, PAPER, PALE = "#2135D9", "#F3EEE6", "#D6DBFF"
H, PAD_L, TEXT_X, PAD_R, RX = 56, 18, 62, 22, 12

# 40 x 28 glyphs from songfu-site/download/index.html, drawn as strokes
GLYPHS = {
    "macos": '<rect x="5.5" y="2.5" width="29" height="18" rx="2.5"/><path d="M1.5 24.5h37"/>',
    "windows": '<rect x="6.5" y="1.5" width="12" height="11" rx="1.5"/><rect x="21.5" y="1.5" width="12" height="11" rx="1.5"/>'
    '<rect x="6.5" y="15.5" width="12" height="11" rx="1.5"/><rect x="21.5" y="15.5" width="12" height="11" rx="1.5"/>',
}

BUTTONS = [
    ("download-macos", "macos", "Download for macOS", "Apple silicon and Intel"),
    ("download-windows", "windows", "Download for Windows", "Windows 10 and 11, 64-bit (beta)"),
]

_fonts = {}


def font(wght):
    if wght not in _fonts:
        _fonts[wght] = instantiateVariableFont(TTFont(FONT), {"wght": wght})
    return _fonts[wght]


def text_path(text, wght, size, x, baseline):
    """The text as one SVG path, and its width in pixels."""
    f = font(wght)
    gs, cmap, upm = f.getGlyphSet(), f.getBestCmap(), f["head"].unitsPerEm
    s = size / upm
    pen = SVGPathPen(gs, ntos=lambda v: f"{v:.1f}".rstrip("0").rstrip("."))
    adv = 0
    for ch in text:
        g = gs[cmap[ord(ch)]]
        g.draw(TransformPen(pen, (s, 0, 0, -s, x + adv * s, baseline)))
        adv += g.width
    return pen.getCommands(), adv * s


def main(out=OUT):
    out.mkdir(parents=True, exist_ok=True)
    width = max(max(text_path(a, 700, 18, 0, 0)[1], text_path(b, 500, 13, 0, 0)[1]) for _, _, a, b in BUTTONS)
    W = round(TEXT_X + width + PAD_R)
    for name, glyph, line1, line2 in BUTTONS:
        d1, _ = text_path(line1, 700, 18, TEXT_X, 26)
        d2, _ = text_path(line2, 500, 13, TEXT_X, 43)
        svg = (
            f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}" role="img" '
            f'aria-label="{line1}, {line2}">'
            f'<rect width="{W}" height="{H}" rx="{RX}" fill="{BLUE}"/>'
            f'<g transform="translate({PAD_L} {(H - 22.4) / 2}) scale(0.8)" fill="none" stroke="{PAPER}" '
            f'stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round">{GLYPHS[glyph]}</g>'
            f'<path fill="{PAPER}" d="{d1}"/><path fill="{PALE}" d="{d2}"/></svg>\n'
        )
        (out / f"{name}.svg").write_text(svg)
        print(out / f"{name}.svg", W, H)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    FONT = Path(sys.argv[1])
    main()
