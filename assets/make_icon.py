"""Draws the app icon: a red map pin and a dotted route on navy.

Run `python assets/make_icon.py` to rewrite icon.png and icon.ico (needs Pillow).
"""
from pathlib import Path
from PIL import Image, ImageDraw

NAVY, RED, WHITE = (29, 42, 74, 255), (206, 62, 48, 255), (255, 255, 255, 255)
S = 1024  # drawn large, then scaled down for smooth edges


def icon(small):
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle((16, 16, S - 16, S - 16), radius=220, fill=NAVY)

    def dot(x, y, r, color):
        d.ellipse((x - r, y - r, x + r, y + r), fill=color)

    # The route is left out at tiny sizes, where it only blurs.
    if not small:
        start, bend, end = (170, 840), (520, 950), (860, 760)
        for i in range(8):
            t = i / 7
            x, y = (
                (1 - t) ** 2 * a + 2 * (1 - t) * t * b + t * t * c
                for a, b, c in zip(start, bend, end)
            )
            dot(x, y, 30, WHITE)

    # The pin: a round head tapering to a point, outlined in white.
    cx, cy, r, tip = (512, 410, 300, 920) if small else (512, 370, 248, 790)

    def pin(grow, color):
        radius = r + grow
        d.polygon(
            [(cx - radius * 0.86, cy + radius * 0.52), (cx + radius * 0.86, cy + radius * 0.52), (cx, tip + grow * 1.4)],
            fill=color,
        )
        dot(cx, cy, radius, color)

    pin(36, WHITE)
    pin(0, RED)
    dot(cx, cy, r * 0.4, WHITE)
    return img


here = Path(__file__).parent
sizes = [16, 24, 32, 48, 64, 128, 256]
images = [icon(n <= 32).resize((n, n), Image.LANCZOS) for n in sizes]
images[-1].save(here / "icon.png")
images[-1].save(here / "icon.ico", sizes=[(n, n) for n in sizes], append_images=images[:-1])
