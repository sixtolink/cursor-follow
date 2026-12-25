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

from PIL import Image, ImageDraw, ImageFont, ImageFilter

HERE = Path(__file__).resolve().parent
S, SS = 128, 4
INK, LINE = "#432734", 2.3
GOLD, HONEY, SHADE, STRIPE = "#ffb754", "#ffda76", "#ed8840", "#d9632d"
CREAM, MILK, PINK, ROSE = "#fffbee", "#f5d6bd", "#ff9b9a", "#db5568"
JADE, LIGHT = "#278995", "#89f0dc"
AVATAR = (11, 12, 85, 86)

# 顺序就是 SWA2 的状态号；行进的四个投影视角与侧面共用相位。
STATES = [
    ("Sit", 32), ("Run", 24), ("Left", 12), ("Right", 12), ("Both", 12),
    ("Listen", 20), ("Lick", 24), ("Stretch", 24), ("Idle", 32), ("Walk", 24),
    ("Lie", 20), ("Sleep", 32), ("Wake", 20), ("Loading", 24), ("SpinFall", 36),
    ("PurrTurn", 32), ("Meow", 16), ("Roll", 24), ("Jump", 16), ("Pounce", 16),
    ("WalkUp", 24), ("WalkDown", 24), ("WalkUpLeft", 24), ("WalkDownLeft", 24),
    ("RunUp", 24), ("RunDown", 24), ("RunUpLeft", 24), ("RunDownLeft", 24),
    ("Turn", 32), ("Settle", 12),
]


def smooth(t):
    x = min(1, max(0, t))
    return x*x*(3-2*x)


def pulse(t, start, peak, end):
    return smooth((t-start)/(peak-start))*smooth((end-t)/(end-peak))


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


def head(p, yaw=-.15, mood="open", mouth=0, ears=0, back=0):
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
        if back < .35 or (side < 0 and turn > .45):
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
    if back >= .8:
        p.path([(-29, 17), (-9, 21, 22, 17, 32, 10), (28, 28, -17, 31, -29, 17)], SHADE)
        p.path([(-9, 25), (0, 20), (9, 25)], CREAM)
        p.line(silhouette[8:15], 1.4, STRIPE)
        return
    nose = -18*turn - 19*back
    # 奶油白下半脸与鼻梁相连，耳尖和两颊保留橘色。
    cheek = 31 - 60*smooth(back/.82)
    if back < .12:
        p.path([(-31, 14), (-29, 7, nose-7, 12, nose-4, 3),
                (nose, -7, nose, -7, nose+4, 3), (nose+8, 12, 26, 7, 31, 14),
                (25, 23, 12, 26, 0, 26), (-13, 26, -26, 23, -31, 14)], CREAM)
    else:
        p.path([(-31, 14), (-29, 7, nose-4, 9, nose-2, 4),
                (nose, 0, nose+2, 1, nose+4, 5), (nose+8, 12, cheek, 9, cheek, 14),
                (cheek*.85, 22, -22, 32-10*back, -31, 14)], CREAM)
    if back < .35:
        p.line(silhouette[9:13], 1.5, "#8d483a")
    for side in (-1, 1):
        if side < 0 and (turn > .77 or back > .1):
            continue
        x = -15*turn + side*(13 - turn*2) - 36*back
        k = max(.05, 1-smooth((turn-.48)/.3)) if side == -1 else 1-.72*back
        eye(p.local(x, 1, sx=side*k), mood)
        p.oval(x + 4*side, 9.2, 4.35*k, 2.15, PINK)
        p.line([(side*25, 11), (side*33, 10)], 1.25)
        p.line([(side*24, 14), (side*30, 16)], 1.2)
    if back < .64:
        muzzle(p.local(nose, 7, sx=1-.75*back), mouth)


def tail(p, root, bend, curl, tip):
    pts = curve(root, bend, curl, tip, 36)
    p.line(pts[4:], 14.6, "#b85f31")
    p.line(pts, 11.6, GOLD)
    for i in (9, 19, 29):
        p.line(pts[i-2:i+1], 11.6, STRIPE)
    p.line(pts[34:], 11.6, CREAM)
    return tuple(round(v) for v in p.at(*tip))


def body(p, w, h, bib=-.37):
    q = p.local(0, 0, sx=w, sy=h)
    q.oval(0, 0, 1, 1, GOLD)
    q.path([(-.93, .32), (-.65, .75, .8, .72, .96, .12),
            (.84, 1.17, -.69, 1.33, -.93, .32)], SHADE)
    for x in (.05, .36):
        q.path([(x-.14, -.96+.54*x*x), (x-.04, -.17, x+.05, -.23, x+.12, -.94+.6*x*x)], STRIPE)
    if bib is not None:
        q.oval(bib, .14, .46, .7, CREAM)


PAD_EDGE = "#954e41"


def bell(p, x, y):
    p.line([(x-11, y-4), (x-4, y-1, x+5, y-1, x+12, y-5)], 6)
    p.line([(x-11, y-4), (x-4, y-1, x+5, y-1, x+12, y-5)], 3.2, JADE)
    p.oval(x, y, 4.3, 4.3, "#ffdc59", 1.65)
    p.oval(x-1, y-1, 1.3, 1.1, CREAM)
    p.line([(x, y+2), (x, y+3)], 1.7)


def paw(p, x, y, pad=0, far=False):
    # 白袜连到腿上；不沿腕部描一整圈。
    col = MILK if far else CREAM
    q = p.local(x, y, sy=1+.45*pad)
    q.oval(0, 0, 7.4+pad, 5.7, col)
    q.line([(-7, 1), (-5, 7, 5, 7, 7, 1)], 1.25, PAD_EDGE)
    if pad > .15:
        q.oval(0, 1.5, 4*pad, 2.1*pad, ROSE)
        for j in (-1, 0, 1):
            q.oval(4*j, -2.6+abs(j), 1.55*pad, 1.4*pad, PINK)
    else:
        for dx in (-2, 1):
            q.line([(dx, 2.4), (dx+.3, 4.6)], .9, PAD_EDGE)


def leg(p, root, foot, far=False, pad=0, bend=0):
    x, y = root
    u, v = foot
    tone = SHADE if far else GOLD
    pts = curve(root, (x+bend, y+6), (u+bend, v-6), foot)
    p.line(pts[4:], 13.2, "#c46836" if not far else STRIPE)
    p.line(pts, 11.6, tone)
    p.oval(x, y+2, 7, 8, tone)
    p.line(pts[13:], 11.4, MILK if far else CREAM)
    paw(p, u, v, pad, far)


def pose(p, angle=0, t=0, *, gait="", sit=0, down=0, stretch=0, leap=0,
         crouch=0, reach=0, mood="open", mouth=0, tilt=0, ears=0,
         lift=0, lick=0, slap=0, which="", spin=0):
    """局部坐标沿脊柱、跨肩两轴旋转到屏幕，按前后深度给四腿排序。
    angle 由左向上为正，Turn 0/8/16/24 对应左/背/右/正。
    """
    c, s = cos(angle), sin(angle)
    flank = abs(c)
    walking, running = gait == "Walk", gait == "Run"
    stride = cos(t) if running else 0
    # 走路依次提脚，跑步收腿后蹬地腾空；胸、臀和脑袋略有相位差。
    lift += (5.5*(1+stride) if running else 2*(1-cos(2*t)) if walking else 0)
    lift += 19*leap - 8*reach - 12*crouch
    bob = 1.5*sin(t) if walking or running else 0
    bx = 64 + 5*c + stretch*5 - sit - s*bob
    by = 80 - lift + stretch*3 + 5*sit + 15*down
    w = 23 + 9*c*c + 4*stride + 5*reach - 4*crouch - 4*sit + 3*down
    h = 20 + 7*s*s - 3*crouch - 3*stretch + 9*sit - down
    hx = 64 - c*(24 + 1.6*stride) + s*bob + 8*sit + 3*down + 2*crouch
    hy = 57 - 8*s - lift + 23*stretch + reach*13 + 29*down - 8*sit + 6*lick - 5*slap
    yaw = -c*(1-5*sit/6-.65*down)
    # 白尾尖随脊柱转到背面时落下，经过正面时越过耳朵上方。
    root = (bx+21*c-5*sit, by+5*s-10*stretch)
    tx = 64 + 44*c + 4*sin(t)
    ty = 41 + 29*max(0,s) - 24*max(0,-s) + 5*(cos(t)-1)*c*c + 2*cos(t)*s*s
    ty += (13+6*stride if running else 0)*c*c + 42*down - 5*slap - 7*stretch
    ty += reach*22 + 10*crouch
    bend = (64+54*c+31*s, root[1]+6+17*s)
    curl = (64+14*c+8*sin(t)+34*s, 10+56*max(0,s)+12*max(0,-s)+38*down+14*stride+14*running)
    tail_pts = (root, bend, curl, (tx, ty))
    if s < .15:
        tip = tail(p, *tail_pts)
    face = p.local(hx, hy, tilt+8*stretch-9*reach,
                   1-.09*flank+.06*crouch+.09*(sit+down), 1-.12*crouch-.15*down)
    def draw_head():
        if s < .35 and down < .7:
            bell(p, hx+9*c-6*sit, hy+26+2*sit)
        head(face, yaw, mood, mouth, ears+3*leap+5*down, max(0, s))
    if s >= .45:
        draw_head()

    legs = []
    for axis in (-1, 1):  # 前、后
        for across in (-1, 1):  # 两侧
            depth = axis*s+across*c
            front = axis < 0
            rx = bx+(axis*(w-12)+across*4)*c - across*13*s
            ry = by+5 + depth*3 - axis*7*stretch
            z = 6*across
            step = t + (tau/2 if across*axis < 0 else 0)
            stride_x = 9*cos(step) if walking else axis*(13*stride + z) if running else 0
            up = 8*max(0, sin(step)) if walking else 0
            if running:
                up = lift + 5*abs(stride) + 4*sin(step) + 4*abs(s)*max(0, sin(step))
            elif spin:
                up = 5*max(0, sin(step))*spin
            x = bx + (axis*20+z+stride_x+axis*19*reach)*c - across*15*s
            y = 109 + 2*depth - 8*abs(s) + 6*axis*s - up - 30*leap
            pad = smooth((up-8)/8)*abs(s) if running and depth > 0 else 0
            if front:
                x -= 28*stretch + 16*down + 10*reach
                y += 7*reach - 4*across*leap
                rx, ry = mix(rx, 51+across*10, sit), mix(ry, 89-lift, sit)
                x, y = mix(x, 51+across*10, sit), mix(y, 110, sit)
                if which in ("Both", "Left" if across < 0 else "Right"):
                    x += across*26*slap
                    y -= 46*slap
                    pad = slap
                if across < 0 and lick:
                    x -= 4*lick
                    y -= 33*lick
                    pad = lick
            else:
                rx, ry = mix(rx, 79+across*3, sit), mix(ry, 96, sit)
                x, y = mix(x, 79+across*2, sit), mix(y, 108, sit)
            legs.append((depth, front, (rx, ry), (x, y), pad))

    # 肩和腿不单独包边。脚先于脸绘制，只有抬爪和扑击时压到脸前。
    for layer in (0, 1, 2):
        if layer == 1:
            body(p.local(bx, by, -22*stretch-10*reach-18*sit-16*s*c,
                         sx=1 if c >= 0 else -1), w, h, None if s > .35 else -.37*flank)
            if sit:
                p.oval(82, 95, 13*sit, 14*sit, GOLD)
        if layer == 2:
            if s >= .15:
                tip = tail(p, *tail_pts)
            if s < .45:
                draw_head()
        for depth, front, start, end, pad in sorted(legs):
            raised = front and (slap*pad or lick*pad or reach)
            z = 2 if raised else int(depth >= 0 or (front and sit > .5))
            if layer == z:
                leg(p, start, end, depth < 0 and layer == 0, pad, (-2 if front else 2)*c)
                if slap > .8 and pad:
                    star(p, end[0]+(5 if end[0]>51 else -5), end[1]-16, 4*slap)
    return tip


VIEWS = {"": 0, "Up": 8, "Down": 24, "UpLeft": 4, "DownLeft": 28}


def action(p, name, u):
    t = tau*u
    if name == "Turn":
        return pose(p, t)
    if name == "Settle":
        return pose(p, t=t, sit=smooth(u))
    if name.startswith(("Walk", "Run")):
        gait = "Walk" if name.startswith("Walk") else "Run"
        return pose(p, tau*VIEWS[name[len(gait):]]/32, t, gait=gait)
    if name == "Idle":
        return pose(p, t=t, lift=1.7*sin(t))
    if name == "Stretch":
        k = (1-cos(t))*.5
        return pose(p, t=t, stretch=k, mood="sleep" if k > .4 else "open")
    if name in ("Jump", "Pounce"):
        leap = pulse(u, .16, .5, .84)
        crouch = pulse(u, 0, .13, .26) + pulse(u, .74, .87, 1)
        return pose(p, t=t, leap=leap, crouch=crouch, reach=leap if name == "Pounce" else 0,
                    mood="wide" if leap else "squint" if crouch > .65 else "open")
    if name in ("Lie", "Sleep", "Wake"):
        f = smooth(u) if name == "Lie" else 1-smooth(u) if name == "Wake" else 1
        if name == "Sleep":
            for j in range(2):
                k = .8 + j*.3 + .07*cos(t)
                z = p.local(62+15*j+3*sin(t), 43-16*j+3*cos(t), -10, k, k)
                pts = [(-5, -5), (5, -5), (-5, 5), (5, 5)]
                z.line(pts, 4.6)
                z.line(pts, 2.5, LIGHT)
        return pose(p, t=t, down=f, tilt=-7*f, lift=(1-cos(t))*f,
                    mouth=4*pulse(u, .05, .38, .7) if name == "Wake" else 0,
                    mood="sleep" if f > .7 else "squint" if f > .2 else "open")
    if name == "Roll":
        return roll(p, t)
    if name in ("PurrTurn", "SpinFall"):
        if name == "PurrTurn":
            heart(p, 64+3*sin(t), 15+2*cos(t), .78+.1*sin(t))
            return pose(p, t, 4*t, mood="smile", spin=1)
        phase = min(1, u*1.5)
        f = smooth((u-.54)/.13)
        if u < 2/3:
            p.line([(38, 17), (51, 10, 79, 10, 90, 18)], 2.4, JADE)
            p.line([(52, 17), (62, 15, 73, 15, 78, 18)], 1.8, JADE)
        else:
            for j in range(3):
                a = t*3 + tau*j/3
                star(p, 42+29*sin(a), 42+8*cos(a), 6-j*.6)
        return pose(p, phase*tau, t*5, down=f, tilt=-8*f, spin=1-f,
                    lift=-4*f*cos(6*t), mood="dizzy")
    return sitting(p, name, u)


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


def sitting(p, name, u):
    t = tau*u
    mood, mouth, tilt, ears = "open", 0, 0, 0
    lift, lick, slap = -1.7*sin(t), 0, 0
    if name in ("Left", "Right", "Both"):
        slap = smooth(u/.36)*smooth((1-u)/.36)
        tilt = {"Left": -6, "Right": 6, "Both": 0}[name]*slap
        mood = "wide" if slap > .5 else "open"
    elif name == "Listen":
        tilt, ears, mood = 14*sin(t), -4*cos(t), "wide"
    elif name == "Lick":
        lick = smooth(u/.25)*smooth((1-u)/.25)
        tilt = -10*lick
        mood = "smile" if lick > .5 else "open"
        mouth = "lick" if .3 < u < .45 or .55 < u < .7 else 0
    elif name == "Meow":
        mouth = 4*pulse(u, .05, .48, .9)
        lift += 2*mouth
        mood = "smile" if mouth > 2 else "open"
        if mouth > .2:
            heart(p, 88, 44-16*u, .45+mouth*.13)
    elif name == "Loading":
        tilt, lift, mood = 5*sin(t), lift-5, "squint"
        for j in range(8):
            a = tau*j/8+t
            r = 3.5-j*.3
            p.oval(49+10*cos(a), 18+8*sin(a), r, r, HONEY if j < 2 else JADE)
    elif .6 < u < .75:
        mood = "sleep" if .64 < u < .71 else "squint"
    return pose(p, t=t, sit=1, lift=lift, slap=slap, lick=lick, which=name,
                tilt=tilt, ears=ears, mood=mood, mouth=mouth)


def frame(name, i, count):
    im = Image.new("RGBA", (S*SS, S*SS))
    # 周期动画不重复末帧；过渡首尾与起止动作精确对齐，可直接倒放。
    u = i / (count-1 if name in ("Settle", "Lie", "Wake") else count)
    tip = action(Pen(im), name, u)
    return outline(im).resize((S, S), Image.Resampling.LANCZOS), tip


def outline(im):
    # 所有肢体先合成，再沿整个剪影一次描边，不给关节画独立套圈。
    border = im.getchannel("A").filter(ImageFilter.GaussianBlur(5)).point(
        lambda a: 255 if a > 17 else 0)
    out = Image.new("RGBA", im.size, INK)
    out.putalpha(border)
    out.alpha_composite(im)
    return out


def build():
    total = sum(count for _, count in STATES)
    data = bytearray(struct.pack("<4sI", b"SWA2", total))
    label, top = 164, 52
    size = (label + S*10, top + S*len(STATES))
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
        samples = {round(j*(count-1)/9): j for j in range(10)}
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
            if i in samples:
                sheet.paste(im, (label+S*samples[i], y), im)
    (HERE / "sprites.bin").write_bytes(data)
    sheet.save(HERE / "preview.png")
    print("frames", total, "| sprites.bin", len(data))
    print("states", " ".join(f"{i}:{n}" for i, (_, n) in enumerate(STATES)))


def icon():
    # 独立透明猫头，不含身体或挂件。
    im = Image.new("RGBA", (S*SS, S*SS))
    head(Pen(im).local(48, 49), -1/6)
    face = outline(im).crop(tuple(x*SS for x in AVATAR))
    face.save(HERE / "icon.ico", sizes=[(s, s) for s in (16, 24, 32, 48)])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="生成喵随 SWA2 精灵与预览")
    parser.add_argument("--icon", action="store_true", help="同时重新生成 icon.ico")
    args = parser.parse_args()
    build()
    if args.icon:
        icon()
