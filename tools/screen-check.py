"""Check that a PNG screenshot shows a page of text (mostly light, a few
percent dark) and print a rough text picture of it. Stdlib only.

    python3 tools/screen-check.py shot.png      (SCREEN_CHECK_NO_FAIL=1 to only print)
"""
import sys, zlib, struct
# Count light page vs dark ink pixels in the PNG (stdlib only).
data = open(sys.argv[1], "rb").read()
pos, chunks = 8, []
w = h = 0
while pos < len(data):
    n, kind = struct.unpack(">I4s", data[pos:pos + 8])
    body = data[pos + 8:pos + 8 + n]
    if kind == b"IHDR":
        w, h, depth, ctype = struct.unpack(">IIBB", body[:10])
    elif kind == b"IDAT":
        chunks.append(body)
    pos += 12 + n
raw = zlib.decompress(b"".join(chunks))
bpp = 4 if ctype == 6 else 3
stride = w * bpp
rows, prev, i = [], bytearray(stride), 0
for _ in range(h):
    f = raw[i]; line = bytearray(raw[i + 1:i + 1 + stride]); i += 1 + stride
    for x in range(stride):
        a = line[x - bpp] if x >= bpp else 0
        b = prev[x]; c = prev[x - bpp] if x >= bpp else 0
        if f == 1: line[x] = (line[x] + a) & 255
        elif f == 2: line[x] = (line[x] + b) & 255
        elif f == 3: line[x] = (line[x] + (a + b) // 2) & 255
        elif f == 4:
            p = a + b - c; pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
            line[x] = (line[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
    rows.append(line); prev = line
ink = paper = total = 0
for y in range(0, h, 4):
    r = rows[y]
    for x in range(0, w, 4):
        lum = (r[x * bpp] * 299 + r[x * bpp + 1] * 587 + r[x * bpp + 2] * 114) // 1000
        total += 1
        ink += lum < 90
        paper += lum > 200
print(f"{w}x{h}: {100 * paper / total:.1f}% light page, {100 * ink / total:.1f}% dark ink")
# A coarse picture of the screen in the log: each character is the average
# brightness of a cell, darker characters are darker.
ramp = "@%#*+=-:. "
# An optional second argument limits the picture to the top N pixel rows
# (a close-up of a toolbar, say); the counts above are for the whole image.
ph = min(h, int(sys.argv[2])) if len(sys.argv) > 2 else h
cw, ch = max(1, w // 90 if len(sys.argv) > 2 else w // 45), max(1, ph // 30 if len(sys.argv) > 2 else h // 60)
for cy in range(0, ph - ch + 1, ch):
    line = ""
    for cx in range(0, w - cw + 1, cw):
        acc = n = 0
        for y in range(cy, cy + ch, 3):
            r = rows[y]
            for x in range(cx, cx + cw, 3):
                acc += (r[x * bpp] * 299 + r[x * bpp + 1] * 587 + r[x * bpp + 2] * 114) // 1000
                n += 1
        line += ramp[min(9, (acc // n) * 10 // 256)]
    print("|" + line + "|")
import os
if not os.environ.get("SCREEN_CHECK_NO_FAIL") and (paper / total < 0.5 or not 0.005 < ink / total < 0.4):
    sys.exit("screenshot doesn't look like a page of text")
