"""燕随·猫版 · 精灵与托盘图标生成器。输出 sprites.bin（SWAL）、icon.ico、preview.png。
状态：0 待机 1 奔跑 2 扑抓(左键) 3 警觉(右键) 4 跳跃(中键) 5 竖耳听(滚轮) 6 舔爪(X1) 7 伸懒腰(X2)"""
import os, struct, math, io
from PIL import Image, ImageDraw, ImageFilter, ImageChops
import numpy as np
HERE = os.path.dirname(os.path.abspath(__file__))
S, SS = 128, 3; N = S * SS
FUR = (30, 38, 52, 255); FUR_L = (46, 58, 78, 255); BELLY = (98, 110, 132, 255); EDGE = (238, 240, 244, 255)
EYE = (246, 206, 92, 255); PUPIL = (16, 20, 28, 255); PINK = (240, 140, 150, 255); NOSE = (232, 120, 130, 255); BLUSH = (240, 120, 120, 90)
def P(pts): return [(x * SS, y * SS) for x, y in pts]
def rot_pt(pt, c, deg):
    a = math.radians(deg); x, y = pt[0] - c[0], pt[1] - c[1]
    return (c[0] + x * math.cos(a) - y * math.sin(a), c[1] + x * math.sin(a) + y * math.cos(a))
def ell(mask, cx, cy, rx, ry, deg=0):
    if abs(deg) < 0.5:
        ImageDraw.Draw(mask).ellipse([(cx - rx) * SS, (cy - ry) * SS, (cx + rx) * SS, (cy + ry) * SS], fill=255); return
    w, h = int(2 * rx * SS) + 6, int(2 * ry * SS) + 6
    tmp = Image.new('L', (w, h), 0); ImageDraw.Draw(tmp).ellipse([3, 3, w - 3, h - 3], fill=255)
    tmp = tmp.rotate(-deg, resample=Image.BICUBIC, expand=False); mask.paste(tmp, (int(cx * SS - w / 2), int(cy * SS - h / 2)), tmp)
def capsule(mask, x0, y0, x1, y1, r):
    d = ImageDraw.Draw(mask)
    for t in [i / 12 for i in range(13)]:
        x, y = x0 + (x1 - x0) * t, y0 + (y1 - y0) * t
        d.ellipse([(x - r) * SS, (y - r) * SS, (x + r) * SS, (y + r) * SS], fill=255)
def bez(p0, p1, p2, n=16):
    return [((1 - t) ** 2 * p0[0] + 2 * (1 - t) * t * p1[0] + t * t * p2[0], (1 - t) ** 2 * p0[1] + 2 * (1 - t) * t * p1[1] + t * t * p2[1]) for t in [i / n for i in range(n + 1)]]
def cat(pose='sit', bob=0.0, tilt=0.0, tail_a=0.0, tail_b=0.0, ear=0.0, blink=0.0, wide=False, legs=(0, 0, 0, 0), head_dx=0.0, head_dy=0.0, head_tilt=0.0, paw=0.0, lick=False, mouth=0.0):
    """面向左。legs: 四条腿的前后偏移 (前左,前右,后左,后右)；paw: 前爪抬起 0..1；lick: 伸舌。"""
    m = Image.new('L', (N, N), 0)
    if pose == 'sit':
        bx, by, brx, bry, bang = 78, 86 + bob, 24, 18, -8
        hx, hy = 44 + head_dx, 48 + bob + head_dy
        leg_y = (108 + bob,)
        capsule(m, 56, 92 + bob, 54 + legs[0], 110 + bob, 5); capsule(m, 68, 96 + bob, 66 + legs[1], 110 + bob, 5)
        ell(m, 84, 104 + bob, 10, 5, 0); ell(m, 96, 102 + bob, 9, 5, 0)
    elif pose == 'run':
        bx, by, brx, bry, bang = 74, 84 + bob, 28, 16, 8
        hx, hy = 38 + head_dx, 52 + bob + head_dy
        capsule(m, 56, 90 + bob, 52 + legs[0], 108 + bob, 5); capsule(m, 60, 92 + bob, 70 + legs[1], 108 + bob, 5)
        capsule(m, 90, 92 + bob, 84 + legs[2], 108 + bob, 5); capsule(m, 96, 92 + bob, 106 + legs[3], 108 + bob, 5)
    elif pose == 'crouch':
        bx, by, brx, bry, bang = 76, 92 + bob, 30, 14, 0
        hx, hy = 40 + head_dx, 58 + bob + head_dy
        capsule(m, 50, 98 + bob, 44 + legs[0], 112 + bob, 5); capsule(m, 64, 100 + bob, 60 + legs[1], 112 + bob, 5)
        ell(m, 90, 106 + bob, 12, 6, 0); ell(m, 102, 104 + bob, 10, 5, 0)
    elif pose == 'situp':
        bx, by, brx, bry, bang = 86, 84 + bob, 20, 24, 20
        hx, hy = 50 + head_dx, 46 + bob + head_dy
        ell(m, 82, 108 + bob, 14, 6, 0); ell(m, 98, 106 + bob, 12, 6, 0)
        capsule(m, 70, 70 + bob, 66, 108 + bob, 5); capsule(m, 76, 70 + bob, 74, 108 + bob, 5)
    elif pose == 'air':
        bx, by, brx, bry, bang = 76, 76 + bob, 26, 16, -6
        hx, hy = 42 + head_dx, 46 + bob + head_dy
        ell(m, 58, 90 + bob, 7, 5, 0); ell(m, 70, 90 + bob, 7, 5, 0); ell(m, 92, 88 + bob, 7, 5, 0); ell(m, 102, 86 + bob, 7, 5, 0)
    elif pose == 'listen':
        bx, by, brx, bry, bang = 78, 86 + bob, 24, 18, -8
        hx, hy = 44 + head_dx, 44 + bob + head_dy
        ell(m, 84, 104 + bob, 10, 5, 0); ell(m, 96, 102 + bob, 9, 5, 0)
        capsule(m, 58, 92 + bob, 56, 110 + bob, 5); capsule(m, 68, 96 + bob, 66, 110 + bob, 5)
    elif pose == 'lick':
        bx, by, brx, bry, bang = 80, 88 + bob, 24, 17, -6
        hx, hy = 48 + head_dx, 56 + bob + head_dy
        ell(m, 86, 104 + bob, 10, 5, 0); ell(m, 98, 102 + bob, 9, 5, 0)
        capsule(m, 60, 94 + bob, 56, 110 + bob, 5)
    elif pose == 'stretch':
        bx, by, brx, bry, bang = 80, 78 + bob, 30, 15, 22
        hx, hy = 36 + head_dx, 74 + bob + head_dy
        capsule(m, 48, 86 + bob, 36 + legs[0], 110 + bob, 5); capsule(m, 54, 86 + bob, 44 + legs[1], 110 + bob, 5)
        ell(m, 94, 96 + bob, 9, 5, 0); ell(m, 104, 94 + bob, 8, 5, 0)
    # 尾巴：从身后的根部出发的两段贝塞尔
    tail_root = (bx + brx * 0.9 * math.cos(math.radians(bang)), by + bry * 0.2)
    a1 = math.radians(tail_a); a2 = math.radians(tail_b)
    L1 = 30; mid = (tail_root[0] + L1 * math.cos(a1), tail_root[1] + L1 * math.sin(a1))
    L2 = 26; tip = (mid[0] + L2 * math.cos(a2), mid[1] + L2 * math.sin(a2))
    for (x, y) in bez(tail_root, mid, tip): ImageDraw.Draw(m).ellipse([(x - 5) * SS, (y - 5) * SS, (x + 5) * SS, (y + 5) * SS], fill=255)
    ell(m, bx, by, brx, bry, bang)
    # 前爪（抬起时画一个伸出的爪）
    if paw > 0:
        capsule(m, bx - 10, by + 4, bx - 10 - 26 * paw, by - 4 + 6 * (1 - paw), 5)
    hr = 24
    hc = (hx, hy)
    d = ImageDraw.Draw(m)
    for sgn in (-1, 1):
        base = (hx + sgn * 12, hy - 18); apex = rot_pt((hx + sgn * 20, hy - 36 - ear * (1 if sgn > 0 else 0.6)), base, sgn * 4)
        d.polygon(P([base, apex, (hx + sgn * 5, hy - 23)]), fill=255)
    d.ellipse([(hx - hr) * SS, (hy - hr) * SS, (hx + hr) * SS, (hy + hr) * SS], fill=255)
    L = Image.new('RGBA', (N, N), (0, 0, 0, 0))
    sh = Image.new('RGBA', (N, N), (0, 0, 0, 0)); sh.paste(Image.new('RGBA', (N, N), (0, 0, 0, 100)), (0, 0), m.filter(ImageFilter.GaussianBlur(3 * SS))); L.alpha_composite(sh, (int(2 * SS), int(3 * SS)))
    L.paste(Image.new('RGBA', (N, N), FUR), (0, 0), m)
    e = ImageChops.subtract(m, m.filter(ImageFilter.MinFilter(5))); L.paste(Image.new('RGBA', (N, N), EDGE), (0, 0), e)
    def over(color, mask):
        c = Image.new('RGBA', (N, N), color); c.putalpha(ImageChops.multiply(mask, m)); L.alpha_composite(c)
    # 肚皮 / 口鼻处浅毛
    belly = Image.new('L', (N, N), 0); ell(belly, bx - 4, by + 4, brx * 0.6, bry * 0.6, bang); over(BELLY, belly)
    muzzle = Image.new('L', (N, N), 0); ell(muzzle, hx - 10, hy + 9, 12, 8); over(BELLY, muzzle)
    # 耳内
    for sgn in (-1, 1):
        inner = Image.new('L', (N, N), 0); ImageDraw.Draw(inner).polygon(P([(hx + sgn * 11, hy - 17), rot_pt((hx + sgn * 18, hy - 32 - ear * (1 if sgn > 0 else 0.6)), (hx + sgn * 12, hy - 18), sgn * 4), (hx + sgn * 7, hy - 21)]), fill=255); over(PINK, inner)
    dd = ImageDraw.Draw(L, 'RGBA')
    # 眼睛
    for ex in (hx - 10, hx + 6):
        if blink >= 0.5:
            dd.line([(ex - 6) * SS, (hy - 2) * SS, (ex + 6) * SS, (hy - 2) * SS], fill=PUPIL, width=3 * SS)
        else:
            rx, ry = (7, 9) if not wide else (8, 10)
            dd.ellipse([(ex - rx) * SS, (hy - 2 - ry) * SS, (ex + rx) * SS, (hy - 2 + ry) * SS], fill=EYE)
            dd.ellipse([(ex - 3) * SS, (hy - 2 - ry + 2) * SS, (ex + 3) * SS, (hy - 2 + ry - 2) * SS], fill=PUPIL)
            dd.ellipse([(ex - 1) * SS, (hy - 2 - ry + 3) * SS, (ex + 3) * SS, (hy - 2 - ry + 7) * SS], fill=(255, 255, 255, 255))
    dd.polygon(P([(hx - 6, hy + 6), (hx - 2, hy + 6), (hx - 4, hy + 9)]), fill=NOSE)
    if mouth > 0: dd.ellipse([(hx - 7) * SS, (hy + 9) * SS, (hx - 1) * SS, (hy + 9 + 5 * mouth) * SS], fill=PINK)
    if lick: dd.ellipse([(hx - 14) * SS, (hy + 10) * SS, (hx - 6) * SS, (hy + 20) * SS], fill=PINK)
    dd.ellipse([(hx - 20) * SS, (hy + 2) * SS, (hx - 12) * SS, (hy + 8) * SS], fill=BLUSH); dd.ellipse([(hx + 8) * SS, (hy + 2) * SS, (hx + 16) * SS, (hy + 8) * SS], fill=BLUSH)
    for k in (-1, 0, 1):
        dd.line([(hx - 16) * SS, (hy + 8 + k * 2) * SS, (hx - 36) * SS, (hy + 4 + k * 5) * SS], fill=(220, 224, 230, 160), width=SS)
    if tilt:
        L = L.rotate(tilt, center=(64 * SS, 60 * SS), resample=Image.BICUBIC)
    return L.resize((S, S), Image.LANCZOS)
FR = []
for k in range(16):
    t = 2 * math.pi * k / 16; blink = 1.0 if k in (7, 8) else 0.0; ear = 4 if k == 11 else 0
    FR.append((0, cat('sit', bob=1.2 * math.sin(t), tail_a=-150 + 22 * math.sin(t), tail_b=-120 + 34 * math.sin(t - 0.8), ear=ear, blink=blink, mouth=0.5 if k in (12, 13) else 0)))
for k in range(12):
    t = 2 * math.pi * k / 12; ph = math.sin(t)
    FR.append((1, cat('run', bob=3 * abs(math.sin(t)), tilt=-6, tail_a=-160 + 10 * ph, tail_b=-150 + 16 * ph, ear=-3, legs=(14 * ph, -14 * ph, -14 * ph, 14 * ph), head_dy=2 * math.sin(2 * t))))
for k in range(8):
    t = k / 7; s = math.sin(math.pi * t)
    FR.append((2, cat('crouch' if t < 0.3 else 'sit', bob=-6 * (1 - t) if t < 0.3 else -10 * s, tilt=-10 * s, tail_a=-120 - 40 * s, tail_b=-90 - 30 * s, ear=-2, paw=s, legs=(10 * s, 10 * s, 0, 0), wide=True, mouth=s)))
for k in range(8):
    t = k / 7; s = math.sin(math.pi * t)
    FR.append((3, cat('situp', bob=-2 * s, tail_a=-100 + 50 * math.sin(2 * math.pi * t), tail_b=-80 + 60 * math.sin(2 * math.pi * t), ear=5 * s, wide=True, head_dy=-3 * s)))
for k in range(8):
    t = k / 7; s = math.sin(math.pi * t)
    FR.append((4, cat('air', bob=-18 * s, tilt=-4 * s, tail_a=-170 + 30 * s, tail_b=-160 + 40 * s, ear=3 * s, legs=(0, 0, 0, 0), wide=True, mouth=s)))
for k in range(8):
    t = k / 7; s = math.sin(math.pi * t)
    FR.append((5, cat('listen', bob=-1 * s, tail_a=-150 + 10 * s, tail_b=-120 + 10 * s, ear=6 * s, wide=True, head_dy=-5 * s, head_dx=3 * s)))
for k in range(8):
    t = k / 7; s = math.sin(math.pi * t)
    FR.append((6, cat('lick', bob=2 * s, tilt=8 * s, tail_a=-150, tail_b=-130, head_dy=6 * s, head_dx=-4 * s, paw=0.55 * s, lick=(t > 0.25 and t < 0.8), blink=1.0 if 0.4 < t < 0.6 else 0.0)))
for k in range(8):
    t = k / 7; s = math.sin(math.pi * t)
    FR.append((7, cat('stretch', bob=4 * s, tilt=-6 * s, tail_a=-120 + 30 * s, tail_b=-100 + 30 * s, ear=-4 * s, legs=(10 * s, 10 * s, 0, 0), mouth=s)))
out = bytearray(b'SWAL' + struct.pack('<I', len(FR)))
for st, im in FR: out += struct.pack('<BHH', st, S, S) + im.tobytes()
open(os.path.join(HERE, 'sprites.bin'), 'wb').write(out)
head = FR[0][1].crop((14, 4, 90, 80))
ico = bytearray(struct.pack('<HHH', 0, 1, 4)); entries = b''; data = b''; off = 6 + 16 * 4
for z in (16, 24, 32, 48):
    b = io.BytesIO(); head.resize((z, z), Image.LANCZOS).save(b, 'PNG'); png = b.getvalue()
    entries += struct.pack('<BBBBHHII', z, z, 0, 0, 0, 0, len(png), off); data += png; off += len(png)
open(os.path.join(HERE, 'icon.ico'), 'wb').write(bytes(ico) + entries + data)
sheet = Image.new('RGBA', (10 * 136, 8 * 136), (30, 46, 62, 255))
for i, (st, im) in enumerate(FR): sheet.paste(im, ((i % 10) * 136 + 4, (i // 10) * 136 + 4), im)
sheet.save(os.path.join(HERE, 'preview.png'))
print('frames', len(FR), '| sprites.bin', len(out), '| icon', os.path.getsize(os.path.join(HERE, 'icon.ico')))
