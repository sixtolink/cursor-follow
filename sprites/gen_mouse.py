"""喵随 · 鼠标本体精灵生成器（ComfyUI 概念图配色）。输出 mouse.bin（SWAL）、mouse_preview.png。
状态（帧数）：100 空闲 6 / 101 左键 6 / 102 右键 6 / 103 中键 6 /
104 侧键X1 6 / 105 侧键X2 6 / 106 滚轮上 5 / 107 滚轮下 5。
画布 64×96，鼠标竖放、正面朝上，整只鼠标居中留 4px 边。
空闲帧整体 alpha 120；按键/滚轮帧 alpha 255。深灰黑毛色 + 深色线稿，
侧键用猫的粉内耳色，滚轮和箭头用琥珀黄瞳色；亮键仍为朱砂。
"""
import os, struct, math, io
from PIL import Image, ImageDraw, ImageFilter, ImageChops, ImageFont
import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
W, H, SS = 64, 96, 4
NW, NH = W * SS, H * SS

# —— 颜色（与 gen_sprites.py 的猫同一套底料）——
FUR_TOP = (104, 104, 111, 255)
FUR_MID = (86, 86, 92, 255)
FUR_BOT = (65, 65, 70, 255)
OUTLINE = (35, 36, 38, 255)
SHADOW = (14, 15, 18, 255)
BTN_TOP = (121, 121, 128, 255)
BTN_MID = (100, 100, 107, 255)
BTN_BOT = (72, 72, 78, 255)
SEAM = (30, 31, 34, 255)
HILITE = (140, 140, 148)
CINNABAR_HI = (239, 117, 82)
CINNABAR = (212, 77, 57)
CINNABAR_LO = (157, 44, 34)
ROSE = (242, 172, 181, 255)
WHEEL_TOP = (163, 163, 171, 255)
WHEEL_MID = (118, 118, 126, 255)
WHEEL_BOT = (74, 74, 82, 255)
ARROW = (249, 222, 143, 255)  # 猫的琥珀黄瞳色
IDLE_ALPHA = 120


def sc(v):
    return v * SS


def blank():
    return Image.new('L', (NW, NH), 0)


def rrect(mask, x0, y0, x1, y1, r):
    ImageDraw.Draw(mask).rounded_rectangle(
        (round(sc(x0)), round(sc(y0)), round(sc(x1)), round(sc(y1))), radius=round(sc(r)), fill=255)


def rect(mask, x0, y0, x1, y1):
    ImageDraw.Draw(mask).rectangle((round(sc(x0)), round(sc(y0)), round(sc(x1)), round(sc(y1))), fill=255)


def ellipse(mask, cx, cy, rx, ry):
    ImageDraw.Draw(mask).ellipse(
        (round(sc(cx - rx)), round(sc(cy - ry)), round(sc(cx + rx)), round(sc(cy + ry))), fill=255)


def vgrad(y0, y1, stops):
    """整幅竖向渐变的 RGBA 源图。stops: [(位置0..1, (r,g,b)), ...]，位置按 y0..y1 的最终坐标。"""
    yy = np.arange(NH, dtype=np.float32) / SS
    t = np.clip((yy - y0) / max(1e-6, y1 - y0), 0.0, 1.0)
    stops = sorted(stops, key=lambda q: q[0])
    pos = np.array([p for p, _ in stops], dtype=np.float32)
    cols = np.array([c[:3] for _, c in stops], dtype=np.float32)
    g = np.zeros((NH, 3), dtype=np.float32)
    for ch in range(3):
        g[:, ch] = np.interp(t, pos, cols[:, ch])
    arr = np.zeros((NH, NW, 4), dtype=np.uint8)
    arr[..., :3] = g[:, None, :].astype(np.uint8)
    arr[..., 3] = 255
    return Image.fromarray(arr, 'RGBA')


def paint(layer, mask, src):
    if isinstance(src, tuple):
        img = Image.new('RGBA', (NW, NH), src)
    else:
        img = src.copy()
    img.putalpha(mask)
    layer.alpha_composite(img)


def soft(layer, mask, color, opacity, blur=0.0, clip=None):
    if blur:
        mask = mask.filter(ImageFilter.GaussianBlur(blur * SS))
    if clip is not None:
        mask = ImageChops.multiply(mask, clip)
    c = tuple(color[:3]) + (0,)
    img = Image.new('RGBA', (NW, NH), c)
    img.putalpha(mask.point(lambda v: int(v * opacity)))
    layer.alpha_composite(img)


def dilate(mask, px):
    return mask.filter(ImageFilter.GaussianBlur(px * SS * 0.75)).point(lambda v: 255 if v > 26 else 0)


# —— 固定几何（64×96 坐标，身体中心 x=32）——
BODY = (10.0, 8.0, 54.0, 87.0, 21.5)
INSET = (12.2, 10.2, 51.8, 84.8, 19.8)
SPLIT = 46.0
TABS = [(6.9, 34.4, 14.6, 47.0, 3.4), (6.9, 49.8, 14.6, 62.2, 3.4)]
TAB_NAMES = ('X1', 'X2')
WHEEL_SLOT = (27.4, 15.8, 36.6, 37.2, 4.3)
WHEEL = (28.6, 17.0, 35.4, 36.0, 3.0)


def build_frame(state, k, n):
    press = {101: 'L', 102: 'R', 103: 'M', 104: 'X1', 105: 'X2'}.get(state)
    wheel = -1 if state == 106 else (1 if state == 107 else 0)
    # 按下 -> 回弹的纵向挤压；最后一帧回到原形并保持亮键（按住停在末帧）
    if press:
        sy_list = [0.972, 0.952, 0.985, 1.008, 1.0, 1.0]
        sy = sy_list[min(k, 5)]
        depth_list = [0.4, 1.0, 0.75, 0.25, 0.0, 0.0] if press in ('X1', 'X2') else [0.0] * 6
        depth = depth_list[min(k, 5)]
    else:
        sy, depth = 1.0, 0.0
    # 空闲轻浮动
    dy = 0.55 * math.sin(2 * math.pi * k / n) if state == 100 else 0.0
    alpha = IDLE_ALPHA if state == 100 else 255

    # 轮廓：身体 + 左侧两个侧键凸起（按下时侧键往里缩一点）
    sil = blank()
    rrect(sil, *BODY)
    tab_masks = []
    for i, (x0, y0, x1, y1, r) in enumerate(TABS):
        shift = 1.5 * depth if press == TAB_NAMES[i] else 0.0
        tm = blank()
        rrect(tm, x0 + shift, y0 + 0.0, x1 + shift, y1, r)
        tab_masks.append(tm)
        sil = ImageChops.lighter(sil, tm)
    # 深色线稿和柔和投影
    dil = dilate(sil, 2.7)
    L = Image.new('RGBA', (NW, NH), (0, 0, 0, 0))
    sa = dil.filter(ImageFilter.GaussianBlur(1.0 * SS))
    sh = Image.new('RGBA', (NW, NH), SHADOW)
    sh.putalpha(sa.point(lambda v: int(v * 0.22)))
    shadow_layer = Image.new('RGBA', (NW, NH), (0, 0, 0, 0))
    shadow_layer.alpha_composite(sh, (round(0.7 * SS), round(1.2 * SS)))
    L.alpha_composite(shadow_layer)
    paint(L, dil, OUTLINE)

    # 身体底色
    body_grad = vgrad(BODY[1], BODY[3], [(0.0, FUR_TOP), (0.55, FUR_MID), (1.0, FUR_BOT)])
    paint(L, sil, body_grad)
    # 手掌区柔和亮面、底缘压暗
    palm_hi = blank()
    ellipse(palm_hi, 29.5, 60.0, 13.5, 8.0)
    soft(L, palm_hi, HILITE, 0.18, 2.0, sil)
    palm_lo = blank()
    ellipse(palm_lo, 32.0, 82.0, 14.0, 7.0)
    soft(L, palm_lo, (0, 0, 0), 0.22, 2.4, sil)

    # 侧键：先填色（含凸起与和身体相接的一段）
    for i, tm in enumerate(tab_masks):
        active = press == TAB_NAMES[i]
        if active:
            grad = vgrad(TABS[i][1], TABS[i][3], [(0.0, CINNABAR_HI), (0.45, CINNABAR), (1.0, CINNABAR_LO)])
        else:
            grad = vgrad(TABS[i][1], TABS[i][3], [(0.0, (250, 188, 196)), (0.55, ROSE), (1.0, (198, 124, 140))])
        paint(L, tm, grad)
        hi = blank()
        ellipse(hi, 10.2, TABS[i][1] + 2.6, 2.2, 1.6)
        soft(L, hi, (255, 224, 229), 0.25, 0.8, tm)

    # 上半按键壳：内缩 2.2px 的壳面，到横缝为止
    inset = blank()
    rrect(inset, *INSET)
    top = blank()
    rect(top, 0.0, 0.0, W, SPLIT - 0.6)
    top = ImageChops.multiply(inset, top)
    lmask = blank()
    rect(lmask, 0.0, 0.0, 31.1, SPLIT - 0.6)
    rmask = blank()
    rect(rmask, 32.9, 0.0, W, SPLIT - 0.6)
    left_mask = ImageChops.multiply(top, lmask)
    right_mask = ImageChops.multiply(top, rmask)
    for pm, active in ((left_mask, press == 'L'), (right_mask, press == 'R')):
        if active:
            grad = vgrad(10.2, SPLIT, [(0.0, CINNABAR_HI), (0.42, CINNABAR), (1.0, CINNABAR_LO)])
        else:
            grad = vgrad(10.2, SPLIT, [(0.0, BTN_TOP), (0.52, BTN_MID), (1.0, BTN_BOT)])
        paint(L, pm, grad)
        # 壳面的顶部柔光
        hi = blank()
        ellipse(hi, 22.0 if pm is left_mask else 42.0, 18.5, 7.5, 4.2)
        soft(L, hi, (236, 236, 242), 0.20, 1.6, pm)

    # 中缝、横缝
    seam_layer = Image.new('RGBA', (NW, NH), (0, 0, 0, 0))
    sd = ImageDraw.Draw(seam_layer)
    sd.line([(round(sc(32.0)), round(sc(10.0))), (round(sc(32.0)), round(sc(SPLIT - 0.3)))],
            fill=SEAM, width=max(1, round(sc(1.5))))
    sd.line([(round(sc(12.4)), round(sc(SPLIT))), (round(sc(51.6)), round(sc(SPLIT)))],
            fill=SEAM, width=max(1, round(sc(1.5))))
    L.alpha_composite(seam_layer)

    # 滚轮槽与滚轮
    slot = blank()
    rrect(slot, *WHEEL_SLOT)
    paint(L, slot, (8, 10, 15, 255))
    # 槽口内缘一圈微亮，像凹进去的边
    slot_hi = blank()
    rrect(slot_hi, WHEEL_SLOT[0] + 0.5, WHEEL_SLOT[1] + 0.5, WHEEL_SLOT[2] - 0.5, WHEEL_SLOT[3] - 0.5,
          WHEEL_SLOT[4] - 0.5)
    slot_hi = ImageChops.subtract(slot_hi, slot)  # 空
    wm = blank()
    rrect(wm, *WHEEL)
    wheel_active = (press == 'M') or bool(wheel)
    if wheel_active:
        wgrad = vgrad(WHEEL[1], WHEEL[3], [(0.0, CINNABAR_HI), (0.45, CINNABAR), (1.0, CINNABAR_LO)])
    else:
        wgrad = vgrad(WHEEL[1], WHEEL[3], [(0.0, WHEEL_TOP), (0.5, WHEEL_MID), (1.0, WHEEL_BOT)])
    paint(L, wm, wgrad)
    # 滚轮横纹（普通态）
    if not wheel_active:
        rl = Image.new('RGBA', (NW, NH), (0, 0, 0, 0))
        rd = ImageDraw.Draw(rl)
        for yy in (22.3, 26.4, 30.5):
            rd.line([(round(sc(29.2)), round(sc(yy))), (round(sc(34.8)), round(sc(yy)))],
                    fill=(249, 216, 130, 170), width=max(1, round(sc(0.95))))
        # 只留在滚轮内
        rl.putalpha(ImageChops.multiply(rl.getchannel('A'), wm))
        L.alpha_composite(rl)
    # 滚轮顶部的小高光（亮键时也有）
    whi = blank()
    ellipse(whi, 31.8, 20.4, 1.6, 2.4)
    soft(L, whi, (255, 236, 210), 0.30 if wheel_active else 0.18, 0.7, wm)

    # 中键按下：滚轮亮朱砂；箭头只在滚轮态出现
    if wheel:
        p = k / (n - 1)
        if wheel < 0:
            ay = 33.2 - 13.6 * p
        else:
            ay = 20.0 + 13.6 * p
        fade = [0.38, 0.78, 1.0, 0.8, 0.48][min(k, 4)]
        al = Image.new('RGBA', (NW, NH), (0, 0, 0, 0))
        ad = ImageDraw.Draw(al)
        gr = 2.75
        if wheel < 0:
            tri = [(32.0 - gr, ay + 2.1), (32.0 + gr, ay + 2.1), (32.0, ay - 2.4)]
        else:
            tri = [(32.0 - gr, ay - 2.1), (32.0 + gr, ay - 2.1), (32.0, ay + 2.4)]
        ad.polygon([(round(sc(x)), round(sc(y))) for x, y in tri], fill=ARROW)
        al.putalpha(al.getchannel('A').point(lambda v: int(v * fade)))
        L.alpha_composite(al)

    # 猫爪印：和猫的腮红/肉垫同一套暖粉
    paw = Image.new('RGBA', (NW, NH), (0, 0, 0, 0))
    pd = ImageDraw.Draw(paw)
    pc = ROSE[:3] + (226,)
    def pe(cx, cy, rx, ry):
        pd.ellipse((round(sc(cx - rx)), round(sc(cy - ry)), round(sc(cx + rx)), round(sc(cy + ry))), fill=pc)
    pe(32.0, 70.9, 4.5, 3.2)
    pe(25.7, 65.5, 1.65, 1.95)
    pe(30.15, 63.1, 1.65, 1.95)
    pe(33.85, 63.1, 1.65, 1.95)
    pe(38.3, 65.5, 1.65, 1.95)
    # 爪印只落在身体上
    paw.putalpha(ImageChops.multiply(paw.getchannel('A'), sil))
    L.alpha_composite(paw)

    # 缩放（按下回弹 / 空闲浮动），再缩到 64×96 并处理整体 alpha
    if abs(sy - 1.0) > 1e-5 or abs(dy) > 1e-5:
        cyN = 88.0 * SS
        e = 1.0 / sy
        f = cyN - cyN / sy - dy * SS / sy
        L = L.transform((NW, NH), Image.AFFINE, (1, 0, 0, 0, e, f), resample=Image.BICUBIC)
    arr = np.array(L)
    arr[arr[..., 3] == 0, :3] = OUTLINE[:3]
    out = Image.fromarray(arr, 'RGBA').resize((W, H), Image.LANCZOS)
    if alpha < 255:
        a = out.getchannel('A').point(lambda v: v * alpha // 255)
        out.putalpha(a)
    # 四周 4px 安全边：裁掉投影的尾巴，主体与线稿不受影响
    safe = Image.new('L', (W, H), 0)
    ImageDraw.Draw(safe).rectangle((4, 4, 59, 91), fill=255)
    out.putalpha(ImageChops.multiply(out.getchannel('A'), safe))
    return out


# —— 生成全部帧 ——
COUNTS = {100: 6, 101: 6, 102: 6, 103: 6, 104: 6, 105: 6, 106: 5, 107: 5}
FR = []
for st, n in COUNTS.items():
    for k in range(n):
        FR.append((st, build_frame(st, k, n)))
out = bytearray(b'SWAL' + struct.pack('<I', len(FR)))
for st, im in FR:
    out += struct.pack('<BHH', st, W, H) + im.tobytes()
open(os.path.join(HERE, 'mouse.bin'), 'wb').write(out)

# —— 预览 ——
scale = 2
COLS = 6
CELL_W = 140
CELL_H = 216
LEFT = 188
TOP = 44
FOOT = 184
sheet = Image.new('RGBA', (LEFT + COLS * CELL_W, TOP + 8 * CELL_H + FOOT), (241, 243, 239, 255))
sd = ImageDraw.Draw(sheet)
try:
    fnt = ImageFont.truetype('C:/Windows/Fonts/segoeui.ttf', 17)
    fnt2 = ImageFont.truetype('C:/Windows/Fonts/segoeui.ttf', 14)
except OSError:
    try:
        fnt = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf', 17)
        fnt2 = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf', 14)
    except OSError:
        fnt = fnt2 = ImageFont.load_default()
names = {100: '100  IDLE', 101: '101  LEFT', 102: '102  RIGHT', 103: '103  MIDDLE',
         104: '104  X1', 105: '105  X2', 106: '106  WHEEL UP', 107: '107  WHEEL DOWN'}
sd.text((16, 12), 'MEOW FOLLOW · MOUSE BODY', fill=(36, 48, 54, 255), font=fnt)
sd.text((16, 34), 'idle alpha 120 · active 255 · 64×96', fill=(104, 120, 122, 255), font=fnt2)
counts = {}
for st, im in FR:
    counts.setdefault(st, []).append(im)
row = 0
for st in (100, 101, 102, 103, 104, 105, 106, 107):
    y = TOP + row * CELL_H
    sd.line([(16, y - 6), (sheet.width - 16, y - 6)], fill=(219, 226, 220, 255), width=1)
    sd.text((16, y + 84), names[st], fill=(44, 62, 70, 255), font=fnt)
    sd.text((16, y + 108), f'{len(counts[st])} frames', fill=(116, 131, 132, 255), font=fnt2)
    if st == 100:
        sd.text((16, y + 128), 'loop · α120', fill=(116, 131, 132, 255), font=fnt2)
    for c, im in enumerate(counts[st]):
        big = im.resize((W * scale, H * scale), Image.LANCZOS)
        sheet.alpha_composite(big, (LEFT + c * CELL_W + 4, y + 4))
    row += 1
# 底部：1× 实际大小，在深色背景上（空闲半透明/按键亮键的对照）
dark_y = TOP + 8 * CELL_H + 24
sd.text((16, dark_y - 26), '1× on dark background', fill=(44, 62, 70, 255), font=fnt2)
sd.rounded_rectangle((16, dark_y, sheet.width - 16, dark_y + 140), radius=6, fill=(30, 46, 62, 255))
reps = [(100, 0), (101, 5), (102, 5), (103, 5), (104, 5), (105, 5), (106, 2), (107, 2)]
for i, (st, fi) in enumerate(reps):
    im = counts[st][fi]
    sheet.alpha_composite(im, (32 + i * 84, dark_y + 11))
    sd.text((32 + i * 84, dark_y + 112), str(st), fill=(190, 212, 215, 255), font=fnt2)
sheet.convert('RGB').save(os.path.join(HERE, 'mouse_preview.png'))
print('mouse frames', len(FR), '| mouse.bin', len(out), 'bytes | states', ' '.join(f'{k}:{len(v)}' for k, v in counts.items()))
