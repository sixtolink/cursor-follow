"""ani.py · Windows 动画指针（.ani）写入器 —— 已验证系统可加载（LoadCursorFromFile 16/16）。
用法：write_ani(path, frames, hx, hy, rate)
  frames: PIL.Image RGBA 列表（方形，内部缩放为 32/48/64 三档 BMP 帧）
  hx, hy: 热点（以 frames[0] 的坐标为准，按比例映射到各档）
  rate:   每帧 1/60 秒数（3 = 20fps，4 = 15fps，6 = 10fps）
格式要点（踩过坑）：RIFF form 必须是 4 字节 'ACON'；帧必须是 BMP(DIB) 而不是 PNG；帧要放在 LIST 'fram' 里，
每个帧块 ID 是 'icon'；anih 的 JifRate 给默认帧率。"""
import struct
import numpy as np
from PIL import Image

SIZES = [32, 48, 64]

def _dib(im):
    arr = np.array(im.convert('RGBA')); h, w = arr.shape[:2]
    bgra = np.zeros((h, w, 4), dtype=np.uint8); bgra[..., 0] = arr[..., 2]; bgra[..., 1] = arr[..., 1]; bgra[..., 2] = arr[..., 0]; bgra[..., 3] = arr[..., 3]
    xor = bgra[::-1].tobytes(); rowbytes = ((w + 31) // 32) * 4
    bits = (arr[::-1, :, 3] == 0).astype(np.uint8); packed = np.zeros((h, rowbytes), dtype=np.uint8)
    for y in range(h):
        pk = np.packbits(bits[y], bitorder='big'); packed[y, :min(len(pk), rowbytes)] = pk[:rowbytes]
    andb = packed.tobytes()
    return struct.pack('<IiiHHIIiiII', 40, w, h * 2, 1, 32, 0, len(xor) + len(andb), 0, 0, 0, 0) + xor + andb

def _container(images, hx, hy, S):
    hdr = struct.pack('<HHH', 0, 1, len(SIZES)); entries = b''; data = b''; off = 6 + 16 * len(SIZES)
    for z in SIZES:
        blob = _dib(images[z]); ex = min(z - 1, int(round(hx * z / S))); ey = min(z - 1, int(round(hy * z / S)))
        entries += struct.pack('<BBBBHHII', z, z, 0, 0, ex, ey, len(blob), off); data += blob; off += len(blob)
    return hdr + entries + data

def write_ani(path, frames, hx, hy, rate=3):
    S = frames[0].size[0]
    fb = [_container({z: L.resize((z, z), Image.LANCZOS) for z in SIZES}, hx, hy, S) for L in frames]
    n = len(fb)
    def chunk(cid, pl): return cid + struct.pack('<I', len(pl)) + pl + (b'\x00' if len(pl) % 2 else b'')
    anih = struct.pack('<IIIIIIIII', 36, n, n, 0, 0, 32, 1, rate, 1)
    body = b'ACON' + chunk(b'anih', anih) + chunk(b'LIST', b'fram' + b''.join(chunk(b'icon', f) for f in fb))
    open(path, 'wb').write(b'RIFF' + struct.pack('<I', len(body)) + body)
