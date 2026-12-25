r"""喵随 · 奶油橘白猫。Pillow 手绘，坐标为左上原点的 128×128 画布。

C:\AI\venv\Scripts\python.exe -X utf8 sprites\gen_sprites.py
默认只生成 sprites.bin / preview.png；加 --icon 才会覆盖 icon.ico。
SWA2：魔数 + u32 帧数；每帧 u8 状态、u16 宽/高/尾尖 x/y，再接直通 RGBA。
状态号与主程序对应。向右行进由主程序镜像，坐姿首帧鼻尖 (45,56)。
"""
import argparse
from math import cos, sin, radians, tau
from pathlib import Path
import struct

from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
S, SS = 128, 4
INK, LINE = "#432734", 2.3
GOLD, HONEY, SHADE, STRIPE = "#ffb754", "#ffda76", "#ed8840", "#d9632d"
CREAM, MILK, PINK, ROSE = "#fffbee", "#f5d6bd", "#ff9b9a", "#db5568"
JADE, LIGHT = "#278995", "#89f0dc"
AVATAR = (11, 12, 85, 86)

# 顺序就是 SWA2 的状态号；行进的四个投影视角与侧面共用相位。
STATES = [
    ("Sit", 12), ("Run", 8), ("Left", 6), ("Right", 6), ("Both", 6),
    ("Listen", 8), ("Lick", 8), ("Stretch", 8), ("Idle", 8), ("Walk", 8),
    ("Lie", 8), ("Sleep", 10), ("Wake", 8), ("Loading", 8), ("SpinFall", 12),
    ("PurrTurn", 10), ("Meow", 8), ("Roll", 12), ("Jump", 8), ("Pounce", 8),
    ("WalkUp", 8), ("WalkDown", 8), ("WalkUpLeft", 8), ("WalkDownLeft", 8),
    ("RunUp", 8), ("RunDown", 8), ("RunUpLeft", 8), ("RunDownLeft", 8),
]


def mix(a, b, t):
    return a + (b - a) * t


def curve(a, b, c, d, n=16):
    # 三次贝塞尔；末点同时供尾尖锚点使用。
    pts = []
    for i in range(n + 1):
        t, u = i / n, 1 - i / n
        pts.append(tuple(u**3 * x + 3*u*u*t * y + 3*u*t*t * z + t**3 * w
                         for x, y, z, w in zip(a, b, c, d)))
    return pts


class Pen:
    """共享高分辨率画布；局部坐标可平移、转动、压扁和翻转。"""

    def __init__(self, image, origin=(0, 0), dx=(1, 0), dy=(0, 1)):
        self.draw = ImageDraw.Draw(image)
        self.image, self.origin, self.dx, self.dy = image, origin, dx, dy

    def at(self, x, y):
        return tuple(o + x*a + y*b for o, a, b in zip(self.origin, self.dx, self.dy))

    def local(self, x, y, angle=0, sx=1, sy=1):
        a = radians(angle)
        dx = tuple(sx * (u*cos(a) + v*sin(a)) for u, v in zip(self.dx, self.dy))
        dy = tuple(sy * (v*cos(a) - u*sin(a)) for u, v in zip(self.dx, self.dy))
        return Pen(self.image, self.at(x, y), dx, dy)

    def path(self, points, fill=None, width=0, edge=INK):
        """首对坐标为起点；其后每组 2 个数是直线，6 个数是三次曲线。"""
        pts = [points[0]]
        for p in points[1:]:
            if len(p) == 2:
                pts.append(p)
            else:
                pts.extend(curve(pts[-1], p[:2], p[2:4], p[4:])[1:])
        coords = [(round(SS*x), round(SS*y)) for x, y in (self.at(*p) for p in pts)]
        if fill:
            self.draw.polygon(coords, fill)
        if width:
            w = round(width * SS)
            self.draw.line(coords, edge, w, joint="curve")
            r = w / 2 - .5
            for x, y in (coords[0], coords[-1]):
                self.draw.ellipse((x-r, y-r, x+r, y+r), edge)

    def oval(self, x, y, rx, ry, fill, width=0, edge=INK):
        self.path([(x + rx*cos(tau*i/40), y + ry*sin(tau*i/40)) for i in range(41)],
                  fill, width, edge)

    def line(self, points, width=LINE, color=INK):
        self.path(points, width=width, edge=color)


def star(p, x, y, r, color=HONEY):
    p.path([(x, y-r), (x+r*.33, y-r*.3), (x+r, y), (x+r*.33, y+r*.3),
            (x, y+r), (x-r*.33, y+r*.3), (x-r, y), (x-r*.33, y-r*.3), (x, y-r)],
           color, 1.4)


def heart(p, x, y, k):
    p.local(x, y, -12, k, k).path([(0, -3), (-5, -11, -14, -2, 0, 7),
                                  (14, -2, 5, -11, 0, -3)], PINK, 1.5)


def eye(p, mood):
    if mood in ("smile", "sleep"):
        v = -5 if mood == "smile" else 3.8
        p.line([(-5, 1), (-2, 1+v, 2, 1+v, 5, 1)], 2.7)
    elif mood == "dizzy":
        p.line([(-3, -4), (4, 0), (-3, 4)], 2.6)
    elif mood == "squint":
        p.oval(0, 1, 5, 2.4, INK)
        p.oval(-2, 0, 1, 1, CREAM)
    else:
        h = 8.8 if mood == "wide" else 7.7
        p.oval(0, 0, 6.45, h, INK)
        p.oval(0, 1, 5, h-2, JADE)
        p.oval(0, h-3, 3.6, 1.85, LIGHT)
        p.oval(-.4, -1.3, 4.6, h-2.35, "#281f34")
        p.oval(-2, -3, 2.35, 2.45, "white")
        p.oval(2.8, 1, 1.15, 1.2, "white")


def muzzle(p, mouth):
    if mouth == "lick":
        p.path([(-3, 3), (-6, 12, 4, 14, 3, 3), (-3, 3)], PINK, 1.3)
        p.line([(0, 5), (0, 8)], 1, ROSE)
    elif mouth:
        p.oval(0, 5+mouth, 5, 2.3+mouth, INK)
        p.oval(0, 6+1.5*mouth, 3.3, 1+mouth*.4, PINK)
    p.line([(-5, 3), (-4, 5, -1, 5, 0, 2), (1, 5, 4, 5, 5, 3)], 1.65)
    p.path([(-3, 0), (-4, -2.2, 4, -2.2, 3, 0), (1.2, 3.4, -1.2, 3.4, -3, 0)],
           "#fb7481", 1.25)


def head(p, yaw=-.15, mood="open", mouth=0, ears=0, back=False):
    """yaw=0 正面，-1 左侧；背面由 back 切换。p 的原点是头心。"""
    if yaw > 0:
        p = p.local(0, 0, sx=-1)
    turn = abs(yaw)
    # 轮廓连成一笔：耳根、额头、颊毛、下巴。
    l, r = -24 + 5*turn - ears, 24 - 5*turn + ears
    hi = -32 + abs(ears)*.7
    silhouette = [(-30, -6), (-30, -15, l-4, hi-3, l, hi),
                  (l+5, hi, -13, -25, -10, -22), (-4, -24, 4, -24, 10, -22),
                  (14, -26, r-4, hi, r, hi), (r+4, hi-3, 30, -15, 30, -6),
                  (34, 0, 34, 5, 32, 8), (34, 11), (31, 12), (32, 15),
                  (26, 23, 13, 26, 0, 26), (-13, 26, -26, 23, -32, 15),
                  (-31, 12), (-34, 11), (-32, 8), (-34, 5, -34, 0, -30, -6)]
    p.path(silhouette, GOLD)
    p.path([(-29, -8), (-19, -21, 8, -24, 26, -11), (13, -28, -21, -28, -29, -8)], HONEY)
    for side, tip in ((-1, -l), (1, r)):
        q = p.local(0, 0, sx=side)
        if not back or (side < 0 and turn > .3):
            q.path([(14, -19), (tip-3, hi+6, tip, hi+2, tip+1, hi+6),
                    (tip+4, hi+12, 27, -12, 26, -10), (22, -15, 18, -17, 14, -19)],
                   PINK, 1.35, STRIPE)
            q.line([(tip-1, hi+9), (tip+1, hi+13)], 1.8, ROSE)
        else:
            q.path([(13, -20), (tip-1, hi+1), (27, -12)], SHADE)
        q.path([(31, -6), (27, -4, 22, -3, 22, 0), (29, 0), (32, -1)], STRIPE)
        q.path([(32, 3), (29, 5), (24, 5), (32, 8)], STRIPE)
    # 额头三道火焰纹；转身时偏移。
    for j in (-1, 0, 1):
        x = 8*j - 8*turn
        y = -22 + .018*x*x
        length = (14 if back else 11) - abs(j)*4
        p.path([(x-3.5, y), (x-2, y+length, x+2, y+length, x+3.5, y),
                (x, y-1.4)], STRIPE)
    if back:
        p.path([(-29, 17), (-9, 21, 22, 17, 32, 10), (28, 28, -17, 31, -29, 17)], SHADE)
        p.path([(-9, 25), (0, 20), (9, 25)], CREAM)
        p.line(silhouette, 2.6)
        return
    nose = -18*turn
    # 奶油白下半脸与鼻梁相连，耳尖和两颊保留橘色。
    p.path([(-31, 14), (-29, 7, nose-7, 12, nose-4, 3),
            (nose, -7, nose, -7, nose+4, 3), (nose+8, 12, 26, 7, 31, 14),
            (25, 23, 12, 26, 0, 26), (-13, 26, -26, 23, -31, 14)], CREAM)
    p.line(silhouette, 2.6)
    for side in (-1, 1):
        if side < 0 and turn > .77:
            continue
        x = -15*turn + side*(13 - turn*2)
        k = 1 - .5*turn if side == -1 else 1
        eye(p.local(x, 1, sx=side*k), mood)
        p.oval(x + 4*side, 9.2, 4.35*k, 2.15, PINK)
        p.line([(side*25, 11), (side*33, 10)], 1.25)
        p.line([(side*24, 14), (side*30, 16)], 1.2)
    muzzle(p.local(nose, 7), mouth)


def tail(p, root, bend, curl, tip):
    # 同一条曲线决定弯曲、环纹和挂件位置；根部藏到身体背后。
    pts = curve(root, bend, curl, tip, 36)
    p.line(pts, 16)
    p.line(pts, 11.6, GOLD)
    for i in (11, 21, 31):
        p.line(pts[i-3:i+1], 11.6, STRIPE)
    p.line(pts[34:], 11.6, CREAM)
    return tuple(round(v) for v in p.at(*tip))


def wag(p, root, t, up=0, drop=0):
    return tail(p, root, (120, root[1]+6), (78+8*sin(t), 9-up+drop),
                (108+4*sin(t), 36+5*cos(t)-up+drop))


def body(p, w, h, bib=-.37):
    q = p.local(0, 0, sx=w, sy=h)
    q.oval(0, 0, 1, 1, GOLD)
    q.path([(-.93, .32), (-.65, .75, .8, .72, .96, .12),
            (.84, 1.17, -.69, 1.33, -.93, .32)], SHADE)
    for x in (.05, .36):
        q.path([(x-.14, -.96+.54*x*x), (x-.04, -.17, x+.05, -.23, x+.12, -.94+.6*x*x)], STRIPE)
    if bib is not None:
        q.oval(bib, .15, .46, .7, CREAM)
    q.oval(0, 0, 1, 1, None, LINE)


def bell(p, x, y):
    p.line([(x-11, y-4), (x-4, y-1, x+5, y-1, x+12, y-5)], 6)
    p.line([(x-11, y-4), (x-4, y-1, x+5, y-1, x+12, y-5)], 3.2, JADE)
    p.oval(x, y, 4.3, 4.3, "#ffdc59", 1.65)
    p.oval(x-1, y-1, 1.3, 1.1, CREAM)
    p.line([(x, y+2), (x, y+3)], 1.7)


def paw(p, x, y, pad=False, far=False):
    if pad:
        p.oval(x, y, 8.5, 8.6, CREAM, 2.1)
        p.oval(x, y+2.4, 4, 3, ROSE)
        for j in (-1, 0, 1):
            p.oval(x+4*j, y-4+abs(j)*1.3, 1.55, 1.95, PINK)
    else:
        p.oval(x, y, 7.35, 5.65, MILK if far else CREAM, 2.15)
        for dx in (-3, 0):
            p.line([(x+dx, y+1.9), (x+dx+.3, y+4.7)], 1.05, "#9d6252")


def leg(p, root, foot, far=False, pad=False):
    x, y = root
    u, v = foot
    pts = [root, (mix(x, u, .48)+1, mix(y, v, .55)), (u, v)]
    p.line(pts, 14.5)
    p.line(pts, 10.3, SHADE if far else GOLD)
    paw(p, u, v, pad, far)


def sit(p, name, i, t):
    breath = 1.7*sin(t)
    x, y, tilt, ears, mood, mouth = 48, 49+breath, 0, 0, "open", 0
    reach = (0, .55, 1, 1, .64, .16)[i] if name in ("Left", "Right", "Both") else 0
    lick = (0, .45, .95, 1, .9, 1, .8, .32)[i] if name == "Lick" else 0
    if reach:
        y -= 5*reach
        tilt = {"Left": -6, "Right": 6, "Both": 0}[name] * reach
        mood = "wide" if reach > .5 else "open"
    elif name == "Listen":
        tilt = 14*sin(t)
        ears, mood = -4*cos(t), "wide"
    elif lick:
        tilt, y, mood = -10*lick, y+6*lick, "smile"
        mouth = "lick" if i in (3, 5) else 0
    elif name == "Meow":
        mouth = (0, 1, 3, 4, 4, 2, 1, 0)[i]
        y -= mouth*2
        mood = "smile" if mouth > 2 else "open"
        if mouth:
            heart(p, 89, 44-i*2, .75+mouth*.1)
    elif name == "Loading":
        tilt, y, mood = 5*sin(t), y+8, "squint"
        for j in range(8):
            a = tau*j/8
            k = (i-j) % 8
            p.oval(49+10*cos(a), 17+9*sin(a), 3.5-k*.3, 3.5-k*.3,
                   HONEY if k < 2 else JADE, 1)
    elif i in (7, 8):
        mood = "squint" if i == 7 else "sleep"
    tip = wag(p, (79, 94), t, up=reach*5)
    body(p.local(63, 85+breath*.4, -20), 28, 29)
    p.oval(82, 97, 14, 14, GOLD, LINE)
    paw(p, 81, 108)
    bell(p, 51, y+28)
    head(p.local(x, y, tilt), -1/6, mood, mouth, ears)
    for j in (-1, 1):
        up = reach if name == "Both" or name == ("Left" if j < 0 else "Right") else 0
        root = (51+j*10, 89+breath)
        foot = (51+j*10 + j*26*up, 110 - (46+3*cos(t))*up)
        if lick and j == -1:
            foot = (41-4*lick, 110-32*lick)
        leg(p, root, foot, pad=up > .5 or (lick > .7 and j == -1))
        if up == 1:
            star(p, foot[0]+j*5, foot[1]-16, 4+cos(t))
    return tip


def side(p, name, i, t, mood="open"):
    """侧面：慢走的对角踏步、奔跑的收放、两种起跳共用肩胯骨架。"""
    stride = lift = crouch = stretch = leap = reach = 0
    running = name == "Run"
    if name in ("Walk", "Run"):
        stride = cos(t)
        lift = 6*(1+stride) if running else 2*(1-cos(2*t))
    elif name == "Stretch":
        stretch = (1-cos(t))*.5
        mood = "sleep" if stretch > .4 else "open"
    elif name in ("Jump", "Pounce"):
        crouch = (0, 1, .2, 0, 0, 0, .9, .1)[i]
        leap = (0, 0, .48, 1, .95, .52, 0, 0)[i]
        reach = leap if name == "Pounce" else 0
        lift = (19*leap - 8*reach) - 12*crouch
        mood = "wide" if leap else "squint" if crouch > .8 else "open"
    else:
        lift = 1.7*sin(t)
    # 落地时压短身体，腾空时头、肩胯和四脚依次拉开。
    bx = 69 + 5*stretch
    by = 80 - lift + 3*stretch
    spread = stride*4 if running else 0
    width = 32 + spread + reach*5 - 4*crouch
    hx = 40 - spread*.45 + 2*crouch
    hy = 57 - lift + 23*stretch + reach*13
    tip = wag(p, (90, by-10*stretch), t, 7*stretch,
              14 + 6*stride if running else 22*reach + 10*crouch)
    for far in (True, False):
        z = -1 if far else 1
        if not far:
            body(p.local(bx, by, -22*stretch-10*reach), width, 20 - 3*crouch - 3*stretch)
        for front in (False, True):
            s = -1 if front else 1
            if running:
                dx = s*(15*stride + 6*z)
                dy = lift + 7*abs(stride) + 4*sin(t)*s*z
            else:
                dx = z*(6 + s*9*stride)
                dy = 8*max(0, sin(t)*z*s) if name == "Walk" else 0
            root = (bx+s*(width-12)+4*z, by+4 - s*7*stretch)
            x = bx+s*20 + dx + s*(15*reach + 5*leap)
            y = 109 + z*2 - dy - 30*leap
            if front:
                x -= 28*stretch + 7*reach
                y += 7*reach - 4*z*leap
            if not (front and not far and reach > .4):
                leg(p, root, (x, y), far)
    bell(p, hx+9, hy+26)
    head(p.local(hx, hy, 8*stretch - 9*reach, .91+.06*crouch, 1-.12*crouch),
         -1, mood, ears=3*leap)
    if reach > .4:
        leg(p, (55, by+14), (42-27*reach, 108-19*reach))
    return tip


def travel(p, up, diagonal, running, t, mood="open"):
    """正、背、斜前、斜后。近侧爪后画，向上时尾巴压在背上。"""
    spread = 1 if diagonal else 0
    step = sin(t)
    bounce = (5 if running else 2)*(1-cos(2*t))
    sway = (3 if running else 1.8)*step
    hx = 64 - 18*spread + sway
    hy = (49 if up else 57+6*spread) - bounce
    bx = 64+5*spread-sway
    by = (80 if up else 76) - bounce
    angle = (-28 if diagonal else 0) * (1 if up else -1)
    if not up:
        tip = tail(p, (bx+10, by), (126, by+2), (80, 13+5*step),
                   (108+4*step, 36+4*cos(t)))
    else:
        head(p.local(hx, hy, sway, .94, 1), -.65*spread, back=True)
    for near in (False, True):
        if near:
            body(p.local(bx, by, angle), 24, 30 if diagonal else 27, None if up else 0)
        for j in (-1, 1):
            # 走路交替踏步；跑步有双脚离地期，前探的脚掌露出肉垫。
            phase = step*j if near else -step*j
            lift = max(0, phase)*(11 if running else 8)
            lateral = (13 if near else 19) * j
            along = (11 if near else -11) * (1 if up else -1) * spread
            x = bx + lateral + along
            y = by + (10 if near else 2)
            x2 = x + (phase*(10 if running else 6)*spread) + j*3
            y2 = (110 if near else 99) - lift - (bounce if running else 0)
            leg(p, (x, y), (x2, y2), not near, near and lift > 9)
    if up:
        tip = tail(p, (bx+4, by+5), (104, by+18), (119, 57+sway),
                   (106+4*step, 53+9*cos(t)))
    else:
        bell(p, hx+5*spread, hy+27)
        head(p.local(hx, hy, -sway, 1, 1-.05*abs(step)), -.56*spread, mood)
    return tip


def nest(p, name, i, t):
    # 腰、腿先折，再把头搁上前爪。睡醒时反向站起，途中打呵欠。
    f = (0, .1, .28, .5, .74, .92, 1, 1)
    down = 1 if name in ("Sleep", "SpinFall") else f[i if name == "Lie" else 7-i]
    breath = (1-cos(t)) if name == "Sleep" else 0
    y = 80+15*down-breath
    x = 40+3*down
    hy = 57 + 29*down - breath*.55
    tip = wag(p, (89, y), t, drop=42*down)
    leg(p, (82, y+2), (83, 108), True)
    body(p.local(69, y), 32+3*down, 20-down)
    leg(p, (93, y+4), (95-10*down, 111))
    for j in (-1, 1):
        leg(p, (51+j*5, y+4), (49+j*7 - 16*down, 110+j), j < 0)
    mouth = (0, 1, 3, 4, 2, 0, 0, 0)[i] if name == "Wake" else 0
    mood = "sleep" if down > .7 else "squint" if down > .2 else "open"
    if name == "SpinFall":
        mood = "dizzy"
        hy += 4*cos(3*t)
    if down < .65:
        bell(p, x+8, hy+25)
    head(p.local(x, hy, -7*down, .91+.09*down, 1-.15*down),
         -.99+.65*down, mood, mouth, 5*down)
    if name == "Sleep":
        for j in range(2):
            k = .8 + j*.3 + .07*cos(t)
            z = p.local(62+15*j+3*sin(t), 43-16*j+3*cos(t), -10, k, k)
            pts = [(-5, -5), (5, -5), (-5, 5), (5, 5)]
            z.line(pts, 5)
            z.line(pts, 2.2, LIGHT)
    return tip


def turn(p, name, i, t):
    # 左、左后、后、右后、右、右前、前、左前。跌倒第 8 帧触地。
    fall = name == "SpinFall"
    if i >= 8 and fall:
        tip = nest(p, "SpinFall", 7, t)
        for j in range(3):
            a = t*3 + tau*j/3
            star(p, 42+29*sin(a), 42+8*cos(a), 6-j*.6)
        return tip
    if not fall:
        heart(p, 64+3*sin(t), 11+1.5*cos(t), .78+.1*sin(t))
    else:
        # 转圈的速度线只在头顶出现，避开尾巴与身体。
        p.line([(38, 17), (51, 10, 79, 10, 90, 18)], 2.4, JADE)
        p.line([(52, 17), (62, 15, 73, 15, 78, 18)], 1.8, JADE)
    yaw = range(8) if fall else (0, 1, 2, 3, 4, 5, 6, 6, 7, 0)
    view = yaw[i]
    mood = "dizzy" if fall else "smile"
    if view in (3, 4, 5):
        p = p.local(128, 0, sx=-1)
    if view in (0, 4):
        return side(p, "Walk", i, t, mood)
    return travel(p, view < 4, view not in (2, 6), False, t, mood)


def roll(p, t):
    # 向肚皮收拢的团子：绕重心旋转，尾尖也经过同一个局部变换。
    q = p.local(64, 61+6*cos(t), -360*t/tau, .91, .91)
    tip = tail(q, (22, 15), (48, 30), (61, -4), (36+2*sin(t), -16))
    body(q.local(5, 13, -28), 32, 34, -.15)
    head(q.local(-13, -16, -16, .9, .92), -.25, "smile", 1)
    for j in (-1, 1):
        paw(q, 3+j*15, 37+2*sin(t)*j, True)
        leg(q, (2+j*22, 13), (j*13, 14+2*cos(t)), pad=True)
    return tip


def frame(name, i, count):
    im = Image.new("RGBA", (S*SS, S*SS))
    p = Pen(im)
    t = tau*i/count
    if name in ("Idle", "Walk", "Run", "Jump", "Pounce", "Stretch"):
        tip = side(p, name, i, t)
    elif name.startswith(("Walk", "Run")):
        tip = travel(p, "Up" in name, name.endswith("Left"), name.startswith("Run"), t)
    elif name in ("Lie", "Sleep", "Wake"):
        tip = nest(p, name, i, t)
    elif name in ("PurrTurn", "SpinFall"):
        tip = turn(p, name, i, t)
    elif name == "Roll":
        tip = roll(p, t)
    else:
        tip = sit(p, name, i, t)
    return im.resize((S, S), Image.Resampling.LANCZOS), tip


def build():
    total = sum(count for _, count in STATES)
    data = bytearray(struct.pack("<4sI", b"SWA2", total))
    label, top = 164, 52
    size = (label + S*max(n for _, n in STATES), top + S*len(STATES))
    sheet = Image.new("RGB", size, "#f0f4f4")
    draw = ImageDraw.Draw(sheet)
    font = ImageFont.load_default(size=17)
    draw.rectangle((0, 0, size[0], top), INK)
    draw.text((18, 15), f"MeowFollow     /     {len(STATES)} states     /     {total} frames",
              font=font, fill=CREAM)
    for state, (name, count) in enumerate(STATES):
        y = top+S*state
        if state % 2 == 0:
            draw.rectangle((0, y, size[0], y+S-1), "#fff7ea")
        draw.text((18, y+37), f"{state:02}   {name}", font=font, fill=INK)
        draw.text((18, y+65), f"{count} frames", font=font, fill=JADE)
        for i in range(count):
            im, (x_tip, y_tip) = frame(name, i, count)
            # 外缘留透明像素；尾尖必须落在白色末节实体上，不能靠坐标钳位掩盖越界。
            l, t, r, b = im.getbbox()
            if min(l, t, S-r, S-b) < 1:
                raise ValueError(f"{name}[{i}] clipped: {im.getbbox()}")
            if not (16 <= x_tip <= 112 and 0 < y_tip < 94 and
                    min(im.getpixel((x_tip, y_tip))) >= 220):
                raise ValueError(f"{name}[{i}] bad tail tip: {x_tip}, {y_tip}")
            data.extend(struct.pack("<BHHHH", state, S, S, x_tip, y_tip))
            data.extend(im.tobytes())
            sheet.paste(im, (label+S*i, y), im)
    (HERE / "sprites.bin").write_bytes(data)
    sheet.save(HERE / "preview.png")
    print("frames", total, "| sprites.bin", len(data))
    print("states", " ".join(f"{i}:{n}" for i, (_, n) in enumerate(STATES)))


def icon():
    # 独立透明猫头，不含身体或挂件。
    im = Image.new("RGBA", (S*SS, S*SS))
    head(Pen(im).local(48, 49), -1/6)
    face = im.crop(tuple(x*SS for x in AVATAR))
    face.save(HERE / "icon.ico", sizes=[(s, s) for s in (16, 24, 32, 48)])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="生成喵随 SWA2 精灵与预览")
    parser.add_argument("--icon", action="store_true", help="同时重新生成 icon.ico")
    args = parser.parse_args()
    build()
    if args.icon:
        icon()
