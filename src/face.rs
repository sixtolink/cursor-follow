//! 局部坐标的猫脸。皮毛按纬线贴在头部轮廓上，五官和耳朵共用同一个转角。
use crate::canvas::Canvas;
use crate::cat::{Coat, LI_HUA, MAINE_COON};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

type Pt = (f32, f32);

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let channel = |s: u32| {
        let x = ((a >> s) & 255) as f32;
        let y = ((b >> s) & 255) as f32;
        ((x + t * (y - x)) as u32) << s
    };
    channel(16) | channel(8) | channel(0)
}

// 环形折线切角：每个控制点在相邻边各留一段，平滑耳尖、颊底和花色边缘。
fn rounded(c: &mut Canvas, pts: &[Pt], color: u32) {
    let mut out = [(0., 0.); 4 * PROFILE.len()];
    let mut prev = pts[pts.len()-1];
    for (i, &(x,y)) in pts.iter().enumerate() {
        out[2*i] = (0.74*prev.0 + 0.26*x, 0.74*prev.1 + 0.26*y);
        out[2*i+1] = (0.26*prev.0 + 0.74*x, 0.26*prev.1 + 0.74*y);
        prev = (x,y);
    }
    c.polygon(&out[..2*pts.len()], color);
}

// 子画笔只改坐标，不栅格化中间层。眼睛即使在翻滚时也随头旋转。
struct Pen<'a> {
    c: &'a mut Canvas,
    origin: Pt,
    x: Pt,
    y: Pt,
}

impl Pen<'_> {
    fn point(&self, (x, y): Pt) -> Pt {
        (self.origin.0 + x * self.x.0 + y * self.y.0, self.origin.1 + x * self.x.1 + y * self.y.1)
    }

    fn local(&mut self, x: f32, y: f32, sx: f32, sy: f32, angle: f32) -> Pen<'_> {
        let (s, c) = angle.sin_cos();
        let axis = |u, v| (self.x.0 * u + self.y.0 * v, self.x.1 * u + self.y.1 * v);
        Pen {
            origin: self.point((x, y)),
            x: axis(sx * c, sx * s),
            y: axis(-sy * s, sy * c),
            c: self.c,
        }
    }

    fn poly<const N: usize>(&mut self, color: u32, pts: [Pt; N]) {
        rounded(self.c, &pts.map(|p| self.point(p)), color);
    }

    fn line<const N: usize>(&mut self, color: u32, width: f32, pts: [Pt; N]) {
        self.c.line(&pts.map(|p| self.point(p)), width, color);
    }

    fn oval(&mut self, color: u32, x: f32, y: f32, rx: f32, ry: f32) {
        if self.x.1.abs() + self.y.0.abs() < 0.001 {
            let (x, y) = self.point((x, y));
            self.c.ellipse(x, y, rx * self.x.0.abs(), ry * self.y.1.abs(), color);
        } else {
            const RING: [Pt; 16] = [
                (1., 0.), (0.924, 0.383), (0.707, 0.707), (0.383, 0.924),
                (0., 1.), (-0.383, 0.924), (-0.707, 0.707), (-0.924, 0.383),
                (-1., 0.), (-0.924, -0.383), (-0.707, -0.707), (-0.383, -0.924),
                (0., -1.), (0.383, -0.924), (0.707, -0.707), (0.924, -0.383),
            ];
            self.c.polygon(&RING.map(|(u, v)| self.point((x + rx * u, y + ry * v))), color);
        }
    }
}

fn ear(p: &mut Pen, coat: &Coat, side: f32, turn: f32, front: f32, flick: f32) {
    let depth = -turn * side;
    let (width, height) = match coat.kind {
        1 | 3 => (0.90, 1.10),
        2 => (1.04, 0.86),
        6 => (1.08, 1.03),
        MAINE_COON => (1.02, 1.09),
        _ => (1., 1.),
    };
    // 与眼鼻共用略压缩的侧向透视，到侧面时仍能看到远耳；转入背面时自然交叠。
    let x = side * front * 18.8 + 2. * turn;
    let sx = width * (0.92 + 0.08 * front.abs() + 0.10 * depth);
    let lean = 4.4 * side * front;
    let mut q = p.local(x, -10., sx, height + 0.10 * depth, flick.clamp(-0.4, 0.4));
    let fur = match coat.kind {
        3 | 6 | MAINE_COON => coat.stripe,
        LI_HUA => coat.shade,
        4 if side < 0. => coat.stripe,
        4 => coat.shade,
        _ => coat.fur,
    };
    q.poly(fur, [(-12., 8.), (-11., -4.), (-8.7, -11.), (lean-5., -19.), (lean-2., -21.8), (lean, -22.2), (lean+2., -21.8), (lean+5., -19.), (8.7, -11.), (11., -4.), (12., 8.)]);
    if coat.kind == MAINE_COON {
        // 耳尖毛束跟随耳根摆动，跳扑和翻滚接近画布边缘时收短。
        let (u,v) = q.point((lean,-21.));
        let room = u.min(128.-u).min(v).min(128.-v);
        let tip = ((room-3.)/1.45).clamp(0.,7.);
        let dir = side * front;
        q.poly(fur, [(lean-4.,-18.),(lean-1.8,-22.),(lean+dir*3.,-21.-tip),
            (lean+dir*2.,-21.),(lean+4.,-18.)]);
    }
    let open = smooth((front + 0.45 + 0.30 * depth) / 1.2);
    let lip = mix(fur, coat.ink, 0.11+0.24*open);
    q.poly(lip, [(-9., 0.), (lean-2.6, -15.), (lean, -17.7), (lean+2.6, -15.), (9., 0.)]);
    if open > 0.01 {
        let mut inner = q.local(lean * 0.76, -10., open, open, 0.);
        let dx = lean * 0.24;
        inner.poly(coat.inner, [(-8.-lean*0.6, 9.), (dx-2.2, -5.6), (dx, -7.5), (dx+2.2, -5.6), (8.-lean*0.6, 9.)]);
        inner.line(mix(coat.inner, coat.ink, 0.32), 1.45 * open, [(0., -2.), (-side, 0.), (-side*1.4, 3.)]);
        if coat.kind == MAINE_COON {
            inner.poly(coat.light, [(-7.,7.),(-4.,0.),(-2.,4.),(0.,-2.),(1.,4.),(5.,0.),(7.,8.)]);
        }
    }
}

// 每行 (y, 半宽)。同一组折点同时裁定花纹边界，避免深色块从颊毛外漏出。
const PROFILE: [Pt; 20] = [
    (-23.5, 0.), (-23., 7.), (-22., 12.), (-20., 17.), (-17., 22.),
    (-13., 26.), (-8., 29.), (-3., 31.), (2., 32.), (6., 32.),
    (8., 31.8), (11., 31.5), (12., 30.9), (15., 29.6), (18., 27.2),
    (21., 22.5), (23., 17.5), (24.5, 12.), (25.5, 7.), (26., 0.),
 ];

struct Head {
    profile: [Pt; PROFILE.len()],
    angle: f32,
}

impl Head {
    fn new(kind: u8, angle: f32) -> Self {
        let mut profile = PROFILE;
        match kind {
            1 => { profile[11].1 = 32.3; profile[12].1 = 31.9; }
            2 => {
                for (row, r) in profile[8..16].iter_mut().zip([33., 33.5, 33.4, 32.8, 32.4, 31., 28.5, 24.]) { row.1 = r; }
            }
            3 => { profile[11].1 = 31.; profile[12].1 = 30.4; profile[13].1 = 28.8; }
            6 => {
                for (row, w) in profile[8..17].iter_mut().zip([32.,33.,33.,32.,32.,31.,29.,24.,18.]) { row.1 = w; }
            }
            _ => {}
        }
        Self { profile, angle }
    }

    fn radius(&self, y: f32) -> f32 {
        let i = self.profile.partition_point(|&(v, _)| v < y).clamp(1, PROFILE.len()-1);
        let (a, r) = self.profile[i-1];
        let (b, s) = self.profile[i];
        r + (s - r) * (y - a) / (b - a)
    }

    // (高度、相对经度左界、右界)。先把经度裁到可见半球，再投影；
    // 背面越过 ±π 时不会把另一面的花纹翻进画面。
    fn patch(&self, p: &mut Pen, offset: f32, color: u32, rows: &[(f32, f32, f32)]) {
        let a = (self.angle + offset + PI).rem_euclid(TAU) - PI;
        let mut pts = [(0., 0.); 2 * PROFILE.len()];
        let mut visible = false;
        let n = rows.len() * 2;
        for (i, &(y, lo, hi)) in rows.iter().enumerate() {
            let r = self.radius(y);
            let project = |u: f32| p.point((r * (a + u).clamp(-FRAC_PI_2, FRAC_PI_2).sin(), y));
            pts[i] = project(lo);
            pts[n-1-i] = project(hi);
            visible |= a + lo < FRAC_PI_2 && a + hi > -FRAC_PI_2;
        }
        if visible { rounded(p.c, &pts[..n], color); }
    }

    fn blaze(&self, p: &mut Pen, color: u32, rows: &[(f32, f32)]) {
        let mut strip = [(0.,0.,0.); PROFILE.len()];
        for (dest, &(y, w)) in strip.iter_mut().zip(rows) { *dest = (y, -w, w); }
        self.patch(p, 0., color, &strip[..rows.len()]);
    }

    fn fur(&self, p: &mut Pen, coat: &Coat) {
        let mut shape = [(0., 0.); 2 * PROFILE.len()];
        let last = shape.len() - 1;
        for (i, &(y, w)) in self.profile.iter().enumerate() {
            shape[i] = p.point((-w, y));
            shape[last - i] = p.point((w, y));
        }
        if coat.kind == MAINE_COON {
            // 两层向外挑的颊鬃，保留方形下巴。
            for side in [-1.,1.] {
                let spread = 0.94 - 0.06 * side * self.angle.sin();
                let mut tuft = p.local(22.*side,0.,side*spread,1.,0.);
                tuft.poly(coat.shade, [(0.,-10.),(8.,-6.),(16.,-1.),(11.,1.),(17.,9.),
                    (10.,8.),(15.,17.),(8.,15.),(8.,23.),(-5.,20.),(-12.,12.)]);
                tuft.poly(coat.light, [(0.,2.),(12.,9.),(7.,9.),(10.,17.),(4.,14.),
                    (3.,23.),(-7.,21.),(-8.,14.)]);
            }
        } else if coat.kind == 6 {
            // 在头部坐标系内顺着颊骨向外垂，远侧的毛束随视角缩短。
            for side in [-1., 1.] {
                let spread = 0.93 - 0.06 * side * self.angle.sin();
                let mut tuft = p.local(23.*side, 0., side*spread, 1., 0.);
                tuft.poly(coat.fur, [(0.,-6.),(7.,-7.),(11.,1.),(15.,7.),(10.,7.),
                    (14.,14.),(9.,13.),(11.,19.),(4.,18.),(3.,23.),(-8.,24.)]);
                tuft.poly(coat.light, [(3.,1.),(10.,5.),(6.,5.),(10.,10.),(1.,8.)]);
            }
        }
        rounded(p.c, &shape, coat.fur);
        // 柔和顶光、下颌暗面。
        p.poly(coat.light, [(-24., -13.), (-18., -19.), (-12., -21.8), (-7., -22.8), (0., -23.3), (7., -22.8), (12., -21.8), (18., -19.), (22., -15.), (11., -18.7), (-2., -19.), (-14., -17.)]);
        let shadow = mix(coat.fur, coat.ink, 0.11);
        p.poly(shadow, [(-27.,18.), (-16.,21.), (0.,22.), (16.,21.), (27.,18.), (22.,21.), (17.,23.), (12.,24.5), (7.,25.5), (0.,26.), (-7.,25.5), (-12.,24.5), (-17.,23.), (-22.,21.)]);
        match coat.kind {
            LI_HUA => {
                // 额头的 M 分两笔投影；斜眼线、颊纹和后脑纹跨过侧脸。
                for s in [-1.,1.] {
                    let stripe = |rows: [(f32,f32,f32);4]| rows.map(|(y,a,b)|
                        if s > 0. { (y,a,b) } else { (y,-b,-a) });
                    self.patch(p,0.,coat.stripe,&stripe([(-22.,0.46,0.74),(-17.,0.18,0.56),
                        (-12.,-0.05,0.24),(-8.,-0.04,0.05)]));
                    self.patch(p,0.,coat.stripe,&stripe([(-22.,0.5,0.84),(-17.,0.43,0.69),
                        (-12.,0.48,0.65),(-8.,0.62,0.65)]));
                    self.patch(p,0.,coat.stripe,&stripe([(-10.,1.47,1.7),(-5.,0.99,2.02),
                        (-1.,0.62,1.42),(1.,0.59,0.75)]));
                    self.patch(p,0.,coat.stripe,&stripe([(1.,1.9,2.08),(4.,1.04,1.96),
                        (6.,0.68,1.75),(8.,1.33,1.43)]));
                    self.patch(p,PI+s*0.46,coat.stripe,&[(-23.,-0.22,0.22),(-16.,-0.18,0.18),(1.,0.,0.)]);
                }
                self.patch(p,PI,coat.stripe,&[(-23.,-0.14,0.14),(-13.,-0.12,0.12),(7.,0.,0.)]);
            }
            MAINE_COON => {
                self.blaze(p,coat.stripe,&[(-23.,0.86),(-17.,0.58),(-14.,0.18),(-7.,0.)]);
                for s in [-1.,1.] {
                    self.patch(p,s*0.56,coat.light,&[(-13.,0.,0.),(-10.,-0.31,0.31),(-7.,-0.13,0.13)]);
                    self.patch(p,s*1.49,coat.shade,&[(-9.,0.,0.),(-3.,-0.64,0.64),(5.,-0.65,0.65),(9.,0.,0.)]);
                }
            }
            0 => {
                // 三道额纹、后脑的长条纹、太阳穴的短虎斑。
                for j in [-1.0_f32, 0., 1.] {
                    let a = j.abs();
                    self.patch(p, 0.49*j, coat.stripe, &[(-23., -0.17, 0.17), (-20., -0.19, 0.19), (-15.+a, -0.11, 0.11), (-11.+3.*a, 0., 0.)]);
                    self.patch(p, PI+0.48*j, coat.stripe, &[(-23., -0.16, 0.16), (-20., -0.23, 0.23), (-13., -0.17, 0.17), (-5.+4.*a, 0., 0.)]);
                }
                for s in [-1., 1.] {
                    self.patch(p, 1.61*s, coat.stripe, &[(-7., -0.03, 0.03), (-4., -0.48, 0.48), (-1., -0.72, 0.72), (-0.5,-0.14,0.14)]);
                    self.patch(p, 1.61*s, coat.stripe, &[(3., -0.11, 0.11), (5., -0.65, 0.65), (8., -0.03, 0.03)]);
                }
            }
            1 => {
                self.blaze(p, coat.light, &[(-21., 0.39), (-17., 0.25), (-13.5, 0.)]);
            }
            3 => {
                // 暹罗的重点色依鼻梁、眼窝和口套的形状逐层加深。
                self.blaze(p, coat.shade, &[(-19.,0.06), (-14.,0.53), (-12.,0.91), (-7.,1.02), (2.,1.04), (8.,0.86), (17.,0.69), (21.,0.50), (23.,0.)]);
                self.blaze(p, coat.stripe, &[(-16.,0.), (-11.,0.47), (-10.,0.80), (-6.,0.90), (1.,0.93), (6.,0.79), (11.,0.57), (16.,0.51), (19.,0.32), (20.,0.)]);
            }
            4 => {
                // 两侧色块不对称，穿过耳根延续到后脑，旋转时保留左右身份。
                self.patch(p, -1.27, coat.stripe, &[(-23.4,-1.14,1.13), (-20.,-1.21,1.20), (-13.,-1.21,1.13), (-7.,-1.15,1.17), (0.,-0.98,1.03), (5.,-0.80,0.91), (8.,-0.47,0.76), (10.,-0.11,0.41)]);
                self.patch(p, 1.31, coat.shade, &[(-23.,-1.04,1.17), (-20.,-1.12,1.32), (-14.,-1.20,1.26), (-9.,-1.06,1.18), (-5.,-0.74,1.14), (0.,-0.47,1.03), (6.,-0.21,0.76), (10.,0.13,0.55)]);
                self.patch(p, PI-0.22, coat.stripe, &[(-5.,0.,0.), (-1.,-0.24,0.24), (5.,-0.31,0.38), (12.,-0.27,0.32), (15.,0.,0.)]);
            }
            5 => {
                self.blaze(p, coat.light, &[(-16.,0.), (-12.,0.38), (-10.,0.82), (-5.,1.09), (4.,1.22), (11.,1.32), (15.,1.05), (23.,0.87)]);
                for s in [-1., 1.] {
                    self.patch(p, 0.26*s, coat.shade, &[(-23.,-0.19,0.19),(-18.,-0.12,0.12),(-13.,0.,0.)]);
                    self.patch(p, 1.45*s, coat.shade, &[(-8.,-0.05,0.05),(-5.,-0.42,0.42),(-2.,-0.13,0.13)]);
                }
            }
            6 => {
                self.blaze(p, coat.stripe, &[(-23.5,0.9), (-23.,1.12),(-20.,1.32),(-15.,1.37),(-8.,1.42),(1.,1.30),(6.,1.11),(9.,1.0),(13.,0.71)]);
            }
            _ => {}
        }
        match coat.kind {
            LI_HUA => self.blaze(p,coat.bib,&[(5.,0.04),(8.,0.36),(11.,0.56),(15.,0.67),(20.,0.60),(24.,0.55)]),
            MAINE_COON => self.blaze(p,coat.bib,&[(3.,0.06),(6.,0.33),(9.,0.52),(16.,0.59),
                (21.,0.71),(24.,0.90),(26.,1.3)]),
            1 | 2 => {
                let width = if coat.kind == 2 { 0.79 } else { 0.57 };
                self.blaze(p, coat.bib, &[(4.,0.), (6.,0.32), (10.,width-0.04), (14.,width), (17.,width-0.14), (19.,0.27), (20.,0.)]);
            }
            3 => self.blaze(p, mix(coat.stripe, coat.shade, 0.24), &[(5.,0.), (8.,0.39), (12.,0.45), (15.,0.32), (17.,0.)]),
            _ => {
                let (top, w) = match coat.kind { 6 => (-16., 0.28), 5 => (-7., 0.19), _ => (-4., 0.14) };
                self.blaze(p, coat.bib, &[(top,0.), (3., w), (6.,w+0.06), (8.,0.39), (9.,0.64), (10.,0.91), (12.,1.16), (15.,1.23), (18.,1.25), (21.,1.28), (23.,1.28), (24.5,1.27), (25.5,1.25), (26.,1.2)]);
            }
        }
        if coat.kind == MAINE_COON {
            for side in [-1.,1.] {
                let mut tuft = p.local(0.,0.,side,1.,0.);
                tuft.poly(coat.light, [(13.,16.),(24.,11.),(33.,15.),(27.,16.),
                    (31.,23.),(22.,20.),(20.,27.),(14.,23.),(9.,26.)]);
            }
            return;
        }
        if coat.kind == 6 {
            // 下颌融入围脖，不横切一道生硬的黑线。
            for side in [-1., 1.] {
                let mut tuft = p.local(0.,0.,side,1.,0.);
                tuft.poly(coat.light, [(15.,18.),(26.,15.),(31.,21.),(22.,20.),
                    (24.,25.),(14.,23.),(10.,27.),(5.,23.)]);
            }
            return;
        }
        // 身体与头同色时也保留下颌接缝。
        p.line(mix(coat.ink, coat.fur, 0.45), 1.15, [(-23.,20.5), (-17.,23.), (-12.,24.5), (-7.,25.5), (0.,26.), (7.,25.5), (12.,24.5), (17.,23.), (23.,20.5)]);
    }
}

fn eye(p: &mut Pen, coat: &Coat, side: f32, state: u8, blink: f32, k: f32, turn: f32) {
    let ink = coat.ink;
    if state == 14 {
        p.line(ink, 2.6*k, [(3.8*side,-4.), (-3.*side,0.), (3.8*side,4.)]);
        return;
    }
    let smile = matches!(state, 6 | 15..=17);
    let h = match state {
        2..=5 | 18 | 19 => 8.6,
        13 => 4.7,
        _ => 7.7,
    };
    // 闭眼前眼珠与高光一同收扁；最后只留下笑弧或困倦的下弧。
    let curve = if smile { -3.6 } else { 2.8 };
    let lid = smooth((blink-0.60)/0.40);
    let y = blink + 0.65*curve*lid;
    let wide = match coat.kind { 2 => 1.10, 3 => 0.96, _ => 1. };
    let open = 1. - blink;
    if open > 0.01 {
        let mut e = p.local(0., y, wide * (1. - lid), open, 0.);
        e.oval(ink, 0., 0., 6.55, h);
        e.oval(coat.iris, 0., 0.5, 5.15, h-1.65);
        e.oval(mix(coat.iris, 0xfff9ce, 0.52), 0., h-3., 3.4, 1.52);
        let dx = 0.85*turn - 0.24*side;
        let pupil = if matches!(coat.kind,1|2|LI_HUA|MAINE_COON) { 3.25 } else { 4.0 };
        e.oval(0x241d31, dx, -0.95, pupil, h-2.4);
        e.oval(0xffffff, dx-1.62, -0.40*h, 2.17, 2.22);
        e.oval(0xffffff, dx+2.58, 0.8, 1.03, 1.06);
    }
    if blink > 0.55 {
        let bend = curve*lid;
        p.line(ink, 2.65*k*smooth((blink-0.55)/0.30), [(-5.2,1.), (-3.0,1.+0.72*bend), (0.,1.+bend), (3.,1.+0.72*bend), (5.2,1.)]);
    }
}

fn muzzle(p: &mut Pen, coat: &Coat, k: f32, mouth: f32, lick: bool) {
    let ink = coat.ink;
    if mouth > 0.01 {
        if lick {
            let mut q = p.local(0., 3.7, 1., mouth, 0.);
            q.poly(ink, [(-3.5,0.), (3.5,0.), (3.,6.), (1.,8.6), (-1.,9.), (-3.,8.), (-4.,6.)]);
            q.poly(0xff8f9b, [(-2.2,0.), (2.3,0.), (1.8,5.9), (0.4,7.5), (-1.1,7.6), (-2.6,6.1)]);
            q.line(0xd65369, k*mouth, [(0.,0.), (-0.45,4.)]);
        } else {
            p.oval(ink, 0., 3.6+4.7*mouth, 3.6 + 1.7*mouth, 6.1*mouth);
            p.oval(0xff8794, 0., 3.6+7.1*mouth, 3.3, 2.25*mouth);
        }
    }
    p.line(ink, 1.65*k, [(-5.2,3.), (-4.,4.2), (-2.5,4.5), (-1.,3.8), (0.,2.), (1.,3.8), (2.5,4.5), (4.,4.2), (5.2,3.)]);
    p.poly(ink, [(-3.8,-0.6), (-3.,-1.9), (3.,-1.9), (3.8,-0.6), (3.,1.), (1.,2.8), (-1.,2.8), (-3.,1.)]);
    p.poly(0xfa7785, [(-2.35,-0.8), (2.35,-0.8), (2.,0.3), (0.,1.8), (-2.,0.3)]);
}

/// yaw 从左向背面增加；tilt 和两只耳的偏角都是屏幕顺时针弧度。
#[allow(clippy::too_many_arguments)]
pub fn draw(canvas: &mut Canvas, center: Pt, yaw: f32, tilt: f32, ears: [f32; 2], blink: f32, mouth: f32, state: u8, coat: &Coat) {
    let (s,c) = tilt.sin_cos();
    let (back, left) = yaw.sin_cos();
    // 卡通侧脸稍向观者转回，保留近眼。变换对偏航单调，正背面与整周接缝不变。
    let angle = (-left).atan2(-back) + left * 0.72;
    let (turn, front) = angle.sin_cos();
    let mut p = Pen { c: canvas, origin: center, x: (c,s), y: (-s,c) };
    // 耳朵按深度从远到近画；只有互不相交时顺序才切换。
    let order = if turn > 0. { [1, 0] } else { [0, 1] };
    for i in order {
        let side = 2.*i as f32 - 1.;
        ear(&mut p, coat, side, turn, front, ears[i]);
    }
    let head = Head::new(coat.kind, angle);
    head.fur(&mut p, coat);
    // 保留原角色侧面的一只大眼；先缩远眼，再将近眼推至背面。
    for side in [-1., 1.] {
        let depth = front*0.91 - side*turn*0.42;
        let k = smooth((depth-0.30)/0.55);
        if k < 0.015 { continue; }
        let spacing = if coat.kind == 2 { 13.6 } else { 12.8 };
        let x = 25.*turn + side*spacing*front;
        let mut q = p.local(x, 1., k, k.sqrt(), 0.);
        eye(&mut q, coat, side, state, blink.clamp(0.,1.), k, turn);
        let blush = match coat.kind { 1 | 3 => mix(coat.inner, coat.stripe, 0.43), _ => coat.inner };
        q.oval(blush, 3.8*side, 8.3, 4.1, 1.85*k);
        let end = (30.5 - x * side).min(20.*k);
        if end > 0.5 {
            p.line(coat.ink, 1.3*k, [(x + side*end*0.57,11.), (x + side*end,11.-1.65*k)]);
            p.line(coat.ink, 1.2*k, [(x + side*end*0.51,14.), (x + side*end*0.91,14.+1.8*k)]);
        }
    }
    let k = smooth((front+0.06)/0.86);
    if k > 0.015 {
        let x = turn * 28.;
        let width = if coat.kind == MAINE_COON { 1.22 } else { 1. };
        let mut q = p.local(x,7.,width*k,k.sqrt(),0.);
        muzzle(&mut q, coat, k, mouth.clamp(0.,1.), state == 6);
    }
}
