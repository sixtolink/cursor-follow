//! 覆盖层的纯逻辑部分：按键挂件精灵（SWAL）解析、把猫帧合成为预乘 BGRA 并叠加尾坠、尾坠摆动、挂件状态。
//! 从 main.rs 拆出（docs/架构/平台抽象层.md §8 任务 4），数学未改；输出喂给 platform::Desktop::present。
//! 仅尾巴上的可选按键指示器仍使用 SWAL。猫和托盘头像均为运行时矢量绘制。
use crate::{cat, rig};

pub const SPR: usize = 128;
static MOUSE: &[u8] = include_bytes!("../sprites/mouse.bin");

pub struct Pad {
    pub data: Vec<&'static [u8]>,
    pub groups: [std::ops::Range<usize>; 8],
    pub w: usize,
    pub h: usize,
}

impl Pad {
    pub fn load() -> Self {
        assert_eq!(&MOUSE[..4], b"SWAL");
        let n = u32::from_le_bytes(MOUSE[4..8].try_into().unwrap()) as usize;
        let mut data = Vec::with_capacity(n);
        let mut groups = std::array::from_fn(|_| 0..0);
        let w = u16::from_le_bytes([MOUSE[9], MOUSE[10]]) as usize;
        let h = u16::from_le_bytes([MOUSE[11], MOUSE[12]]) as usize;
        let mut p = 8;
        for i in 0..n {
            let group = &mut groups[(MOUSE[p] - 100) as usize];
            if group.end == 0 { group.start = i; }
            assert!(group.end == 0 || group.end == i);
            group.end = i+1;
            p += 5;
            let end = p + w*h*4;
            data.push(&MOUSE[p..end]);
            p = end;
        }
        assert_eq!(p, MOUSE.len());
        assert!(groups.iter().all(|g| !g.is_empty()));
        Self { data, groups, w, h }
    }
}

/// 覆盖层布局：额外留出尾坠摆动空间，图层原点不等于猫精灵原点（与原 Layer::new 的 margin = (size + 2) / 3 一致）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout { pub size: usize, pub margin: usize, pub extent: usize }

impl Layout {
    pub fn new(size_px: i32) -> Self {
        let margin = ((size_px + 2) / 3).max(0) as usize;
        let size = size_px.max(1) as usize;
        let extent = size + 2 * margin;
        Self { size, margin, extent }
    }

    /// 一帧缓冲的字节数（预乘 BGRA，stride = extent * 4）。
    pub fn buffer_len(&self) -> usize { self.extent * self.extent * 4 }
}

/// 矢量画布直接绘制到目标尺寸，转为合成需要的预乘 BGRA，并叠加尾坠挂件。
pub fn blit(out: &mut [u8], layout: Layout, frame: &[u8], s: &rig::Skeleton,
            mouse: Option<(&[u8], f32)>, mouse_w: usize, mouse_h: usize) {
    let w = layout.size;
    let margin = layout.margin;
    let stride = w + 2 * margin;
    assert!(out.len() >= stride * stride * 4);
    let scale = SPR as f32 / w as f32;
    let out = &mut out[..stride * stride * 4];
    out.fill(0);
    for (row, source) in frame.chunks_exact(w*4).enumerate() {
        let start = ((row + margin) * stride + margin) * 4;
        let dest = &mut out[start..start+w*4];
        for (pixel, rgba) in dest.chunks_exact_mut(4).zip(source.chunks_exact(4)) {
            let a = rgba[3] as u16;
            for c in 0..3 { pixel[c] = ((rgba[2-c] as u16*a+127)/255) as u8; }
            pixel[3] = rgba[3];
        }
    }
    if let Some((mf, swing)) = mouse {
        let ms = 0.36 / scale;
        let mw = mouse_w as f32 * ms; let mh = mouse_h as f32 * ms;
        let tip = s.tail[8];
        let hx = margin as f32 + tip.x/scale;
        let hy = margin as f32 + tip.y/scale;
        let (sin, cos) = swing.to_radians().sin_cos();
        // 鼠标顶点中心 = (hx, hy)；鼠标局部坐标：u ∈ [0,mw), v ∈ [0,mh)，顶点在 (mw/2, 0)
        let radius = mw.hypot(mh).ceil() as i32;
        for ly in (hy as i32 - radius).max(0)..(hy as i32 + radius).min(stride as i32) {
            for lx in (hx as i32 - radius).max(0)..(hx as i32 + radius).min(stride as i32) {
                let dx = lx as f32 + 0.5 - hx;
                let dy = ly as f32 + 0.5 - hy;
                let u = dx * cos + dy * sin + mw / 2.0;
                let v = -dx * sin + dy * cos;
                if u < -0.5 || v < -0.5 || u >= mw + 0.5 || v >= mh + 0.5 { continue; }
                // 迷你尺寸下挂件宽度只有约 12px；按覆盖面积采样，减少摆动时的闪边。
                let mut bgra = [0f32; 4];
                let n = (1.0 / ms).ceil().clamp(2., 5.) as i32;
                for j in 0..n {
                    for i in 0..n {
                        let off = |k| (k as f32 + 0.5) / n as f32 - 0.5;
                        let sx = (u + off(i)*cos + off(j)*sin) / ms;
                        let sy = (v - off(i)*sin + off(j)*cos) / ms;
                        if sx < 0. || sy < 0. || sx >= mouse_w as f32 || sy >= mouse_h as f32 { continue; }
                        let mi = (sy as usize * mouse_w + sx as usize) * 4;
                        let alpha = mf[mi + 3] as f32 / (n*n) as f32;
                        for c in 0..3 { bgra[c] += mf[mi + 2 - c] as f32 * (alpha / 255.); }
                        bgra[3] += alpha;
                    }
                }
                let o = (ly as usize * stride + lx as usize) * 4;
                if bgra[3] == 0. { continue; }
                let behind = cat::occluded(s, (lx as f32+0.5-margin as f32)*scale,
                                              (ly as f32+0.5-margin as f32)*scale, tip.z);
                let uncovered = 1. - out[o+3] as f32 / 255.;
                for c in 0..4 {
                    let dst = out[o+c] as f32;
                    let value = if behind {
                        dst + bgra[c] * uncovered
                    } else {
                        bgra[c] + dst * (1. - bgra[3]/255.)
                    };
                    out[o+c] = (value + 0.5) as u8;
                }
            }
        }
    }
}

#[derive(Default)]
pub struct Pendant {
    last: Option<(i64, f32)>,
    swing: f32,
}

impl Pendant {
    pub fn angle(&mut self, t: i64, x: f32) -> f32 {
        if let Some((time, last)) = self.last.replace((t,x)) {
            let dt = (t-time).clamp(1,100) as f32;
            self.swing = (self.swing*(-dt/74.).exp() + (last-x).clamp(-8.,8.)*0.8).clamp(-17.,17.);
        }
        self.swing
    }
}

pub fn pad_state(buttons: u32, wheel: i32) -> u8 {
    if wheel > 0 { 106 } else if wheel < 0 { 107 }
    else if buttons == 0 { 100 } else { 101 + buttons.trailing_zeros() as u8 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas;

    #[test]
    fn indicator_groups_buttons_and_wheel_are_intact() {
        let pad = Pad::load();
        assert_eq!(pad_state(0, 0), 100);
        for i in 0..5 { assert_eq!(pad_state(1 << i, 0), 101 + i); }
        assert_eq!(pad_state(1, 120), 106);
        assert_eq!(pad_state(1, -120), 107);
        assert!(pad.data.iter().all(|p| p.len() == pad.w*pad.h*4));
    }

    #[test]
    fn layout_keeps_a_margin_for_the_pendant() {
        let l = Layout::new(96);
        assert_eq!((l.size, l.margin, l.extent), (96, 32, 160));
        assert_eq!(l.buffer_len(), 160 * 160 * 4);
        assert_eq!(Layout::new(64).extent, 64 + 2 * 22);
    }

    #[test]
    fn projected_tail_cannot_cover_face_from_behind() {
        let pad = Pad::load();
        let mut s = rig::Rig::default().sample(0, 8, 0., -std::f32::consts::FRAC_PI_2);
        assert!(s.tail[8].z < s.head.z);
        // 俯视时朝下走的尾尖在头顶上方。固定一个真正与脸重合的位置，
        // 分别把挂件放在头部两侧，校验深度而非要求它也被自己的尾巴挡住。
        s.tail[8] = rig::Joint { x:s.head.x, y:s.head.y-14., z:s.head.z-48. };
        for size in [64,96,128,224] {
            let layout = Layout::new(size);
            let mut buffer = vec![0u8; layout.buffer_len()];
            let mut c = canvas::Canvas::new(size as usize);
            let frame = cat::draw(&mut c, &s, 8, 0., cat::coat(0));
            blit(&mut buffer, layout, frame, &s, None, pad.w, pad.h);
            let a = buffer.clone();
            blit(&mut buffer, layout, frame, &s, Some((pad.data[0], 5.)), pad.w, pad.h);
            assert!(buffer.chunks_exact(4).all(|p| p[..3].iter().all(|&v| v <= p[3])));
            let unchanged = |b: &[u8]| a.chunks_exact(4).zip(b.chunks_exact(4)).all(|(p,q)| p[3] < 255 || p == q);
            assert!(unchanged(&buffer));
            let mut front = s;
            front.tail[8].z = s.head.z + 48.;
            blit(&mut buffer, layout, frame, &front, Some((pad.data[0], 5.)), pad.w, pad.h);
            assert!(!unchanged(&buffer));
        }
    }
}
