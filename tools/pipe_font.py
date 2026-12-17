"""Makes assets/fonts/Pipe.ttf: one glyph (U+F140D), the pipe of the app's
logo, taken from assets/icon-small.svg. It is added to the icon font family
as a fallback, so the pipe draws like any other icon."""
import os
import re

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.pens.transformPen import TransformPen
from fontTools.svgLib.path import parse_path

# python3 tools/pipe_font.py   (needs fontTools: pip install fonttools)
P = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
svg = open(P + "/assets/icon-small.svg").read()
d = re.search(r'<path d="([^"]+)"', svg).group(1)

UPM = 1000
# the pipe sits in about 40..216 of the 256 box: fit it into the em, y up
glyph_pen = TTGlyphPen(None)
scale = UPM / 200.0
pen = TransformPen(glyph_pen, (scale, 0, 0, -scale, -28 * scale, (228) * scale - 90))
parse_path(d, pen)
glyph = glyph_pen.glyph()

fb = FontBuilder(UPM, isTTF=True)
fb.setupGlyphOrder([".notdef", "pipe"])
fb.setupCharacterMap({0xF140D: "pipe"})
empty = TTGlyphPen(None).glyph()
fb.setupGlyf({".notdef": empty, "pipe": glyph})
fb.setupHorizontalMetrics({".notdef": (UPM, 0), "pipe": (UPM, 0)})
fb.setupHorizontalHeader(ascent=880, descent=-120)
fb.setupNameTable({"familyName": "PipeTalesPipe", "styleName": "Regular"})
fb.setupOS2(sTypoAscender=880, sTypoDescender=-120, usWinAscent=880, usWinDescent=120)
fb.setupPost()
fb.save(P + "/assets/fonts/Pipe.ttf")
glyph.recalcBounds(fb.font["glyf"])
print("bounds", glyph.xMin, glyph.yMin, glyph.xMax, glyph.yMax)
