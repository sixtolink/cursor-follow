"""喵随 · 鼠标本体精灵生成器（占位版，形象待灼晚重设计）。输出 mouse.bin（SWAL）、mouse_preview.png。
状态：100 空闲 101 左键 102 右键 103 中键 104 侧键X1 105 侧键X2 106 滚轮上 107 滚轮下。画布 64×96，鼠标竖放、正面朝上。"""
import os, struct, math
from PIL import Image, ImageDraw, ImageFilter, ImageChops
HERE = os.path.dirname(os.path.abspath(__file__))
W, H, SS = 64, 96, 4
NW, NH = W * SS, H * SS
BODY = (34, 48, 66, 255); BTN = (52, 74, 98, 255); EDGE = (238, 240, 244, 255); GAP = (16, 20, 28, 255); SEAL = (214, 80, 70, 255); LAKE = (196, 226, 236, 255)
def P(pts): return [(x * SS, y * SS) for x, y in pts]
def mouse(press=None, wheel=None, t=0.0, alpha=255, bob=0.0):
    """press: 'L'/'R'/'M'/'X1'/'X2'；wheel: -1 上 / +1 下；t 动画进度 0..1。"""
    scale = 1.0 - 0.08 * math.sin(math.pi * t) if press else 1.0
    m = Image.new('L', (NW, NH), 0); d = ImageDraw.Draw(m)
    cx, top, r, body_h = 32.0, 10.0 + bob, 21.0, 68.0
    def ellipse(cxx, cyy, rx, ry):
        d.ellipse([(cxx - rx) * SS, (cyy - ry) * SS, (cxx + rx) * SS, (cyy + ry) * SS], fill=255)
    # 整体按 scale 缩放（围绕中心）
    def S(x, y): return (32 + (x - 32) * scale, 48 + (y - 48) * scale)
    c0 = S(cx - r, top); c1 = S(cx + r, top + body_h + 8)
    d.rounded_rectangle([c0[0] * SS, c0[1] * SS, c1[0] * SS, c1[1] * SS], radius=r * scale * SS, fill=255)
    L = Image.new('RGBA', (NW, NH), (0, 0, 0, 0))
    sh = Image.new('RGBA', (NW, NH), (0, 0, 0, 0)); sh.paste(Image.new('RGBA', (NW, NH), (0, 0, 0, 90)), (0, 0), m.filter(ImageFilter.GaussianBlur(2.5 * SS))); L.alpha_composite(sh, (int(1.5 * SS), int(2 * SS)))
    L.paste(Image.new('RGBA', (NW, NH), BODY), (0, 0), m)
    # 分缝
    split_y = top + 36; gx0, gy0 = S(cx, top + 4); gx1, gy1 = S(cx, split_y)
    ImageDraw.Draw(L).line([gx0 * SS, gy0 * SS, gx1 * SS, gy1 * SS], fill=GAP, width=int(1.4 * SS))
    lx0, ly0 = S(cx - r + 2, split_y); rx1, ry1 = S(cx + r - 2, split_y)
    ImageDraw.Draw(L).line([lx0 * SS, ly0 * SS, rx1 * SS, ry1 * SS], fill=GAP, width=int(1.4 * SS))
    # 滚轮槽
    wx0, wy0 = S(cx - 3, top + 12); wx1, wy1 = S(cx + 3, top + 28)
    ImageDraw.Draw(L).rounded_rectangle([wx0 * SS, wy0 * SS, wx1 * SS, wy1 * SS], radius=3 * SS, fill=BTN)
    # 侧键凸起（左侧）
    for yc in (top + 30, top + 48):
        sx0, sy0 = S(cx - r - 5, yc - 6); sx1, sy1 = S(cx - r + 3, yc + 6)
        ImageDraw.Draw(L).rounded_rectangle([sx0 * SS, sy0 * SS, sx1 * SS, sy1 * SS], radius=4 * SS, fill=BTN)
    # 按钮面
    lx0, ly0 = S(cx - r + 2, top + 2); lx1, ly1 = S(cx - 1, split_y - 1)
    ImageDraw.Draw(L).rounded_rectangle([lx0 * SS, ly0 * SS, lx1 * SS, ly1 * SS], radius=8 * SS, fill=BTN)
    rx0, ry0 = S(cx + 1, top + 2); rx1, ry1 = S(cx + r - 2, split_y - 1)
    ImageDraw.Draw(L).rounded_rectangle([rx0 * SS, ry0 * SS, rx1 * SS, ry1 * SS], radius=8 * SS, fill=BTN)
    # 描边
    e = ImageChops.subtract(m, m.filter(ImageFilter.MinFilter(5))); L.paste(Image.new('RGBA', (NW, NH), EDGE), (0, 0), e)
    # 点亮
    hot = press is not None and t < 0.75
    if hot:
        color = SEAL
        if press == 'L': ImageDraw.Draw(L).rounded_rectangle([lx0 * SS, ly0 * SS, lx1 * SS, ly1 * SS], radius=8 * SS, fill=color)
        if press == 'R': ImageDraw.Draw(L).rounded_rectangle([rx0 * SS, ry0 * SS, rx1 * SS, ry1 * SS], radius=8 * SS, fill=color)
        if press == 'M': ImageDraw.Draw(L).rounded_rectangle([wx0 * SS, wy0 * SS, wx1 * SS, wy1 * SS], radius=3 * SS, fill=color)
        if press in ('X1', 'X2'):
            yc = top + 30 if press == 'X1' else top + 48; sx0, sy0 = S(cx - r - 5, yc - 6); sx1, sy1 = S(cx - r + 3, yc + 6)
            ImageDraw.Draw(L).rounded_rectangle([sx0 * SS, sy0 * SS, sx1 * SS, sy1 * SS], radius=4 * SS, fill=color)
    if wheel:
        # 箭头在槽内上下移动
        prog = t if wheel > 0 else 1 - t
        ay = top + 26 - 14 * prog; ax = cx + 11
        tri = [(ax - 5, ay + 4 * wheel), (ax + 5, ay + 4 * wheel), (ax, ay - 4 * wheel)]
        ImageDraw.Draw(L).polygon(P(tri), fill=LAKE, outline=EDGE)
        ImageDraw.Draw(L).rounded_rectangle([wx0 * SS, wy0 * SS, wx1 * SS, wy1 * SS], radius=3 * SS, fill=(228, 84, 64, 255))
    out = L.resize((W, H), Image.LANCZOS)
    if alpha < 255:
        a = out.split()[3].point(lambda v: v * alpha // 255); out.putalpha(a)
    return out
FR = []
for k in range(4): FR.append((100, mouse(t=0, alpha=120, bob=1.0 * math.sin(2 * math.pi * k / 4))))
for st, key in ((101, 'L'), (102, 'R'), (103, 'M'), (104, 'X1'), (105, 'X2')):
    for k in range(6): FR.append((st, mouse(press=key, t=k / 6)))
for st, w in ((106, -1), (107, 1)):
    for k in range(6): FR.append((st, mouse(wheel=w, t=k / 6, alpha=230)))
out = bytearray(b'SWAL' + struct.pack('<I', len(FR)))
for st, im in FR: out += struct.pack('<BHH', st, W, H) + im.tobytes()
open(os.path.join(HERE, 'mouse.bin'), 'wb').write(out)
sheet = Image.new('RGBA', (13 * 72, 3 * 104), (30, 46, 62, 255))
for i, (st, im) in enumerate(FR): sheet.paste(im, ((i % 13) * 72 + 4, (i // 13) * 104 + 4), im)
sheet.save(os.path.join(HERE, 'mouse_preview.png'))
print('mouse frames', len(FR), '| mouse.bin', len(out), 'bytes')
