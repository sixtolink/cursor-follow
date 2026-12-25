"""Validate the shipped Windows cursors without installing them: python test_skin.py."""
from pathlib import Path
import struct
import unittest

ROOT = Path(__file__).resolve().parent
# Hotspots in 64px design space. All frames must keep the same click point.
POINTS = {
    **dict.fromkeys("arrow help appstarting pin person".split(), (4, 4)),
    **dict.fromkeys("wait crosshair ibeam nolo sizeall sizenesw sizens sizenwse sizewe".split(), (32, 32)),
    "hand": (24, 4), "handwriting": (5, 58), "uparrow": (32, 4),
}


def chunks(data):
    offset = 0
    while offset < len(data):
        tag, length = struct.unpack_from("<4sI", data, offset)
        offset += 8
        if offset + length > len(data):
            raise ValueError(f"truncated {tag!r}")
        yield tag, data[offset:offset + length]
        offset += length + length % 2


class SkinTest(unittest.TestCase):
    def test_animation(self):
        for role, hotspot in POINTS.items():
            with self.subTest(role=role):
                data = (ROOT / f"{role}.ani").read_bytes()
                self.assertEqual(struct.unpack_from("<4sI4s", data), (b"RIFF", len(data) - 8, b"ACON"))
                riff = dict(chunks(data[12:]))
                head = struct.unpack("<9I", riff[b"anih"])
                self.assertEqual(riff[b"LIST"][:4], b"fram")
                frames = list(chunks(riff[b"LIST"][4:]))
                self.assertEqual(head[1:3], (len(frames), len(frames)))
                self.assertGreater(head[7], 0)
                self.assertGreaterEqual(len(set(frames)), 4)
                for tag, frame in frames:
                    self.assertEqual(tag, b"icon")
                    self.assertEqual(struct.unpack_from("<HHH", frame), (0, 2, 3))  # CUR, not ICO
                    for i, side in enumerate((32, 48, 64)):
                        w, h, x, y, size, off = struct.unpack_from("<BB2xHHII", frame, 6 + i * 16)
                        self.assertEqual((w, h), (side, side))
                        self.assertEqual((x, y), tuple(round(p * side / 64) for p in hotspot))
                        stride = ((w + 31) // 32) * 4
                        self.assertEqual(size, 40 + h * (w * 4 + stride))
                        self.assertEqual(struct.unpack_from("<IiiHH", frame, off), (40, w, h * 2, 1, 32))
                        alpha = frame[off + 43:off + 40 + 4 * w * h:4]
                        self.assertGreater(alpha[(h - 1 - y) * w + x], 90)
                        self.assertIn(0, alpha)
                        mask = frame[off + 40 + 4 * w * h:off + size]
                        expected = bytearray(stride * h)
                        for pos, a in enumerate(alpha):
                            if not a:
                                row, col = divmod(pos, w)
                                expected[row * stride + col // 8] |= 128 >> (col % 8)
                        self.assertEqual(mask, expected)


if __name__ == "__main__":
    unittest.main()
