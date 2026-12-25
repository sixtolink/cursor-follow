"""ani.py · Windows 动画指针（.ani）写入器。
用法：write_ani(path, frames, hx, hy, rate)
  frames: PIL.Image RGBA 列表（方形，内部缩放为 32/48/64 三档 BMP 帧）
  hx, hy: 热点（以 frames[0] 的坐标为准，按比例映射到各档）
  rate:   每帧 1/60 秒数（3 = 20fps，4 = 15fps，6 = 10fps）
格式要点（踩过坑）：RIFF form 必须是 4 字节 'ACON'；帧必须是 BMP(DIB) 而不是 PNG；帧要放在 LIST 'fram' 里，
每个帧块 ID 是 'icon'；anih 的 JifRate 给默认帧率。"""
import struct
from PIL import Image

SIZES = [32, 48, 64]


def _dib(im):
    w, h = im.size
    # Bottom-up DIB + monochrome, MSB-first AND mask. DIB rows align to DWORDs.
    rgba = im.convert("RGBA").transpose(Image.Transpose.FLIP_TOP_BOTTOM)
    xor = rgba.tobytes("raw", "BGRA")
    stride = ((w + 31) // 32) * 4
    mask = rgba.getchannel("A").point(lambda a: 255 if not a else 0, "1")
    andb = mask.tobytes("raw", "1", stride)
    header = struct.pack("<IiiHHIIiiII", 40, w, h * 2, 1, 32, 0, len(xor) + len(andb), 0, 0, 0, 0)
    return header + xor + andb


def _container(images, hx, hy, S):
    # CUR (2), not ICO (1): the WORDs in each entry are x/y hotspots.
    hdr = struct.pack("<HHH", 0, 2, len(SIZES))
    entries = data = b""
    for z in SIZES:
        blob = _dib(images[z])
        ex, ey = (min(z - 1, round(p * z / S)) for p in (hx, hy))
        off = 6 + 16 * len(SIZES) + len(data)
        entries += struct.pack("<BBBBHHII", z, z, 0, 0, ex, ey, len(blob), off)
        data += blob
    return hdr + entries + data


def write_ani(path, frames, hx, hy, rate=3):
    def chunk(cid, pl):
        return cid + struct.pack("<I", len(pl)) + pl + (b"\x00" if len(pl) % 2 else b"")

    S = frames[0].size[0]
    fb = [_container({z: im.resize((z, z), Image.Resampling.LANCZOS) for z in SIZES}, hx, hy, S)
          for im in frames]
    n = len(fb)
    anih = struct.pack('<IIIIIIIII', 36, n, n, 0, 0, 32, 1, rate, 1)
    body = b'ACON' + chunk(b'anih', anih) + chunk(b'LIST', b'fram' + b''.join(chunk(b'icon', f) for f in fb))
    with open(path, "wb") as output:
        output.write(b"RIFF" + struct.pack("<I", len(body)) + body)
