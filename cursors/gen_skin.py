"""小鱼干 · original Windows cursor art. Regenerate beside this script with Pillow >= 10.1."""
from math import cos, radians, sin, tau
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

from ani import write_ani

ROOT = Path(__file__).resolve().parent
S = 4  # 64 px design space, supersampled before writing the CUR sizes
INK, MILK, HONEY, ORANGE = "#502F2A", "#FFF7E4", "#FFBE67", "#E5783C"
PINK, ROSE, LIGHT = "#FF9FA3", "#CB505B", "#FFFDF7"


class Art:
    def __init__(self):
        self.image = Image.new("RGBA", (64 * S, 64 * S))
        self.draw = ImageDraw.Draw(self.image)

    def dot(self, x, y, r, fill, edge=None, width=3, ry=None):
        ry = ry or r
        self.draw.ellipse([round(v * S) for v in (x-r, y-ry, x+r, y+ry)],
                          fill, edge, round(width * S))

    def line(self, points, color, width):
        pts = [(round(x * S), round(y * S)) for x, y in points]
        self.draw.line(pts, color, round(width * S), joint="curve")
        for x, y in (points[0], points[-1]):
            self.dot(x, y, width / 2, color)

    def poly(self, points, fill, edge=INK, width=3):
        self.draw.polygon([(round(x * S), round(y * S)) for x, y in points], fill)
        if edge:
            self.line(points + points[:1], edge, width)

    def finish(self):
        # A fine vanilla rim keeps the brown silhouette visible on dark backgrounds.
        rim = Image.new("RGBA", self.image.size, LIGHT)
        rim.putalpha(self.image.getchannel("A").filter(ImageFilter.MaxFilter(7)))
        return Image.alpha_composite(rim, self.image)


def fish(a, x, y, angle, scale, wave):
    """A triangular fish: fixed nose, forked tail and two marmalade stripes."""
    c, s = scale * cos(radians(angle)), scale * sin(radians(angle))

    def pt(u, v):
        return x + c*u - s*v, y + s*u + c*v

    def shape(points, fill, edge=None):
        a.poly([pt(u, v) for u, v in points], fill, edge, 3.6*scale)

    wag = 4 * wave
    shape([(35, 0), (54, -11+wag), (51, wag), (54, 11+wag)], PINK, INK)
    outline = [(0, 0), (28, -17), (31, -17), (32, -6), (41, -4), (42, 4),
               (32, 6), (31, 16), (28, 16), (14, 9)]
    shape(outline, HONEY)
    shape([(2, 0), (18, -2), (32, 2), (41, 0), (42, 4), (32, 6),
           (31, 16), (28, 16), (14, 9)], MILK)
    shape([(18, -10), (22, -13), (22, -6)], ORANGE)
    shape([(25, -14), (29, -16), (28, -8)], ORANGE)
    a.line([pt(u, v) for u, v in outline + outline[:1]], INK, 3.6*scale)
    a.dot(*pt(16, -2), 2.65*scale, INK)
    a.dot(*pt(17, -3), .8*scale, LIGHT)
    a.dot(*pt(17, 3), 2.5*scale, PINK, ry=1.7*scale)
    a.line([pt(25, 0), pt(29, 2), pt(25, 5)], ORANGE, 2.3*scale)


def paw(a, x, y, size, color=PINK):
    for dx, dy in [(-.69, -.22), (0, -.65), (.69, -.22)]:
        a.dot(x + dx*size, y + dy*size, .27*size, color, ry=.35*size)
    for dx, dy in [(-.31, .52), (.31, .52), (0, .27)]:
        a.dot(x + dx*size, y + dy*size, .41*size, color)


def wheel(a, x, y, r, phase):
    for i in range(8):
        angle = phase + tau*i/8
        radius = r * (.19 + .021*i)
        color = (MILK, MILK, MILK, HONEY, HONEY, HONEY, PINK, ROSE)[i]
        a.dot(x + r*cos(angle), y + r*sin(angle), radius, color, INK, r*.103)


def badge(a, role, wave, phase):
    x, y = 47, 45 + 1.8*wave
    if role == "appstarting":
        wheel(a, x, y, 11, phase)
    elif role == "pin":
        a.poly([(36, y), (58, y), (47, y+14)], PINK)
        a.dot(x, y-4, 13, PINK, INK)
        a.dot(x, y-4, 5.7, MILK, INK, 2.4)
    elif role == "person":
        a.dot(x, y+7, 14, MILK, INK, ry=8)
        a.dot(x, y-6, 9, PINK, INK)
    elif role == "help":
        a.dot(x, y, 15, PINK, INK)
        a.line([(42, y-5), (44, y-8), (50, y-8), (52, y-6),
                (52, y-2), (47, y+1), (47, y+2)], INK, 3.8)
        a.dot(x, y+7, 2.2, INK)


def hand(a, wave):
    # Draw the complete paw silhouette before drawing its pads.
    fingers = [(24, 10), (36, 24 + wave), (46, 28 + 2*wave), (52, 34 + 2*wave)]
    for edge, color in ((7, INK), (0, MILK)):
        a.dot(37, 41, 21 + edge/2, color, ry=16 + edge/2)
        for x, y in fingers:
            a.line([(x, y), (x-3, 43)], color, 12 + edge)
        a.line([(10, 34), (25, 50)], color, 13 + edge)
    a.dot(24, 12, 4.3, PINK, ry=5.6)
    a.dot(23, 10, 1.4, LIGHT)
    a.dot(11, 35, 4, HONEY)
    for x, y in fingers[1:]:
        a.line([(x-6, y), (x-6, y+5)], INK, 2.5)
    paw(a, 35, 42, 11 + wave, ROSE)


def pen(a, wave):
    a.poly([(5, 58), (11, 38), (44, 5), (50, 4), (58, 12), (58, 18), (25, 52)], MILK)
    a.poly([(11, 38), (44, 5), (50, 4), (58, 12), (58, 18), (25, 52)], HONEY)
    a.poly([(37, 12), (44, 5), (50, 4), (58, 12), (58, 18), (51, 26)], PINK)
    a.poly([(5, 58), (8, 48), (15, 55)], INK, None)
    a.line([(20, 37), (36, 21)], MILK, 3)
    for pos in (29, 36):
        a.line([(pos, 72-pos), (pos-3, 68-pos)], ORANGE, 3)
    a.dot(46, 11, 2.3 + wave, LIGHT)


AXES = {"sizewe": (0, 180), "sizens": (90, 270), "sizenwse": (45, 225),
        "sizenesw": (135, 315), "sizeall": (0, 90, 180, 270)}


def resize(a, role, wave):
    small = role == "sizeall"
    for angle in AXES[role]:
        c, s = cos(radians(angle)), sin(radians(angle))
        r = (35 if angle % 90 else 27) + 1.3*wave
        w, length = (8, 9) if small else (11, 13)
        side = [(0, -4), (r-length, -4), (r-length, -w), (r, 0),
                (r-length, w), (r-length, 4), (0, 4)]
        a.poly([(32 + c*u - s*v, 32 + s*u + c*v) for u, v in side], HONEY)
    a.dot(32, 32, 11, MILK, INK)
    paw(a, 32, 32, 6.8, ROSE)


def paint(role, phase):
    a = Art()
    wave = sin(phase)
    if role in AXES:
        resize(a, role, wave)
    elif role == "ibeam":
        for ink, width in ((INK, 9), (MILK, 3)):
            a.line([(32, 11), (32, 53)], ink, width)
            for y, mid in ((7, 11), (57, 53)):
                a.line([(20, y), (26, y), (32, mid), (38, y), (44, y)], ink, width)
        a.dot(32, 32+17*wave, 2.4, ORANGE)
    elif role == "crosshair":
        for ink, width in ((INK, 7), (MILK, 2.4)):
            a.line([(5, 32), (59, 32)], ink, width)
            a.line([(32, 5), (32, 59)], ink, width)
        r = 16 + 2*wave
        a.dot(32, 32, r+1.5, None, INK, 6.5)
        a.dot(32, 32, r-.5, None, HONEY, 2.5)
        a.dot(32, 32, 5, PINK, INK, 2.5)
    elif role == "wait":
        wheel(a, 32, 32, 22, phase)
        paw(a, 32, 32, 11 + wave, ROSE)
    elif role == "nolo":
        a.dot(32, 32, 28, MILK, INK)
        a.dot(32, 32, 25, None, PINK, 6)
        a.dot(32, 32, 20, None, INK, 2.5)
        paw(a, 32, 32, 15 + wave, ORANGE)
        a.line([(15, 15), (49, 49)], INK, 10)
        a.line([(15, 15), (49, 49)], PINK, 5)
    elif role == "hand":
        hand(a, wave)
    elif role == "handwriting":
        pen(a, wave)
    elif role == "uparrow":
        fish(a, 32, 4, 90, 1, wave)
    else:
        fish(a, 4, 4, 55, 1 if role == "arrow" else .77, wave)
        badge(a, role, wave, phase)
    return a.finish()


ROLES = {
    "arrow": (4, 4), "hand": (24, 4), "ibeam": (32, 32), "help": (4, 4),
    "appstarting": (4, 4), "wait": (32, 32), "handwriting": (5, 58), "crosshair": (32, 32),
    "nolo": (32, 32), "uparrow": (32, 4), "pin": (4, 4), "person": (4, 4),
    **dict.fromkeys(AXES, (32, 32)),
}


def preview(images):
    sheet = Image.new("RGB", (1008, 796), "#FFF2DC")
    d = ImageDraw.Draw(sheet)

    def label(x, y, text, size=18, ink=INK, anchor="mm"):
        d.text((x, y), text, fill=ink, font=ImageFont.load_default(size=size), anchor=anchor)

    label(44, 44, "MeowFollow  /  Little Fish", 36, anchor="lm")
    label(962, 46, "WINDOWS     ·     17 ANI     ·     32 / 48 / 64 PX", 17, ROSE, "rm")
    d.rounded_rectangle((32, 86, 976, 242), 22, "#432C2E")
    for i, (name, image) in enumerate(images.items()):
        if i < 4:
            x, y, color = 150 + i*236, 148, MILK
        else:
            row, col = divmod(i - 4, 4) if i < 12 else (2, i - 12)
            step = 238 if row < 2 else 190
            x, y, color = 28 + step//2 + col*step, 330 + row*172, INK
            d.rounded_rectangle((x-step//2+6, y-70, x+step//2-6, y+88), 20, LIGHT)
        icon = image.resize((96, 96), Image.Resampling.LANCZOS)
        sheet.paste(icon, (x-48, y-48), icon)
        label(x, y+60, name.upper(), ink=color)
    sheet.save(ROOT / "preview.png")


if __name__ == "__main__":
    stills = {}
    for name, (hx, hy) in ROLES.items():
        frames = [paint(name, tau * i / 12) for i in range(12)]
        rate = 5 if name in ("appstarting", "wait") else 9
        write_ani(ROOT / f"{name}.ani", frames, hx*S, hy*S, rate)
        stills[name] = frames[0]
    preview(stills)
