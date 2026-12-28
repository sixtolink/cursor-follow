//! 128×128 逻辑坐标。图元覆盖子像素，合成整张剪影后再描边、降采样。

pub struct Canvas {
    size: usize,
    scale: f64,
    stride: usize,
    radius: usize,
    disk: Vec<usize>,
    samples: Vec<u32>,
    mask: Vec<u8>,
    rgba: Vec<u8>,
    crossings: Vec<usize>,
}

// 子像素高字节是覆盖计数，黑色也占一个样本。
fn opaque(color: u32) -> u32 {
    0x01000000 | (color & 0xffffff)
}

impl Canvas {
    pub fn new(size: usize) -> Self {
        // 小图保留细线，大图限制超采样缓冲和每帧的工作量。
        let ss = if size <= 128 { 4 } else { 3 };
        let scale = (size * ss) as f64 / 128.;
        let radius = (1.9 * scale).round() as usize;
        // 视口外仍留一圈样本，恰好移出视口的图元也能正确描边。
        let stride = size * ss + 2 * radius;
        let disk = (0..=radius).map(|dy| {
            ((radius * radius - dy * dy) as f64).sqrt().round() as usize
        }).collect();
        Self {
            size, scale, stride, radius, disk,
            samples: vec![0; stride * stride],
            mask: vec![0; stride * stride],
            rgba: vec![0; size * size * 4],
            crossings: Vec::with_capacity(16),
        }
    }

    pub fn clear(&mut self) {
        self.samples.fill(0);
    }

    // 按样本中心取半开区间；浮点转 usize 饱和到 0 或上限，再裁到画布。
    fn bound(&self, pos: f64) -> usize {
        ((pos * self.scale + self.radius as f64 - 0.5).ceil() as usize).min(self.stride)
    }

    fn center(&self, row: usize) -> f64 {
        (row as f64 + 0.5 - self.radius as f64) / self.scale
    }

    pub fn polygon(&mut self, pts: &[(f32, f32)], color: u32) {
        if pts.len() < 3 { return; }
        let (mut top, mut bottom) = (self.stride, 0);
        for &(x, y) in pts {
            if !x.is_finite() || !y.is_finite() { return; }
            let row = self.bound(y as f64);
            top = top.min(row);
            bottom = bottom.max(row);
        }
        for row in top..bottom {
            let y = self.center(row);
            self.crossings.clear();
            let (mut x0, mut y0) = pts[pts.len() - 1];
            for &(x1, y1) in pts {
                // 上含下不含，共顶点的边不重复计数。奇偶配对支持凹多边形。
                if (y0 as f64 > y) != (y1 as f64 > y) {
                    let t = (y - y0 as f64) / (y1 as f64 - y0 as f64);
                    let x = x0 as f64 + t * (x1 as f64 - x0 as f64);
                    self.crossings.push(self.bound(x));
                }
                (x0, y0) = (x1, y1);
            }
            self.crossings.sort_unstable();
            let base = row * self.stride;
            for span in self.crossings.chunks_exact(2) {
                self.samples[base + span[0]..base + span[1]].fill(opaque(color));
            }
        }
    }

    pub fn ellipse(&mut self, x: f32, y: f32, rx: f32, ry: f32, color: u32) {
        if ![x, y, rx, ry].iter().all(|v| v.is_finite()) || rx <= 0. || ry <= 0. { return; }
        let (x, y, rx, ry) = (x as f64, y as f64, rx as f64, ry as f64);
        for row in self.bound(y - ry)..self.bound(y + ry) {
            let t = (self.center(row) - y) / ry;
            let dx = rx * (1. - t * t).max(0.).sqrt();
            let left = self.bound(x - dx);
            let right = self.bound(x + dx);
            let base = row * self.stride;
            self.samples[base + left..base + right].fill(opaque(color));
        }
    }

    pub fn line(&mut self, pts: &[(f32, f32)], width: f32, color: u32) {
        if !width.is_finite() || width <= 0. || pts.iter().any(|p| !p.0.is_finite() || !p.1.is_finite()) {
            return;
        }
        // 线段用矩形，顶点处同色圆盘补齐圆头和圆连接。
        let r = width * 0.5;
        for &(x, y) in pts {
            self.ellipse(x, y, r, r, color);
        }
        for pair in pts.windows(2) {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            let (dx, dy) = (x1 as f64 - x0 as f64, y1 as f64 - y0 as f64);
            let len = (dx * dx + dy * dy).sqrt();
            if len == 0. { continue; }
            let (nx, ny) = (-(dy / len) as f32 * r, (dx / len) as f32 * r);
            self.polygon(&[(x0 + nx, y0 + ny), (x1 + nx, y1 + ny),
                           (x1 - nx, y1 - ny), (x0 - nx, y0 - ny)], color);
        }
    }

    // 只遍历局部包围盒，让有深度的曲面沿用整只猫的超采样与外描边。
    pub fn shade(&mut self, min: (f32,f32), max: (f32,f32),
                 pixel: impl Fn(f32, f32, Option<u32>) -> Option<u32>) {
        let cols = self.bound(min.0 as f64)..self.bound(max.0 as f64);
        for row in self.bound(min.1 as f64)..self.bound(max.1 as f64) {
            let y = self.center(row) as f32;
            for col in cols.clone() {
                let i = row*self.stride + col;
                let under = self.samples[i];
                if let Some(color) = pixel(self.center(col) as f32, y, (under != 0).then_some(under & 0xffffff)) {
                    self.samples[i] = opaque(color);
                }
            }
        }
    }

    fn silhouette(&mut self) {
        let w = self.stride;
        self.mask.fill(0);
        // 每段连续的实心样本只扩张一次；不把描边写回样本，避免重复 finish 加粗。
        for (y, row) in self.samples.chunks_exact(w).enumerate() {
            let mut x = 0;
            while x < w {
                if row[x] == 0 {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < w && row[x] != 0 { x += 1; }
                for yy in y.saturating_sub(self.radius)..(y + self.radius + 1).min(w) {
                    let dx = self.disk[y.abs_diff(yy)];
                    let left = start.saturating_sub(dx);
                    let right = (x + dx).min(w);
                    self.mask[yy * w + left..yy * w + right].fill(1);
                }
            }
        }
    }

    /// 输出直通 RGBA：仅对覆盖的样本平均颜色，覆盖率单独写入 alpha。
    pub fn finish(&mut self, outline: u32) -> &[u8] {
        if self.size == 0 { return &self.rgba; }
        self.silhouette();
        let outline = opaque(outline);
        let ss = (self.stride - self.radius * 2) / self.size;
        for (y, row) in self.rgba.chunks_exact_mut(self.size * 4).enumerate() {
            let base = (y * ss + self.radius) * self.stride + self.radius;
            for (x, dst) in row.chunks_exact_mut(4).enumerate() {
                let (mut r, mut g, mut b, mut n) = (0, 0, 0, 0);
                for j in 0..ss {
                    let start = base + x * ss + j * self.stride;
                    for i in start..start + ss {
                        let c = self.samples[i];
                        let c = if c == 0 { self.mask[i] as u32 * outline } else { c };
                        r += (c >> 16) & 255;
                        g += (c >> 8) & 255;
                        b += c & 255;
                        n += c >> 24;
                    }
                }
                if n == 0 {
                    dst.fill(0);
                } else {
                    let avg = |channel: u32| ((channel + n / 2) / n) as u8;
                    let total = (ss * ss) as u32;
                    let alpha = ((255 * n + total / 2) / total) as u8;
                    dst.copy_from_slice(&[avg(r), avg(g), avg(b), alpha]);
                }
            }
        }
        &self.rgba
    }
}

#[cfg(test)]
mod tests {
    use super::Canvas;

    fn pixel(rgba: &[u8], size: usize, x: usize, y: usize) -> &[u8] {
        let i = (y * size + x) * 4;
        &rgba[i..i + 4]
    }

    #[test]
    fn scaled_straight_rgba_and_reuse() {
        for size in [64, 96, 128, 224] {
            let mut canvas = Canvas::new(size);
            let initial = canvas.finish(0);
            assert_eq!(initial.len(), size * size * 4);
            assert!(initial.iter().all(|&v| v == 0));
            let addr = initial.as_ptr();
            canvas.ellipse(64., 64., 32., 24., 0);
            let data = canvas.finish(0x4385ce);
            assert_eq!(pixel(data, size, size / 2, size / 2), &[0, 0, 0, 255]);
            assert_eq!(pixel(data, size, 0, 0), &[0; 4]);
            // 半透明处不能预乘，否则贴到窗口时会出现一圈暗边。
            assert!(data.chunks_exact(4).any(|p| {
                (1..255).contains(&p[3]) && p[..3] == [0x43, 0x85, 0xce]
            }));
            let left = (0..size).find(|&x| pixel(data, size, x, size / 2)[3] > 127).unwrap();
            assert!((left as f32 - 30.1 * size as f32 / 128.).abs() <= 0.6);
            canvas.clear();
            let empty = canvas.finish(0xffffff);
            assert_eq!(empty.as_ptr(), addr);
            assert!(empty.iter().all(|&v| v == 0));
        }
    }

    #[test]
    fn outline_only_surrounds_the_union() {
        let mut canvas = Canvas::new(128);
        canvas.polygon(&[(30., 40.), (74., 40.), (74., 80.), (30., 80.)], 0xff0000);
        canvas.ellipse(73.5, 60., 20., 15., 0x0000ff);
        let data = canvas.finish(0);
        let at = |x| pixel(data, 128, x, 60);
        assert_eq!(at(27), &[0; 4]);
        assert_eq!(at(28), &[0, 0, 0, 255]);
        assert_eq!(at(30), &[255, 0, 0, 255]);
        assert_eq!(at(74), &[0, 0, 255, 255]);
        assert!(at(53)[0] > 0 && at(53)[2] > 0);
        for x in 30..93 {
            assert_eq!(at(x)[3], 255);
            assert!(at(x)[0] as u16 + at(x)[2] as u16 >= 255);
        }
        // finish 不把描边写回图元层。
        let again = canvas.finish(0xabcdef);
        assert_eq!(pixel(again, 128, 27, 60), &[0; 4]);
        assert_eq!(pixel(again, 128, 28, 60), &[0xab, 0xcd, 0xef, 255]);
    }

    #[test]
    fn concavity_and_clipping() {
        let mut canvas = Canvas::new(128);
        canvas.polygon(&[(-10., -5.), (132., -5.), (132., 87.), (91., 87.),
                         (91., 30.), (34., 30.), (34., 87.), (-10., 87.)], 0x123456);
        canvas.ellipse(120., 124., 21., 20., 0);
        let data = canvas.finish(0x888888);
        for (x, y) in [(0, 0), (64, 6), (0, 79), (127, 79)] {
            assert_eq!(pixel(data, 128, x, y), &[0x12, 0x34, 0x56, 255]);
        }
        assert_eq!(pixel(data, 128, 64, 79), &[0; 4]);
        assert_eq!(pixel(data, 128, 127, 127), &[0, 0, 0, 255]);
    }

    #[test]
    fn round_caps_and_joins() {
        let mut canvas = Canvas::new(128);
        canvas.line(&[(-4., 40.), (70., 40.), (70., 40.), (70., 90.)], 16., 0xffffff);
        let data = canvas.finish(0);
        for (x, y) in [(0, 40), (75, 35), (70, 97)] {
            assert_eq!(pixel(data, 128, x, y), &[255; 4]);
        }
        for (x, y) in [(77, 32), (77, 97)] {
            assert_ne!(pixel(data, 128, x, y), &[255; 4]);
        }
    }

    #[test]
    fn invalid_or_extreme_coordinates_are_safe() {
        let mut canvas = Canvas::new(64);
        canvas.ellipse(64., 64., -1., 20., 5);
        canvas.ellipse(32., 32., f32::INFINITY, 20., 5);
        canvas.polygon(&[(0., 0.), (f32::NAN, 0.), (64., 64.)], 0);
        canvas.line(&[], 2., 0);
        canvas.line(&[(40., 30.), (50., 60.)], 0., 0);
        canvas.line(&[(1e30, 0.), (1e30, 128.)], 8., 0);
        assert!(canvas.finish(0).iter().all(|&v| v == 0));
        canvas.line(&[(-f32::MAX, 64.), (f32::MAX, 64.)], 4., 0);
        let data = canvas.finish(0);
        for x in 0..64 {
            assert_eq!(pixel(data, 64, x, 32), &[0, 0, 0, 255]);
        }
    }
}
