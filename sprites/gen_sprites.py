"""燕随 · 精灵图生成器。输出 sprites.bin（SWAL 格式）与 preview.png。用法：C:\\AI\\venv\\Scripts\\python.exe -X utf8 gen_sprites.py"""
import os, struct, math
from PIL import Image, ImageDraw, ImageFilter, ImageChops
import numpy as np
HERE = os.path.dirname(os.path.abspath(__file__))
S, SS = 128, 3; N = S * SS
DAI = (40, 68, 92, 255); DAI_DARK = (16, 30, 46, 255); EDGE = (240, 242, 236, 255); SEAL = (186, 40, 32, 255); PAPER = (244, 242, 230, 255); LAKE = (196, 226, 236, 255)
def P(pts): return [(x * SS, y * SS) for x, y in pts]
def rot_pt(pt, c, deg):
    a = math.radians(deg); x, y = pt[0] - c[0], pt[1] - c[1]
    return (c[0] + x * math.cos(a) - y * math.sin(a), c[1] + x * math.sin(a) + y * math.cos(a))
def wash(seed=0):
    rng = np.random.default_rng(seed); yy, xx = np.mgrid[0:N, 0:N]
    t = np.clip((yy / N) * 0.8 + rng.normal(0, 0.03, (N, N)), 0, 1)
    arr = np.zeros((N, N, 4), dtype=np.uint8)
    for i in range(3): arr[..., i] = (DAI[i] * (1 - t) + DAI_DARK[i] * t).astype(np.uint8)
    arr[..., 3] = 255
    return Image.fromarray(arr, 'RGBA')
SH = (48, 40)
def swallow(flap=0.0, tail=0.0, bob=0.0, tilt=0.0, spread=1.0):
    """面向左（喙在左上）。flap 上翅角度，tail 尾摆角度，bob 身体上下，tilt 整体前倾（正=低头）。"""
    m = Image.new('L', (N, N), 0); d = ImageDraw.Draw(m)
    d.ellipse([14 * SS, (18 + bob) * SS, 46 * SS, (48 + bob) * SS], fill=255)
    d.polygon(P([(4, 28 + bob), (22, 26 + bob), (22, 35 + bob)]), fill=255)
    d.polygon(P([(30, 26 + bob), (66, 32 + bob), (96, 54 + bob), (68, 64 + bob), (38, 54 + bob)]), fill=255)
    tb = (88, 56 + bob); tailp = [(88, 50 + bob), (124, 36), (110, 60), (124, 86), (86, 64 + bob)]
    d.polygon(P([rot_pt(q, tb, tail) for q in tailp]), fill=255)
    upper = [(SH[0] - 8, SH[1] + 4), (SH[0] + 12, SH[1] - 8), (SH[0] + 50 * spread, SH[1] - 34 * spread), (SH[0] + 40 * spread, SH[1] - 2), (SH[0] + 12, SH[1] + 12)]
    lower = [(SH[0] - 2, SH[1] + 8), (SH[0] + 20, SH[1] + 10), (SH[0] + 48 * spread, SH[1] + 44 * spread), (SH[0] + 16, SH[1] + 32)]
    d.polygon(P([rot_pt(q, SH, flap) for q in upper]), fill=255); d.polygon(P([rot_pt(q, SH, -flap * 0.5) for q in lower]), fill=255)
    L = Image.new('RGBA', (N, N), (0, 0, 0, 0))
    sh = Image.new('RGBA', (N, N), (0, 0, 0, 0)); sh.paste(Image.new('RGBA', (N, N), (0, 0, 0, 110)), (0, 0), m.filter(ImageFilter.GaussianBlur(3 * SS))); L.alpha_composite(sh, (int(2 * SS), int(3 * SS)))
    L.paste(wash(), (0, 0), m)
    e = ImageChops.subtract(m, m.filter(ImageFilter.MinFilter(7))); L.paste(Image.new('RGBA', (N, N), EDGE), (0, 0), e)
    dl = Image.new('RGBA', (N, N), (0, 0, 0, 0)); dd = ImageDraw.Draw(dl)
    dd.polygon(P([rot_pt(q, SH, flap) for q in upper]), fill=(76, 116, 146, 255)); dd.polygon(P([rot_pt(q, SH, -flap * 0.5) for q in lower]), fill=(58, 96, 124, 255))
    dd.polygon(P([(22, 32 + bob), (38, 32 + bob), (36, 44 + bob), (24, 44 + bob)]), fill=SEAL)
    dd.ellipse([25 * SS, (26 + bob) * SS, 31 * SS, (32 + bob) * SS], fill=PAPER)
    dd.line([(52 * SS, (42 + bob) * SS), (90 * SS, (56 + bob) * SS)], fill=LAKE, width=2 * SS)
    L.alpha_composite(Image.composite(dl, Image.new('RGBA', (N, N), (0, 0, 0, 0)), m))
    if tilt:
        L = L.rotate(tilt, center=(60 * SS, 50 * SS), resample=Image.BICUBIC)
    return L.resize((S, S), Image.LANCZOS)
FRAMES = []  # (state, image)
for k in range(16): FRAMES.append((0, swallow(flap=5 * math.sin(2 * math.pi * k / 16), tail=6 * math.sin(2 * math.pi * k / 16 + 1), bob=1.5 * math.sin(2 * math.pi * k / 16 + 0.5), spread=0.55)))
for k in range(16): FRAMES.append((1, swallow(flap=24 * math.sin(2 * math.pi * k / 16), tail=8 * math.sin(2 * math.pi * k / 16 + 1), bob=2.5 * math.sin(4 * math.pi * k / 16), spread=1.0)))
for k in range(8):
    t = k / 7; FRAMES.append((2, swallow(flap=-30 * math.sin(math.pi * t), tail=-12 * math.sin(math.pi * t), bob=10 * math.sin(math.pi * t), tilt=16 * math.sin(math.pi * t), spread=0.9)))
for k in range(8):
    t = k / 7; FRAMES.append((3, swallow(flap=0, tail=16 * math.sin(2 * math.pi * t), bob=0.5 * math.sin(2 * math.pi * t), spread=0.55)))
out = bytearray(b'SWAL' + struct.pack('<I', len(FRAMES)))
for st, im in FRAMES:
    out += struct.pack('<BHH', st, S, S) + im.tobytes()
open(os.path.join(HERE, 'sprites.bin'), 'wb').write(out)
sheet = Image.new('RGBA', (8 * 136, 6 * 136), (30, 46, 62, 255))
for i, (st, im) in enumerate(FRAMES):
    sheet.paste(im, ((i % 8) * 136 + 4, (i // 8) * 136 + 4), im)
sheet.save(os.path.join(HERE, 'preview.png'))
print('frames', len(FRAMES), '| bytes', len(out))
