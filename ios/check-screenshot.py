"""Check that a simulator screenshot shows a page with text, not a blank or
black screen. Reads the BMP that `sips` writes (stdlib only).

    python3 ios/check-screenshot.py shot.bmp
"""
import struct
import sys

data = open(sys.argv[1], "rb").read()
offset = struct.unpack_from("<I", data, 10)[0]
width, height = struct.unpack_from("<ii", data, 18)
bpp = struct.unpack_from("<H", data, 28)[0]
step = bpp // 8
row = (width * step + 3) & ~3
height = abs(height)

ink = paper = 0
for y in range(0, height, 4):
    base = offset + y * row
    for x in range(0, width, 4):
        b, g, r = data[base + x * step: base + x * step + 3]
        lum = (r * 299 + g * 587 + b * 114) // 1000
        if lum < 90:
            ink += 1
        elif lum > 200:
            paper += 1
total = ((height + 3) // 4) * ((width + 3) // 4)
print(f"{width}x{height}: {100 * paper / total:.1f}% light page, {100 * ink / total:.1f}% dark ink")
# The light theme page is mostly light with a few percent of dark text.
if paper / total < 0.5 or not 0.005 < ink / total < 0.4:
    sys.exit("screenshot doesn't look like a page of text")
