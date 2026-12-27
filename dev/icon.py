"""Draws the app icon: a locker door, leaning like the roster tiles. python icon.py <icons folder>"""
import sys, os
from PIL import Image, ImageDraw
S = 1024 * 2
def lean(x, y): return (x + (S / 2 - y) * 0.158, y)
def quad(d, x0, y0, x1, y1, c): d.polygon([lean(x0, y0), lean(x1, y0), lean(x1, y1), lean(x0, y1)], fill=c)
def draw(small):
    im = Image.new("RGBA", (S, S)); d = ImageDraw.Draw(im); u = S / 100
    quad(d, 21 * u, 4 * u, 79 * u, 96 * u, "#17130f")
    quad(d, 26 * u, 9 * u, 74 * u, 91 * u, "#e5372a")
    quad(d, 26 * u, 84 * u, 74 * u, 91 * u, "#a8241a")
    if small:
        for y in (22, 38): quad(d, 35 * u, y * u, 65 * u, (y + 8) * u, "#17130f")
        quad(d, 57 * u, 56 * u, 66 * u, 74 * u, "#f6eee3")
    else:
        for y in (19, 28, 37): quad(d, 36 * u, y * u, 64 * u, (y + 4.6) * u, "#17130f")
        quad(d, 58 * u, 53 * u, 65 * u, 70 * u, "#f6eee3"); quad(d, 60 * u, 60 * u, 63 * u, 67 * u, "#17130f")
    return im
out = sys.argv[1]; big, tiny = draw(False), draw(True)
big.resize((512, 512), Image.LANCZOS).save(os.path.join(out, "icon.png"))
sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
ims = [(tiny if n < 40 else big).resize((n, n), Image.LANCZOS) for n in sizes]
ims[-1].save(os.path.join(out, "icon.ico"), sizes=[(n, n) for n in sizes], append_images=ims[:-1])
sheet = Image.new("RGB", (700, 280), "#808080"); x = 10
for i in reversed(ims): sheet.paste(i, (x, 12), i); x += i.width + 10
sheet.save(sys.argv[2]) if len(sys.argv) > 2 else None
