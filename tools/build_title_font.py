"""Build our Latin title face with fonttools. No fonts or artwork as inputs."""
from pathlib import Path
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

# Seven scanlines per glyph. One hexadecimal byte per row, five low bits used.
patterns = """
0e11111f111111 1e11111e11111e 0f10101010100f 1e11111111111e 1f10101e10101f
1f10101e101010 0f10101711110e 1111111f111111 0e04040404040e 0702020202120c
11121418141211 1010101010101f 111b1515111111 11191515131111 0e11111111110e
1e11111e101010 0e11111115120d 1e11111e141211 0f10100e01011e 1f040404040404
1111111111110e 11111111110a04 1111111515150a 11110a040a1111 11110a04040404 1f01020408101f
00000e010f110f 10101e1111111e 00000f1010100f 01010f1111110f 00000e111f100f
0609081c080808 00000f11110f01 10101e11111111 04000c0404040e 02000602020212
10101214181412 0c04040404040e 00001a15151515 00001e11111111 00000e1111110e
00001e11111e10 00000f11110f01 00001619101010 00000f100e011e 08081e08080906
0000111111110f 00001111110a04 0000111115150a 0000110a040a11 00001111110f01 00001f0204081f
0e11131519110e 040c040404040e 0e11010204081f 1e01010e01011e 02060a121f0202
1f10101e01011e 0f10101e11110e 1f010204080808 0e11110e11110e 0e11110f01011e
0000001f000000 00000000000606 00000000000000
""".split()
chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-. "
glyphs, metrics, mapping = {}, {}, {}
for char, pattern in zip(chars + "?", patterns + ["1f11111111111f"], strict=True):
    name = ".notdef" if char == "?" else f"u{ord(char):04X}"
    if char != "?":
        mapping[ord(char)] = name
    rows = list(bytes.fromhex(pattern))
    if char in "gpqyj":
        rows.append({"g": 14, "j": 12, "y": 14, "p": 16, "q": 1}[char])
    pen = TTGlyphPen(None)
    cells = [(x, 6 - y) for y, line in enumerate(rows) for x in range(5) if line & (16 >> x)]
    left = min((x for x, y in cells), default=0)
    for x, y in cells:
        x = (x - left) * 100
        y *= 100
        pen.moveTo((x, y))
        pen.lineTo((x, y + 100))
        pen.lineTo((x + 100, y + 100))
        pen.lineTo((x + 100, y))
        pen.closePath()
    glyphs[name] = pen.glyph()
    metrics[name] = ((max((x for x, y in cells), default=2) - left + 2) * 100, 0)
font = FontBuilder(1000, isTTF=True)
font.setupGlyphOrder([".notdef", *mapping.values()])
font.setupCharacterMap(mapping)
font.setupGlyf(glyphs)
font.setupHorizontalMetrics(metrics)
font.setupHorizontalHeader(ascent=800, descent=-200)
font.setupNameTable({"familyName": "IGMP Lake", "styleName": "Regular",
                     "fullName": "IGMP Lake Regular", "psName": "IGMPLake-Regular"})
font.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=800, usWinDescent=200)
font.setupPost()
font.font.recalcTimestamp = False
font.font["head"].created = font.font["head"].modified = 3800000000
font.save(Path(__file__).resolve().parents[1] / "crates/app/art/lake.ttf")
