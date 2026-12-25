//! 托盘头像的裁切 + 双线性缩放，三平台共用。输入是 128×128 直通 RGBA（canvas::finish 的输出），
//! 裁头脸框 (11,12,74,74) 后缩到 n×n。数学与 main.rs 原 make_icon 相同，Windows 的输出逐字节不变。

/// 头脸框在 128 精灵里的左上角与边长。
const FACE: (f32, f32, f32) = (11.0, 12.0, 74.0);

/// 双线性缩放后的直通 RGBA（浮点，0..255），自顶向下 n×n。
pub fn crop(frame: &[u8], frame_w: usize, n: usize) -> Vec<[f32; 4]> {
    let spr = frame_w;
    let (cx0, cy0, cw) = FACE;
    let px = |xx: usize, yy: usize, c: usize| frame[(yy * spr + xx) * 4 + c] as f32;
    let mut out = Vec::with_capacity(n * n);
    for y in 0..n {
        for x in 0..n {
            let sx = cx0 + (x as f32 + 0.5) / n as f32 * cw;
            let sy = cy0 + (y as f32 + 0.5) / n as f32 * cw;
            let x0 = (sx.floor() as usize).min(spr - 2);
            let y0 = (sy.floor() as usize).min(spr - 2);
            let fx = sx - x0 as f32;
            let fy = sy - y0 as f32;
            let mut rgba = [0f32; 4];
            for (xx, yy, wg) in [(x0, y0, (1.0 - fx) * (1.0 - fy)), (x0 + 1, y0, fx * (1.0 - fy)),
                                 (x0, y0 + 1, (1.0 - fx) * fy), (x0 + 1, y0 + 1, fx * fy)] {
                for c in 0..4 { rgba[c] += px(xx, yy, c) * wg; }
            }
            out.push(rgba);
        }
    }
    out
}

/// 预乘 BGRA8（Windows 图标、X11 32 位窗口的字节序）。公式与原 make_icon 相同：先乘后除、截断。
pub fn premultiplied_bgra(rgba: &[[f32; 4]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len() * 4);
    for p in rgba {
        for c in 0..3 { out.push((p[2 - c] * p[3] / 255.0) as u8); }
        out.push(p[3] as u8);
    }
    out
}

/// 直通 RGBA8（alpha 不预乘）。
pub fn straight_rgba(rgba: &[[f32; 4]]) -> Vec<u8> {
    rgba.iter().flat_map(|p| p.iter().map(|&v| v as u8)).collect()
}

/// ksni / StatusNotifierItem 的 ARGB32：每像素 A, R, G, B 字节，alpha 不预乘。
pub fn argb32(rgba: &[[f32; 4]]) -> Vec<u8> {
    rgba.iter().flat_map(|p| [p[3] as u8, p[0] as u8, p[1] as u8, p[2] as u8]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_frame_scales_to_the_same_color_premultiplied() {
        let frame = vec![10u8, 20, 30, 255].repeat(128 * 128);
        for n in [16, 20, 32, 36] {
            let rgba = crop(&frame, 128, n);
            assert_eq!(rgba.len(), n * n);
            let bgra = premultiplied_bgra(&rgba);
            // 双线性权重之和为 1，浮点误差最多差 1。
            assert!(bgra.chunks_exact(4).all(|p| (p[0] as i32 - 30).abs() <= 1 && (p[1] as i32 - 20).abs() <= 1 && (p[2] as i32 - 10).abs() <= 1 && p[3] >= 254));
            assert!(straight_rgba(&rgba).chunks_exact(4).all(|p| (p[0] as i32 - 10).abs() <= 1 && (p[1] as i32 - 20).abs() <= 1 && (p[2] as i32 - 30).abs() <= 1 && p[3] >= 254));
            assert!(argb32(&rgba).chunks_exact(4).all(|p| p[0] >= 254 && (p[1] as i32 - 10).abs() <= 1 && (p[2] as i32 - 20).abs() <= 1 && (p[3] as i32 - 30).abs() <= 1));
        }
    }

    #[test]
    fn crop_samples_the_face_box_not_the_whole_sprite() {
        // 缩到 1×1 时采样点正好是头脸框中心 (48,49)：放在那里的一格能取到，放在框外的取不到。
        let single = |x: usize, y: usize| {
            let mut frame = vec![0u8; 128 * 128 * 4];
            frame[((y * 128 + x) * 4)..((y * 128 + x) * 4 + 4)].copy_from_slice(&[255, 0, 0, 255]);
            crop(&frame, 128, 1)[0]
        };
        assert_eq!(single(48, 49), [255.0, 0.0, 0.0, 255.0]);
        assert_eq!(single(5, 5)[3], 0.0);
        assert_eq!(single(48, 48)[3], 0.0);
    }
}