"""喵随 · 小黑猫精灵与托盘图标生成器（ComfyUI 概念图版）。
输出 sprites.bin（SWA2）、icon.ico、preview.png。用法：
C:\\AI\\venv\\Scripts\\python.exe -X utf8 sprites\\gen_sprites.py

状态（帧数）：0 待机 16 / 1 奔跑 12 / 2 扑抓 8 / 3 警觉 8 / 4 跳跃 8 /
5 竖耳听 8 / 6 舔爪 8 / 7 伸懒腰 8。每帧 128×128 RGBA，面向左。
鼻尖锚点 FACE 与 src/main.rs 的 FACE 保持一致。
SWA2 每帧记录：u8 state + u16 w + u16 h + u16 ax + u16 ay + RGBA；
ax/ay 是这一帧尾巴末节（尾尖圆头中心）在 128 坐标系里的位置。
"""
import os, struct, math, io
from PIL import Image, ImageDraw, ImageFilter, ImageChops, ImageFont
import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
S, SS = 128, 4
N = S * SS
FACE = (20.0, 52.0)            # 鼻尖在精灵里的位置（与 src/main.rs FACE 同步）
ANCH = (FACE[0] * SS, FACE[1] * SS)

# —— 颜色：按 ComfyUI 概念图（cat_00006_ / cat_00008_）——
FUR_TOP = (95, 95, 101)        # 深灰黑毛，顶部微亮
FUR_MID = (81, 81, 85)
FUR_BOT = (64, 64, 69)
OUTLINE = (35, 36, 38, 255)     # 柔和的深色线稿（不是白边）
SHADOW = (14, 15, 18, 255)
IRIS = (249, 216, 130, 255)    # 琥珀黄瞳
IRIS_RIM = (210, 160, 64, 255)
PUPIL = (25, 22, 25, 255)
GLINT = (255, 253, 238, 255)
SCLERA = (249, 244, 228, 255)
NOSE = (224, 133, 148, 255)
MOUTH = (42, 42, 46, 255)
EAR_IN = (242, 172, 181, 255)  # 粉内耳
EAR_IN_D = (190, 116, 132, 255)
EYELINE = (42, 42, 46, 255)
TOE = (58, 58, 63, 255)
HILITE = (124, 124, 132)
BLUSH = (242, 172, 181, 225)


def sc(v):
    return v * SS


def P(pts):
    return [(x * SS, y * SS) for x, y in pts]


def blank():
    return Image.new('L', (N, N), 0)


def ell(m, cx, cy, rx, ry):
    ImageDraw.Draw(m).ellipse(
        (round(sc(cx - rx)), round(sc(cy - ry)), round(sc(cx + rx)), round(sc(cy + ry))),
        fill=255)


def capsule(m, a, b, ra, rb=None):
    """圆头胶囊，支持两端不同半径。"""
    if rb is None:
        rb = ra
    x0, y0 = a
    x1, y1 = b
    dist = math.hypot(x1 - x0, y1 - y0)
    steps = max(2, int(dist * SS / 2))
    d = ImageDraw.Draw(m)
    for i in range(steps + 1):
        t = i / steps
        x, y = x0 + (x1 - x0) * t, y0 + (y1 - y0) * t
        r = ra + (rb - ra) * t
        d.ellipse((round(sc(x - r)), round(sc(y - r)), round(sc(x + r)), round(sc(y + r))), fill=255)


def round_poly(m, pts, r):
    d = ImageDraw.Draw(m)
    d.polygon(P(pts), fill=255)
    d.line(P(pts + [pts[0]]), fill=255, width=max(1, round(sc(2 * r))), joint='curve')
    for x, y in pts:
        d.ellipse((round(sc(x - r)), round(sc(y - r)), round(sc(x + r)), round(sc(y + r))), fill=255)


def bez(p0, p1, p2, p3, n=44):
    out = []
    for i in range(n + 1):
        t = i / n
        u = 1 - t
        out.append((u * u * u * p0[0] + 3 * u * u * t * p1[0] + 3 * u * t * t * p2[0] + t * t * t * p3[0],
                    u * u * u * p0[1] + 3 * u * u * t * p1[1] + 3 * u * t * t * p2[1] + t * t * t * p3[1]))
    return out


def bez2(p0, p1, p2, n=12):
    return [((1 - t) ** 2 * p0[0] + 2 * (1 - t) * t * p1[0] + t * t * p2[0],
             (1 - t) ** 2 * p0[1] + 2 * (1 - t) * t * p1[1] + t * t * p2[1])
            for t in [i / n for i in range(n + 1)]]


def add_tail(m, p0, p1, p2, p3, r0=6.8, r1=5.2):
    pts = bez(p0, p1, p2, p3)
    d = ImageDraw.Draw(m)
    for i, (x, y) in enumerate(pts):
        t = i / (len(pts) - 1)
        r = r0 + (r1 - r0) * t + 0.5 * math.sin(math.pi * t)
        d.ellipse((round(sc(x - r)), round(sc(y - r)), round(sc(x + r)), round(sc(y + r))), fill=255)


def curve(d, pts, color, width):
    d.line([(round(sc(x)), round(sc(y))) for x, y in pts], fill=color,
           width=max(1, round(sc(width))), joint='curve')


def draw_eye(d, cx, cy, mode='open'):
    """概念图式的侧脸单眼：琥珀黄瞳、竖瞳、深色眼线。"""
    if mode in ('closed', 'happy'):
        curve(d, bez2((cx - 8.6, cy + 1.0), (cx - 1.5, cy + 5.2), (cx + 8.4, cy + 0.6)), OUTLINE, 2.2)
        curve(d, [(cx + 8.2, cy + 0.8), (cx + 10.6, cy - 0.6)], OUTLINE, 1.3)
        return
    ex, ey, ix, iy, px, py = 8.5, 10.9, 6.5, 9.0, 2.4, 7.0
    if mode == 'wide':
        ex, ey, ix, iy, px, py = 9.0, 11.4, 6.9, 9.4, 2.0, 7.6
    elif mode == 'focus':
        px, py = 1.8, 7.8
    d.ellipse((round(sc(cx - ex)), round(sc(cy - ey)), round(sc(cx + ex)), round(sc(cy + ey))), fill=OUTLINE)
    d.ellipse((round(sc(cx - ex + 1.6)), round(sc(cy - ey + 1.6)), round(sc(cx + ex - 1.2)), round(sc(cy + ey - 1.6))), fill=SCLERA)
    d.ellipse((round(sc(cx - ix + 1.0)), round(sc(cy - iy + 0.1)), round(sc(cx + ix + 1.0)), round(sc(cy + iy + 0.1))), fill=IRIS)
    d.arc((round(sc(cx - ix + 1.0)), round(sc(cy - iy + 0.1)), round(sc(cx + ix + 1.0)), round(sc(cy + iy + 0.1))),
          20, 160, fill=IRIS_RIM, width=max(1, round(sc(0.9))))
    pcx, pcy = cx + 0.9, cy + 0.3
    d.ellipse((round(sc(pcx - px)), round(sc(pcy - py)), round(sc(pcx + px)), round(sc(pcy + py))), fill=PUPIL)
    d.ellipse((round(sc(pcx - px * 1.5)), round(sc(pcy - py * 0.62)), round(sc(pcx - px * 0.1)), round(sc(pcy - py * 0.19))), fill=GLINT)
    d.ellipse((round(sc(pcx + px * 0.35)), round(sc(pcy + py * 0.46)), round(sc(pcx + px * 0.95)), round(sc(pcy + py * 0.70))),
              fill=(255, 253, 238, 210))
    # 上眼睑加粗 + 一点小睫毛
    d.arc((round(sc(cx - ex)), round(sc(cy - ey)), round(sc(cx + ex)), round(sc(cy + ey))),
          195, 345, fill=OUTLINE, width=max(1, round(sc(2.0))))
    curve(d, [(cx + 5.8, cy - 9.4), (cx + 8.2, cy - 11.0)], OUTLINE, 1.2)


def head(mode='open', ears=0.0, hup=0.0, mouth='closed'):
    """返回（头部遮罩、旋转后的五官层）。ears 0 正常、1 竖耳；hup>0 抬头（绕鼻尖转）。"""
    hm = blank()
    le = [(21.8, 33.0), (26.6, 10.2 - 3.2 * ears), (39.0, 25.8)]
    re = [(55.8, 25.8), (67.2, 9.4 - 3.2 * ears), (73.0, 33.0)]
    round_poly(hm, le, 2.4)
    round_poly(hm, re, 2.4)
    ell(hm, 48.0, 49.0, 26.0, 23.4)
    ell(hm, 27.2, 55.2, 10.0, 8.2)
    # 脸颊的毛簇
    round_poly(hm, [(67.8, 54.6), (79.0, 58.0), (69.0, 62.2)], 1.4)
    round_poly(hm, [(64.8, 62.6), (76.0, 67.8), (66.2, 70.2)], 1.3)

    feat = Image.new('RGBA', (N, N), (0, 0, 0, 0))
    d = ImageDraw.Draw(feat)
    # 粉色内耳
    left = [(25.4, 30.6), (27.5, 16.8 - 2.8 * ears), (35.4, 26.2)]
    right = [(59.2, 26.2), (66.5, 15.8 - 2.8 * ears), (69.8, 30.6)]
    for poly in (left, right):
        d.polygon(P(poly), fill=EAR_IN)
        d.line(P(poly + [poly[0]]), fill=EAR_IN_D, width=max(1, round(sc(0.9))), joint='curve')
    curve(d, [(29.2, 24.4), (29.8, 19.4)], (250, 202, 207, 200), 0.8)
    curve(d, [(63.5, 24.6), (64.8, 19.0)], (250, 202, 207, 200), 0.8)
    draw_eye(d, 36.4, 45.7, mode)
    # 腮红
    bl = Image.new('RGBA', (N, N), (0, 0, 0, 0))
    ImageDraw.Draw(bl).ellipse((round(sc(24.8)), round(sc(56.8)), round(sc(34.2)), round(sc(61.2))), fill=BLUSH)
    bl = bl.filter(ImageFilter.GaussianBlur(0.45 * SS))
    feat.alpha_composite(bl)
    # 鼻子：椭圆左缘压 FACE.x = 20
    d.ellipse((round(sc(20.0)), round(sc(49.6)), round(sc(26.6)), round(sc(54.3))), fill=NOSE)
    if mouth == 'open':
        d.ellipse((round(sc(20.8)), round(sc(55.2)), round(sc(26.0)), round(sc(59.6))), fill=(54, 30, 36, 255))
        d.ellipse((round(sc(21.8)), round(sc(57.4)), round(sc(24.9)), round(sc(59.1))), fill=(226, 122, 140, 255))
    else:
        curve(d, bez2((23.2, 54.0), (23.2, 55.6), (23.2, 56.0), 8), MOUTH, 1.15)
        curve(d, bez2((23.2, 56.0), (21.0, 57.0), (19.2, 55.8), 10), MOUTH, 1.15)
        curve(d, bez2((23.2, 56.0), (25.4, 57.0), (27.2, 55.8), 10), MOUTH, 1.15)
    # 脸颊毛流一小笔
    curve(d, bez2((62.0, 58.0), (66.5, 60.5), (68.0, 64.5)), (55, 55, 60, 150), 0.9)

    if abs(hup) > 0.01:
        hm = hm.rotate(-hup, center=ANCH, resample=Image.BICUBIC)
        feat = feat.rotate(-hup, center=ANCH, resample=Image.BICUBIC)
        a = ImageChops.multiply(feat.getchannel('A'), hm)
        feat.putalpha(a)
    return hm, feat


def leg(root, foot, r1, r2=None, paw=None):
    return {'pts': [root, foot], 'rs': [r1, r2 if r2 is not None else r1], 'paw': paw}


_TAIL_TIP = (0.0, 0.0)


def build_body(ellipses, legs, tails):
    global _TAIL_TIP
    m = blank()
    for e in ellipses:
        ell(m, *e)
    # 胸口毛簇：贴着第一块（胸/肩）椭圆的左缘，随姿势一起动
    if ellipses:
        cx, cy, rx, ry = ellipses[0]
        round_poly(m, [(cx - rx + 3.0, cy - 12.0), (cx - rx - 4.5, cy - 8.0), (cx - rx + 3.0, cy - 2.0)], 0.9)
        round_poly(m, [(cx - rx + 2.5, cy + 1.5), (cx - rx - 5.0, cy + 7.5), (cx - rx + 4.0, cy + 11.5)], 0.9)
    for lg in legs:
        pts, rs = lg['pts'], lg['rs']
        for i in range(len(pts) - 1):
            capsule(m, pts[i], pts[i + 1], rs[i], rs[i + 1])
        if lg.get('paw'):
            ell(m, *lg['paw'])
    norm = []
    for t in tails:
        if len(t) == 8 and isinstance(t[0], (int, float)):
            t = ((t[0], t[1]), (t[2], t[3]), (t[4], t[5]), (t[6], t[7]))
        add_tail(m, *t)
        norm.append(t)
    if norm:
        _TAIL_TIP = (norm[0][-1][0], norm[0][-1][1])
    return m


def compose(M, feat, details=()):
    out = Image.new('RGBA', (N, N), (0, 0, 0, 0))
    dil = M.filter(ImageFilter.GaussianBlur(1.9 * SS)).point(lambda v: 255 if v > 26 else 0)
    shadow = Image.new('RGBA', (N, N), SHADOW)
    sa = dil.filter(ImageFilter.GaussianBlur(1.6 * SS))
    shadow.putalpha(sa.point(lambda v: int(v * 0.18)))
    out.alpha_composite(shadow, (round(1.0 * SS), round(1.8 * SS)))
    out.paste(OUTLINE, (0, 0), dil)
    # 毛色：深灰黑，上浅下深
    yy = np.linspace(0, 1, N, dtype=np.float32)
    top = np.array(FUR_TOP, dtype=np.float32)
    mid = np.array(FUR_MID, dtype=np.float32)
    bot = np.array(FUR_BOT, dtype=np.float32)
    t = yy ** 0.85
    g = np.where((t < 0.55)[:, None], top + (mid - top) * (t / 0.55)[:, None],
                 mid + (bot - mid) * ((t - 0.55) / 0.45)[:, None])
    grad = Image.fromarray(np.repeat(g[:, None, :], N, axis=1).astype(np.uint8)[..., :3], 'RGB').convert('RGBA')
    cat_rgba = Image.new('RGBA', (N, N), (0, 0, 0, 0))
    cat_rgba.paste(grad, (0, 0), M)

    def shade(mk, color, alpha, blur=0.0):
        if blur:
            mk = mk.filter(ImageFilter.GaussianBlur(blur * SS))
        mk = ImageChops.multiply(mk, M)
        layer = Image.new('RGBA', (N, N), tuple(color[:3]) + (0,))
        layer.putalpha(mk.point(lambda v: int(v * alpha)))
        cat_rgba.alpha_composite(layer)

    hl = blank()
    ell(hl, 44.0, 33.0, 17.0, 8.0)
    shade(hl, HILITE, 0.22, 2.6)
    hl = blank()
    ell(hl, 82.0, 78.0, 22.0, 9.0)
    shade(hl, HILITE, 0.18, 3.0)
    bl = blank()
    ell(bl, 61.0, 84.0, 12.0, 15.0)
    shade(bl, (104, 104, 112), 0.25, 3.2)
    cat_rgba.alpha_composite(feat)
    if details:
        layer = Image.new('RGBA', (N, N), (0, 0, 0, 0))
        dd = ImageDraw.Draw(layer)
        for det in details:
            kind = det[0]
            if kind == 'line':
                _, pts, col, w = det
                dd.line(P(pts), fill=col, width=max(1, round(sc(w))), joint='curve')
            elif kind == 'ell':
                _, bb, col = det
                dd.ellipse((round(sc(bb[0])), round(sc(bb[1])), round(sc(bb[2])), round(sc(bb[3]))), fill=col)
            elif kind == 'cap':
                _, a, b, col, r = det
                steps = max(2, int(math.hypot(b[0] - a[0], b[1] - a[1]) * SS / 1.5))
                for i in range(steps + 1):
                    t = i / steps
                    x, y = a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t
                    dd.ellipse((round(sc(x - r)), round(sc(y - r)), round(sc(x + r)), round(sc(y + r))), fill=col)
        cat_rgba.alpha_composite(layer)
    out.alpha_composite(cat_rgba)
    arr = np.array(out)
    arr[arr[..., 3] == 0, :3] = OUTLINE[:3]
    return Image.fromarray(arr, 'RGBA')


def render(body_m, mode='open', ears=0.0, hup=0.0, mouth='closed', details=()):
    hm, feat = head(mode=mode, ears=ears, hup=hup, mouth=mouth)
    M = ImageChops.lighter(body_m, hm)
    out = compose(M, feat, details).resize((S, S), Image.LANCZOS)
    tx, ty = _TAIL_TIP
    out.info['tail_tip'] = (max(0, min(S - 1, int(round(tx)))), max(0, min(S - 1, int(round(ty)))))
    return out


def icon_source():
    """托盘图标备用：只有猫头，线稿完整，透明底。"""
    hm, feat = head(mode='open', ears=0.0, hup=0.0)
    full = compose(hm, feat)
    dil = hm.filter(ImageFilter.GaussianBlur(1.9 * SS)).point(lambda v: 255 if v > 26 else 0)
    x0, y0, x1, y1 = dil.getbbox()
    cx, cy = (x0 + x1) / 2.0, (y0 + y1) / 2.0
    half = max(x1 - x0, y1 - y0) / 2.0 + 1.9 * SS
    box = (int(cx - half), int(cy - half), int(cx + half), int(cy + half))
    return full.crop(box).resize((S, S), Image.LANCZOS)


# ————————————————————————————————————————————————
# 姿态：每个状态一组参数
# ————————————————————————————————————————————————
def sit_parts(b=0.0, sway=0.0, tail_phase=0.0, raised=0.0, tail_tip=(109.0, 28.0)):
    """坐姿（也用于待机/竖耳听/舔爪）。raised: 左前爪抬起 0..1。"""
    ellipses = [
        (62.0, 83.0 + b, 19.5, 22.5),
        (84.0, 87.0 + b, 29.5, 20.5),
        (95.5, 91.0 + b, 18.5, 18.0),
        (97.8, 112.0 + b, 10.4, 5.2),
    ]
    # 左前腿：放下 <-> 抬到嘴边
    rest = {
        'pts': [(55.4, 93.0), (54.0, 100.6), (52.4, 108.2)],
        'rs': [6.3, 6.2, 6.0],
        'paw': (51.4 + 0.0 * b, 112.6 + b, 7.0, 5.0),
    }
    up = {
        'pts': [(57.0, 90.0), (44.0, 82.0), (35.0, 68.5)],
        'rs': [6.0, 5.8, 5.2],
        'paw': (35.0, 68.0, 5.6, 5.3),
    }
    pts = [(a[0] + (c[0] - a[0]) * raised, a[1] + (c[1] - a[1]) * raised) for a, c in zip(rest['pts'], up['pts'])]
    rs = [a + (c - a) * raised for a, c in zip(rest['rs'], up['rs'])]
    paw = tuple(a + (c - a) * raised for a, c in zip(rest['paw'], up['paw']))
    legs = [
        {'pts': pts, 'rs': rs, 'paw': paw},
        leg((67.5, 94.0 + b), (66.0, 109.4 + b), 6.0, 5.8, (65.7, 113.6 + b, 6.6, 4.9)),
    ]
    tail = ((100.5, 93.0 + b * 0.4), (118.0 + sway, 83.0), (97.0 + sway * 1.3, 56.0),
            (tail_tip[0] + sway * 1.8, tail_tip[1] + 1.2 * math.cos(tail_phase)))
    return ellipses, legs, [tail]


def stand_parts(b=0.0, sway=0.0, tail_phase=0.0):
    ellipses = [
        (59.0, 82.0 + b, 18.5, 21.0),
        (82.0, 85.0 + b, 29.0, 18.0),
        (96.0, 86.0 + b, 17.5, 18.0),
    ]
    legs = [
        leg((54.0, 96.0 + b), (51.5, 110.5 + b), 5.7, 5.2, (51.0, 113.0 + b, 5.8, 4.3)),
        leg((64.0, 97.0 + b), (64.0, 111.5 + b), 5.6, 5.1, (63.6, 114.0 + b, 5.6, 4.2)),
        leg((91.0, 96.0 + b), (91.5, 111.5 + b), 5.7, 5.2, (91.0, 114.0 + b, 5.8, 4.3)),
        leg((100.0, 95.0 + b), (103.0, 110.5 + b), 5.6, 5.1, (103.0, 113.0 + b, 5.6, 4.2)),
    ]
    tail = ((99.0, 88.0 + b * 0.3), (116.0 + sway, 80.0), (97.0 + sway, 54.0),
            (106.0 + sway, 26.0 + 1.0 * math.cos(tail_phase)))
    return ellipses, legs, [tail]


def crouch_parts(b=0.0, sway=0.0, tip=(114.0, 66.0)):
    ellipses = [
        (60.0, 85.0 + b, 18.5, 20.0),
        (82.0, 90.0 + b, 28.5, 14.5),
        (95.0, 91.0 + b, 19.5, 16.5),
        (99.0, 111.0 + b, 10.0, 4.6),
    ]
    legs = [
        leg((55.0, 95.0 + b), (51.5, 110.0 + b), 5.8, 5.2, (51.0, 112.4 + b, 6.4, 4.3)),
        leg((65.0, 96.0 + b), (62.5, 110.5 + b), 5.7, 5.1, (62.0, 112.9 + b, 6.2, 4.2)),
    ]
    tail = ((100.0, 93.0), (114.0 + sway, 88.0), (108.0 + sway, 77.0), (tip[0] + sway, tip[1]))
    return ellipses, legs, [tail]


def toes(x, y):
    return [
        ('line', [(x - 0.5, y - 2.4), (x - 0.9, y + 2.0)], TOE, 0.9),
        ('line', [(x + 2.8, y - 1.8), (x + 2.6, y + 2.2)], TOE, 0.9),
    ]


def tail_stand(sway, phase, tip=(108.0, 28.0), root=(100.5, 93.0)):
    return (root[0], root[1], root[0] + 12.0 + sway, 82.0, root[0] + 3.5 + sway * 1.3, 57.0,
            tip[0] + sway * 1.8, tip[1] + 1.2 * math.cos(phase))


FR = []
# 0 待机（16 帧）：呼吸、尾巴、眨眼、耳朵动一下
for k in range(16):
    t = 2 * math.pi * k / 16
    el, lg, tl = sit_parts(b=0.9 * math.sin(t), sway=2.6 * math.sin(t), tail_phase=t)
    det = toes(50.4, 112.6 + 0.9 * math.sin(t)) + toes(64.2, 113.6 + 0.9 * math.sin(t))
    FR.append((0, render(build_body(el, lg, tl), 'closed' if k in (7, 8) else 'open',
                        ears=0.35 if k == 11 else 0.0, details=det)))
# 1 奔跑（12 帧）：四爪交替，尾巴后扬
for k in range(12):
    t = 2 * math.pi * k / 12
    b = 1.8 * math.sin(2 * t + 0.4)
    f1, f2, f3, f4 = 9.0 * math.sin(t), -9.0 * math.sin(t), -9.0 * math.sin(t), 9.0 * math.sin(t)
    legs = [
        leg((52.0, 86.0 + b), (52.0 + f1, 111.0 + b), 5.8, 5.2, (52.0 + f1, 113.2 + b, 6.4, 4.2)),
        leg((63.0, 87.0 + b), (63.0 + f2, 111.5 + b), 5.7, 5.1, (63.0 + f2, 113.7 + b, 6.2, 4.2)),
        leg((89.0, 87.0 + b), (89.0 + f3, 111.0 + b), 5.8, 5.2, (89.0 + f3, 113.2 + b, 6.4, 4.2)),
        leg((98.0, 86.0 + b), (98.0 + f4, 111.0 + b), 5.7, 5.1, (98.0 + f4, 113.2 + b, 6.2, 4.2)),
    ]
    el = [(56.0, 76.0 + b, 17.0, 18.0), (80.0, 79.5 + b, 27.0, 13.5), (94.0, 81.0 + b, 16.0, 14.5)]
    tl = [(96.0, 77.0 + b, 115.0, 74.0 + 4.0 * math.sin(t + 2.4), 113.0, 55.0 + 4.0 * math.cos(t + 2.4),
           103.0, 46.0 + 4.0 * math.sin(t + 2.4))]
    FR.append((1, render(build_body(el, legs, tl), 'open', ears=-0.15, hup=1.0)))
# 2 扑抓（8 帧）：蹲伏 -> 起跳 -> 伸爪 -> 落地
pounce = []
el, lg, tl = crouch_parts(b=0.0, sway=0.0, tip=(114.0, 66.0))
pounce.append(render(build_body(el, lg, tl), 'focus', ears=0.0, hup=-1.0))
el, lg, tl = crouch_parts(b=1.2, sway=2.0, tip=(115.0, 63.0))
pounce.append(render(build_body(el, lg, tl), 'focus', ears=0.1, hup=-2.0))
el = [(58.0, 78.0, 17.0, 19.0), (79.0, 83.0, 28.0, 15.0), (93.0, 87.0, 17.5, 16.5)]
lg = [
    leg((51.0, 85.0), (34.0, 80.0), 5.5, 4.9, (31.8, 80.8, 6.0, 4.6)),
    leg((61.0, 87.0), (41.0, 85.0), 5.4, 4.8, (38.8, 86.0, 5.8, 4.4)),
    leg((90.0, 89.0), (103.0, 99.0), 5.5, 4.9, (105.0, 100.2, 6.2, 4.4)),
    leg((97.0, 88.0), (108.0, 97.0), 5.4, 4.8, (110.0, 98.2, 6.0, 4.4)),
]
tl = [(97.0, 82.0, 113.0, 68.0, 102.0, 51.0, 108.0, 32.0)]
pounce.append(render(build_body(el, lg, tl), 'wide', ears=0.35, hup=6.0, mouth='open'))
el = [(57.0, 75.0, 17.0, 18.5), (78.0, 81.0, 28.0, 15.0), (93.0, 87.0, 17.5, 16.5)]
lg = [
    leg((50.0, 82.0), (25.0, 75.0), 5.4, 4.8, (22.8, 75.5, 6.2, 4.8)),
    leg((60.0, 85.0), (35.0, 82.0), 5.3, 4.7, (32.8, 83.0, 6.0, 4.6)),
    leg((90.0, 89.0), (105.0, 99.0), 5.5, 4.9, (107.0, 100.2, 6.3, 4.4)),
    leg((97.0, 88.0), (110.0, 96.0), 5.4, 4.8, (112.0, 97.3, 6.2, 4.4)),
]
tl = [(96.0, 82.0, 112.0, 66.0, 101.0, 48.0, 107.0, 29.0)]
pounce.append(render(build_body(el, lg, tl), 'wide', ears=0.4, hup=9.0, mouth='open'))
el = [(58.0, 80.0, 17.0, 19.0), (79.0, 85.0, 28.0, 15.0), (93.0, 89.0, 17.5, 16.5)]
lg = [
    leg((51.0, 86.0), (32.0, 90.0), 5.5, 4.9, (30.0, 91.0, 6.0, 4.5)),
    leg((61.0, 88.0), (42.0, 92.0), 5.4, 4.8, (40.0, 93.0, 5.8, 4.4)),
    leg((90.0, 91.0), (102.0, 101.0), 5.5, 4.9, (104.0, 102.2, 6.2, 4.4)),
    leg((97.0, 90.0), (107.0, 99.0), 5.4, 4.8, (109.0, 100.2, 6.0, 4.4)),
]
tl = [(97.0, 85.0, 112.0, 75.0, 102.0, 56.0, 108.0, 36.0)]
pounce.append(render(build_body(el, lg, tl), 'wide', ears=0.3, hup=4.0, mouth='open'))
# 落地
el, lg, tl = crouch_parts(b=1.0, sway=0.0, tip=(113.0, 60.0))
pounce.append(render(build_body(el, lg, tl), 'open', ears=0.15, hup=0.0))
el, lg, tl = crouch_parts(b=0.4, sway=2.0, tip=(114.0, 56.0))
pounce.append(render(build_body(el, lg, tl), 'open', ears=0.1, hup=0.0))
el, lg, tl = crouch_parts(b=0.6, sway=-1.5, tip=(113.0, 57.0))
pounce.append(render(build_body(el, lg, tl), 'open', ears=0.2, hup=0.0))
for f in pounce:
    FR.append((2, f))
# 3 警觉（8 帧）：站起来，瞪眼竖耳，尾巴竖直
for k in range(8):
    t = k / 7
    s = min(1.0, t * 3.0)
    b = -0.8 * s
    el, lg, tl = stand_parts(b=b, sway=1.0 * s * math.sin(2 * math.pi * t), tail_phase=t * 3.0)
    FR.append((3, render(build_body(el, lg, tl), 'wide', ears=0.25 + 0.45 * s, hup=2.0 + 4.0 * s)))
# 4 跳跃（8 帧）：蹲 -> 蹬地 -> 悬空 -> 落地
jump = []
el, lg, tl = crouch_parts(b=0.0, sway=0.0, tip=(114.0, 66.0))
jump.append(render(build_body(el, lg, tl), 'focus', ears=0.0, hup=0.0))
el = [(59.0, 81.0, 18.0, 20.0), (81.0, 85.0, 29.0, 16.5), (95.0, 86.0, 18.5, 17.0)]
lg = [
    leg((52.0, 88.0), (38.0, 94.0), 5.5, 5.0, (35.5, 95.0, 6.2, 4.6)),
    leg((62.0, 90.0), (48.0, 96.0), 5.4, 4.9, (45.5, 97.0, 6.0, 4.5)),
    leg((91.0, 88.0), (104.0, 98.0), 5.5, 4.9, (106.0, 99.2, 6.2, 4.4)),
    leg((99.0, 87.0), (109.0, 96.0), 5.4, 4.8, (111.0, 97.2, 6.0, 4.4)),
]
tl = [(98.0, 82.0, 114.0, 69.0, 103.0, 52.0, 109.0, 33.0)]
jump.append(render(build_body(el, lg, tl), 'wide', ears=0.3, hup=5.0))
for b, tip, ear, hup in [(0.0, (107.0, 28.0), 0.4, 7.0), (-2.0, (106.0, 29.0), 0.45, 8.0)]:
    el = [(58.0, 72.0 + b, 17.0, 18.0), (79.0, 75.5 + b, 27.0, 14.5), (93.0, 77.5 + b, 17.0, 15.0)]
    lg = [
        leg((52.0, 81.0 + b), (47.0, 93.0 + b), 5.4, 4.8, (45.5, 94.5 + b, 5.8, 4.3)),
        leg((63.0, 82.0 + b), (58.0, 94.0 + b), 5.3, 4.7, (56.5, 95.5 + b, 5.6, 4.2)),
        leg((89.0, 83.0 + b), (92.0, 95.0 + b), 5.4, 4.8, (94.0, 96.5 + b, 5.8, 4.3)),
        leg((98.0, 82.0 + b), (101.0, 94.0 + b), 5.3, 4.7, (103.0, 95.5 + b, 5.6, 4.2)),
    ]
    tl = [(96.0, 77.0 + b, 110.0, 62.0 + b, 96.0, 45.0 + b, 104.0, 27.0)]
    jump.append(render(build_body(el, lg, tl), 'wide', ears=ear, hup=hup))
el = [(59.0, 77.0, 18.0, 19.5), (82.0, 81.0, 29.0, 16.5), (95.0, 82.0, 18.5, 17.0)]
lg = [
    leg((54.0, 87.0), (51.0, 102.0), 5.5, 4.9, (50.0, 104.0, 6.2, 4.4)),
    leg((64.0, 88.0), (61.0, 103.0), 5.4, 4.8, (60.0, 105.0, 6.0, 4.3)),
    leg((91.0, 88.0), (94.0, 104.0), 5.5, 4.9, (95.0, 106.0, 6.2, 4.4)),
    leg((100.0, 87.0), (102.0, 103.0), 5.4, 4.8, (103.0, 105.0, 6.0, 4.3)),
]
tl = [(98.0, 82.0, 113.0, 76.0, 103.0, 58.0, 109.0, 38.0)]
jump.append(render(build_body(el, lg, tl), 'wide', ears=0.3, hup=3.0))
el = [(59.0, 83.0, 18.0, 19.5), (82.0, 87.0, 29.0, 16.5), (95.0, 88.0, 18.5, 17.0)]
lg = [
    leg((54.0, 91.0), (51.0, 108.0), 5.6, 5.0, (50.5, 110.2, 6.2, 4.4)),
    leg((64.0, 92.0), (61.5, 109.0), 5.5, 4.9, (61.0, 111.2, 6.0, 4.3)),
    leg((91.0, 92.0), (93.0, 109.0), 5.6, 5.0, (94.0, 111.2, 6.2, 4.4)),
    leg((100.0, 91.0), (101.0, 108.0), 5.5, 4.9, (102.0, 110.2, 6.0, 4.3)),
]
tl = [(98.0, 86.0, 113.0, 78.0, 103.0, 60.0, 109.0, 40.0)]
jump.append(render(build_body(el, lg, tl), 'open', ears=0.2, hup=1.0))
el, lg, tl = crouch_parts(b=1.0, sway=0.0, tip=(113.0, 60.0))
jump.append(render(build_body(el, lg, tl), 'open', ears=0.15, hup=0.0))
el, lg, tl = crouch_parts(b=0.4, sway=2.0, tip=(114.0, 56.0))
jump.append(render(build_body(el, lg, tl), 'open', ears=0.1, hup=0.0))
for f in jump:
    FR.append((4, f))
# 5 竖耳听（8 帧）：坐姿，耳朵竖起，歪头瞪眼
for k in range(8):
    t = k / 7
    s = min(1.0, t * 4.0)
    hup = [2.0, 8.0, 13.0, 10.0, 11.0, 13.0, 12.0, 10.0][k]
    ears = [0.3, 0.8, 1.1, 1.1, 0.95, 1.1, 1.05, 1.1][k]
    el, lg, tl = sit_parts(b=0.0, sway=1.2 * math.sin(2 * math.pi * t), tail_phase=t * 3.0)
    FR.append((5, render(build_body(el, lg, tl), 'wide', ears=ears, hup=hup)))
# 6 舔爪（8 帧）：左前爪抬到嘴边，闭眼，吐舌
lick = []
for k, (raised, mode, hup, tongue) in enumerate([
    (0.35, 'open', 1.0, False), (0.85, 'open', -2.0, False), (1.0, 'closed', -4.0, False),
    (1.0, 'closed', -5.0, True), (1.0, 'closed', -4.0, False), (1.0, 'closed', -5.0, True),
    (0.7, 'open', -2.0, False), (0.2, 'open', 0.0, False)]):
    el, lg, tl = sit_parts(b=0.0, sway=0.9 * math.sin(2 * math.pi * k / 8), tail_phase=k / 8 * 6.28, raised=raised)
    det = []
    if raised > 0.7:
        # 肉垫
        det += [
            ('ell', (35.2, 69.3, 37.6, 72.1), NOSE),
            ('ell', (31.6, 65.8, 33.0, 67.2), NOSE),
            ('ell', (34.3, 64.9, 35.7, 66.4), NOSE),
            ('ell', (37.0, 65.8, 38.4, 67.2), NOSE),
        ]
    if tongue:
        det += [('cap', (24.3, 57.4), (30.0, 62.4), (240, 140, 154, 255), 2.0)]
    FR.append((6, render(build_body(el, lg, tl), mode, ears=0.0, hup=hup, details=det)))
# 7 伸懒腰（8 帧）：前爪前伸、胸压低、后臀抬起、闭眼
stretch_hold = {
    'el': [(55.0, 92.0, 18.0, 16.0), (76.0, 88.0, 27.0, 17.0), (94.0, 82.0, 18.0, 20.0)],
    'lg': [
        leg((52.0, 96.0), (31.0, 111.0), 5.6, 5.0, (28.5, 112.5, 6.4, 4.6)),
        leg((61.0, 98.0), (41.0, 112.0), 5.4, 5.0, (38.5, 113.5, 6.2, 4.5)),
        leg((91.0, 92.0), (92.0, 111.5), 5.8, 5.2, (92.5, 114.0, 6.4, 4.6)),
        leg((101.0, 91.0), (102.0, 111.0), 5.7, 5.1, (102.5, 113.5, 6.2, 4.5)),
    ],
}
stretch_half = {
    'el': [(59.0, 88.0, 19.0, 19.0), (82.0, 88.0, 28.0, 18.0), (95.0, 86.0, 18.0, 19.0)],
    'lg': [
        leg((55.0, 96.0), (38.0, 109.0), 5.8, 5.2, (36.0, 110.8, 6.4, 4.5)),
        leg((65.0, 97.0), (48.0, 110.0), 5.7, 5.1, (46.0, 111.8, 6.2, 4.4)),
        leg((92.0, 94.0), (93.0, 112.5), 5.8, 5.2, (93.5, 115.0, 6.4, 4.6)),
        leg((101.0, 93.0), (102.0, 112.0), 5.7, 5.1, (102.5, 114.5, 6.2, 4.5)),
    ],
}
for k in range(8):
    if k in (0, 7):
        s = stretch_half
        mode, hup, mouth = 'open', -3.0, 'closed'
    elif k == 1:
        s = stretch_hold
        mode, hup, mouth = 'closed', -7.0, 'closed'
    elif k == 6:
        s = stretch_half
        mode, hup, mouth = 'open', -3.0, 'closed'
    else:
        s = stretch_hold
        mode, hup = 'closed', -7.0
        mouth = 'open' if k in (3, 4, 5) else 'closed'
    sway = 1.5 * math.sin(2 * math.pi * k / 8)
    tl = [(99.0, 84.0, 112.0 + sway, 72.0, 102.0 + sway, 50.0, 107.0 + sway, 26.0)]
    FR.append((7, render(build_body(s['el'], s['lg'], tl), mode, ears=0.0, hup=hup, mouth=mouth)))

# —— 写出（SWA2：每帧多带尾尖 ax/ay）——
out = bytearray(b'SWA2' + struct.pack('<I', len(FR)))
for st, im in FR:
    ax, ay = im.info.get('tail_tip', (0, 0))
    out += struct.pack('<BHHHH', st, S, S, ax, ay) + im.tobytes()
open(os.path.join(HERE, 'sprites.bin'), 'wb').write(out)
# 托盘图标备用：独立猫头（深色线稿完整、透明底）
head_im = icon_source()
ico = bytearray(struct.pack('<HHH', 0, 1, 4))
entries = b''
data = b''
off = 6 + 16 * 4
for z in (16, 24, 32, 48):
    b = io.BytesIO()
    head_im.resize((z, z), Image.LANCZOS).save(b, 'PNG')
    png = b.getvalue()
    entries += struct.pack('<BBBBHHII', z, z, 0, 0, 0, 0, len(png), off)
    data += png
    off += len(png)
open(os.path.join(HERE, 'icon.ico'), 'wb').write(bytes(ico) + entries + data)
# 预览：一个状态一行
COLS = 16
CELL = 136
LEFT = 118
TOP = 42
sheet = Image.new('RGBA', (LEFT + COLS * CELL, TOP + 8 * CELL), (241, 243, 239, 255))
sd = ImageDraw.Draw(sheet)
try:
    fnt = ImageFont.truetype('C:/Windows/Fonts/segoeui.ttf', 17)
except OSError:
    try:
        fnt = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf', 17)
    except OSError:
        fnt = ImageFont.load_default()
names = ['0  SIT', '1  RUN', '2  POUNCE', '3  ALERT', '4  JUMP', '5  LISTEN', '6  LICK', '7  STRETCH']
sd.text((16, 12), 'MEOW FOLLOW', fill=(36, 48, 54, 255), font=fnt)
counts = {i: sum(1 for st, _ in FR if st == i) for i in range(8)}
for r in range(8):
    sd.text((16, TOP + r * CELL + 60), names[r], fill=(44, 62, 70, 255), font=fnt)
    for c in range(COLS):
        if c >= counts[r]:
            break
        idx = sum(counts[x] for x in range(r)) + c
        st, im = FR[idx]
        sheet.paste(im, (LEFT + c * CELL + 4, TOP + r * CELL + 4), im)
sheet.convert('RGB').save(os.path.join(HERE, 'preview.png'))
print('frames', len(FR), '| sprites.bin', len(out), '| icon', os.path.getsize(os.path.join(HERE, 'icon.ico')))
print('states', ' '.join(f'{i}:{counts[i]}' for i in range(8)), '| FACE', FACE)
