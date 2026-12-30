//! 局部坐标的猫脸。皮毛按纬线贴在头部轮廓上，五官和耳朵共用同一个转角。
use crate::canvas::Canvas;
use crate::cat::{Coat, ABYSSINIAN, COW_CAT, DEVON_REX, GOLDEN_SHADED, LI_HUA, MAINE_COON, MUNCHKIN};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

type Pt = (f32, f32);

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

pub(crate) fn mix(a: u32, b: u32, t: f32) -> u32 {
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

// 在单位球上按经度和高度定位，先旋转到镜头方向，再做透视除法。
// 用同一个相切面裁掉转到背面的部分，眼睑、瞳孔和高光分别经过投影。
#[derive(Clone, Copy)]
struct Lens {
    pitch: (f32, f32),
    ratio: f32, // 头部半径 / 镜头距离
    scale: f32,
}

impl Lens {
    fn new(view: f32) -> Self {
        let ratio = 0.11 + 0.085*view;
        Self {
            pitch: (0.045 + 0.235*view).sin_cos(),
            ratio,
            scale: (1. - ratio*ratio).sqrt(),
        }
    }

    fn project(self, longitude: f32, height: f32) -> Pt {
        let (sp,cp) = self.pitch;
        let h = height.clamp(-1.,1.);
        let r = (1.-h*h).sqrt();
        let (sin,cos) = longitude.sin_cos();
        let horizon = (self.ratio + h*sp)/cp;
        let z = r*cos;
        let (x,z) = if z < horizon {
            let edge = horizon.min(r);
            ((r*r-edge*edge).max(0.).sqrt().copysign(longitude),edge)
        } else { (r*sin,z) };
        self.camera(x,h,z)
    }

    fn camera(self, x: f32, h: f32, z: f32) -> Pt {
        let (sp,cp) = self.pitch;
        let perspective = self.scale/(1.-self.ratio*(cp*z-sp*h));
        (perspective*x, perspective*(cp*h+sp*z))
    }
}

#[derive(Clone, Copy)]
struct FaceSurface {
    lens: Lens,
    center: Pt,
    right: Pt,
    down: Pt,
    angle: f32,
    snout: bool,
}

impl FaceSurface {
    fn point(self, x: f32, y: f32) -> Pt {
        let h = (y-1.)/26.;
        let (u,v) = if self.snout {
            // 口鼻比眼窝靠前。鼻梁、嘴角贴在一个较小的圆面上，侧脸能露出鼻尖。
            let (s,c) = self.angle.sin_cos();
            let (sx,cx) = (self.angle+x/9.).clamp(-FRAC_PI_2, FRAC_PI_2).sin_cos();
            let base = 0.79 - 0.48*h*h;
            self.lens.camera(base*s + 0.27*sx, h, base*c + 0.27*cx)
        } else {
            self.lens.project(self.angle+x/34.,h)
        };
        let x = u*31.5;
        let y = 1. + 24.8*v;
        (self.center.0 + x*self.right.0 + y*self.down.0,
         self.center.1 + x*self.right.1 + y*self.down.1)
    }
}

// 子画笔先在局部绘制，最后才投影到弧形脸面。耳朵和头部轮廓仍在屏幕空间。
struct Pen<'a> {
    c: &'a mut Canvas,
    origin: Pt,
    x: Pt,
    y: Pt,
    face: Option<FaceSurface>,
}

impl Pen<'_> {
    fn affine(&self, (x, y): Pt) -> Pt {
        (self.origin.0 + x * self.x.0 + y * self.y.0, self.origin.1 + x * self.x.1 + y * self.y.1)
    }

    fn point(&self, p: Pt) -> Pt {
        let (x,y) = self.affine(p);
        if let Some(face) = self.face { face.point(x,y) } else { (x,y) }
    }

    fn curved(&mut self, lens: Lens, angle: f32, snout: bool) -> Pen<'_> {
        let face = FaceSurface { lens, angle, snout, center:self.origin, right:self.x, down:self.y };
        Pen { c:self.c, origin:(0.,0.), x:(1.,0.), y:(0.,1.), face:Some(face) }
    }

    fn local(&mut self, x: f32, y: f32, sx: f32, sy: f32, angle: f32) -> Pen<'_> {
        let (s, c) = angle.sin_cos();
        let axis = |u, v| (self.x.0 * u + self.y.0 * v, self.x.1 * u + self.y.1 * v);
        Pen {
            origin: self.affine((x, y)),
            x: axis(sx * c, sx * s),
            y: axis(-sy * s, sy * c),
            c: self.c,
            face: self.face,
        }
    }

    fn poly<const N: usize>(&mut self, color: u32, pts: [Pt; N]) {
        rounded(self.c, &pts.map(|p| self.point(p)), color);
    }

    fn line<const N: usize>(&mut self, color: u32, width: f32, pts: [Pt; N]) {
        self.c.line(&pts.map(|p| self.point(p)), width, color);
    }

    fn oval(&mut self, color: u32, x: f32, y: f32, rx: f32, ry: f32) {
        if self.face.is_none() && self.x.1.abs() + self.y.0.abs() < 0.001 {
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

fn ear(p: &mut Pen, coat: &Coat, side: f32, turn: f32, front: f32, flick: f32, view: f32) {
    let depth = -turn * side;
    let (width, height) = (coat.ear_width, coat.ear_height);
    // 与眼鼻共用略压缩的侧向透视，到侧面时仍能看到远耳；转入背面时自然交叠。
    let x = side * front * 18.8 + (2. - 9.*view) * turn;
    let sx = width * (0.92 + 0.08 * front.abs() + 0.10 * depth);
    let lean = if coat.kind == DEVON_REX { 6.5 } else { 4.4 } * side * front;
    let base = if coat.kind == DEVON_REX { -7. } else { -10. };
    let y = base + view*(5.5*depth - 0.8*front - 1.);
    let mut q = p.local(x, y, sx, height + 0.10 * depth - 0.03*view, flick.clamp(-0.4, 0.4));
    let fur = match coat.kind {
        3 | 6 | MAINE_COON | ABYSSINIAN | COW_CAT => coat.stripe,
        LI_HUA | DEVON_REX => coat.shade,
        GOLDEN_SHADED => coat.toasted(0.74),
        4 if side < 0. => coat.stripe,
        4 => coat.shade,
        _ => coat.fur,
    };
    let open = smooth((front + 0.45 + 0.30 * depth) / 1.2);
    let rim = if coat.kind == DEVON_REX {
        [(-6.,10.),(-11.,5.),(-12.,-4.),(lean-6.,-17.),(lean-3.,-21.5),(lean,-22.5),
            (lean+3.,-21.5),(lean+6.,-17.),(12.,-4.),(11.,5.),(6.,10.)]
    } else {
        [(-12.,8.),(-11.,-4.),(-8.7,-11.),(lean-5.,-19.),(lean-2.,-21.8),(lean,-22.2),
            (lean+2.,-21.8),(lean+5.,-19.),(8.7,-11.),(11.,-4.),(12.,8.)]
    };
    if matches!(coat.kind, DEVON_REX | ABYSSINIAN | MUNCHKIN) {
        // 大耳朵靠近画布边缘时沿耳根收拢。
        let mut scale = 1.0_f32;
        for point in rim {
            let (u,v) = q.point(point);
            for (center,edge) in [(q.origin.0,u),(q.origin.1,v)] {
                if edge < 3. { scale = scale.min((center-3.)/(center-edge)); }
                if edge > 125. { scale = scale.min((125.-center)/(edge-center)); }
            }
        }
        q.x = (q.x.0*scale,q.x.1*scale);
        q.y = (q.y.0*scale,q.y.1*scale);
    }
    q.poly(fur,rim);
    if coat.kind == DEVON_REX {
        if open > 0.01 {
            let mut inner = q.local(lean*0.62,-9.,open,open,0.);
            let tip = lean*0.38;
            inner.poly(coat.inner, [(-9.-lean*0.62,10.),(tip-4.,-6.),(tip-2.,-10.),
                (tip+2.,-10.),(tip+4.,-6.),(9.-lean*0.62,10.)]);
            inner.line(mix(coat.inner,coat.ink,0.34),1.7*open,
                [(tip,-6.),(tip-3.*side,-3.),(-1.8*side,1.),(0.,5.)]);
        }
        return;
    }
    if coat.kind == ABYSSINIAN {
        q.poly(coat.fur,[(-11.,5.),(-10.,-5.),(lean-3.,-17.),(lean+3.,-17.),(10.,-5.),(11.,5.)]);
    }
    if coat.kind == MAINE_COON {
        // 耳尖毛束跟随耳根摆动，跳扑和翻滚接近画布边缘时收短。
        let (u,v) = q.point((lean,-21.));
        let room = u.min(128.-u).min(v).min(128.-v);
        let tip = ((room-3.)/1.45).clamp(0.,7.);
        let dir = side * front;
        q.poly(fur, [(lean-4.,-18.),(lean-1.8,-22.),(lean+dir*3.,-21.-tip),
            (lean+dir*2.,-21.),(lean+4.,-18.)]);
    }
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
    view: f32,
    lens: Lens,
}

impl Head {
    fn new(kind: u8, angle: f32, view: f32) -> Self {
        let mut profile = PROFILE;
        match kind {
            1 => { profile[11].1 = 32.3; profile[12].1 = 31.9; }
            2 | GOLDEN_SHADED | MUNCHKIN => {
                for (row, r) in profile[8..16].iter_mut().zip([33., 33.5, 33.4, 32.8, 32.4, 31., 28.5, 24.]) { row.1 = r; }
            }
            3 | ABYSSINIAN => { profile[11].1 = 31.; profile[12].1 = 30.4; profile[13].1 = 28.8; }
            6 => {
                for (row, w) in profile[8..17].iter_mut().zip([32.,33.,33.,32.,32.,31.,29.,24.,18.]) { row.1 = w; }
            }
            DEVON_REX => {
                for (row, w) in profile[8..19].iter_mut().zip([32.,32.,31.,29.,28.,25.,21.,16.,12.,8.,5.]) { row.1 = w; }
            }
            _ => {}
        }
        Self { profile, angle, view, lens: Lens::new(view) }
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
            // 用实际颊宽修正球面轮廓，花纹和五官共用镜头。
            let project = |u: f32| {
                let (x,h) = self.lens.project((a+u).clamp(-PI,PI), (y-1.25)/24.75);
                let v = 1.25 + h*24.75;
                let w = (1.-h*h).max(0.0001).sqrt();
                p.point((self.radius(v)*(x/w).clamp(-1.,1.), v))
            };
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
        // 头顶与躯干共用左上方光源。按颅骨的椭球投影铺底色，保留毛色块
        // 和五官的清晰轮廓。金渐层在托盘平视图里也保留烤色。
        let amount = self.view.sqrt();
        let rim = mix(coat.fur, coat.ink, 0.085*amount);
        rounded(p.c, &shape, rim);
        if amount > 0. || coat.kind == GOLDEN_SHADED {
            let tone_color = coat.palette(|t| {
                if t < 0.48 { mix(rim, coat.fur, t/0.48) }
                else { mix(coat.fur, coat.light, (t-0.48)*amount) }
            });
            let (x,y) = p.point((0.,1.));
            let axis = |(u,v): Pt,r| {
                let scale = 1./((u*u+v*v)*r);
                (u*scale,v*scale)
            };
            let (a,b) = axis(p.x,30.8);
            let (d,e) = axis(p.y,24.);
            let back = 0.13*(1.-self.angle.cos());
            let r = if coat.kind == GOLDEN_SHADED { 35. } else { 32. };
            p.c.shade((x-r,y-r),(x+r,y+r),|px,py,base| {
                if base? != rim { return None; }
                let (dx,dy) = (px-x,py-y);
                let u = a*dx+b*dy;
                let v = d*dx+e*dy;
                let nz = 1.-u*u-v*v;
                if coat.kind == GOLDEN_SHADED {
                    // 烤色从耳根包到太阳穴，仰脸时露出浅色脸颊，背过身时后脑更深。
                    let crown = nz.max(0.).sqrt();
                    let glint = (1.-3.2*(u+0.38).powi(2)-16.*(v+0.61).powi(2)).max(0.);
                    let toast = 0.35 - 0.50*v + 0.15*u*u + (0.17*self.view+0.72*back)*crown
                        - 0.075*glint + 0.04*u;
                    return Some(tone_color(toast));
                }
                if nz <= 0. { return None; }
                let light = nz.sqrt()*(0.81 - 0.012*dx - 0.022*dy);
                Some(tone_color(light))
            });
        }
        // 柔和顶光、下颌暗面。
        if coat.kind != GOLDEN_SHADED {
            p.poly(coat.light, [(-24., -13.), (-18., -19.), (-12., -21.8), (-7., -22.8), (0., -23.3), (7., -22.8), (12., -21.8), (18., -19.), (22., -15.), (11., -18.7), (-2., -19.), (-14., -17.)]);
        }
        if !matches!(coat.kind, DEVON_REX | GOLDEN_SHADED) {
            let shadow = mix(coat.fur, coat.ink, 0.09);
            p.poly(shadow, [(-27.,18.), (-16.,21.), (0.,22.), (16.,21.), (27.,18.), (22.,21.), (17.,23.), (12.,24.5), (7.,25.5), (0.,26.), (-7.,25.5), (-12.,24.5), (-17.,23.), (-22.,21.)]);
        }
        match coat.kind {
            GOLDEN_SHADED => {
                // 浅色眼圈顺着眼眶向面颊展开，侧脸时被曲面自然遮住。
                for side in [-1.,1.] {
                    self.patch(p,side*0.40,mix(coat.light,coat.fur,0.33),&[(-9.7,-0.075,0.075),
                        (-8.,-0.19,0.19),(-4.,-0.27,0.27),(3.,-0.29,0.29),(8.,-0.24,0.24)]);
                    self.patch(p,side*0.40,mix(coat.bib,coat.light,0.44),&[(-8.,-0.04,0.04),
                        (-5.,-0.19,0.19),(0.,-0.26,0.26),(6.,-0.29,0.29),(9.,-0.23,0.23),(12.,0.,0.)]);
                }
            }
            MUNCHKIN => {
                self.blaze(p,coat.light,&[(-12.,0.),(-5.,0.68),(6.,1.2),(15.,1.3),(24.,1.1)]);
                for j in [-1.0_f32,0.,1.] {
                    self.patch(p,j*0.39,coat.shade,&[(-22.,-0.13,0.13),(-15.,-0.09,0.09),
                        (-7.-j.abs()*3.,0.,0.)]);
                }
                for side in [-1.,1.] {
                    self.patch(p,1.38*side,coat.shade,&[(-8.,0.,0.),(-4.,-0.54,0.54),(-1.,0.,0.)]);
                }
            }
            ABYSSINIAN => {
                // 额心的棕色毛尖，眼眶内侧浅、外眼角深。
                self.blaze(p,coat.shade,&[(-23.,0.38),(-19.,0.18),(-11.,0.05),(-7.,0.)]);
                self.patch(p,PI,coat.stripe,&[(-23.,-0.3,0.3),(-12.,-0.11,0.11),(6.,0.,0.)]);
                for side in [-1.,1.] {
                    self.patch(p,side*0.44,coat.light,&[(-11.,0.,0.),(-8.,-0.26,0.26),
                        (0.,-0.32,0.32),(7.,-0.22,0.22),(9.,0.,0.)]);
                    self.patch(p,side*0.85,coat.shade,&[(-5.,0.,0.),(-3.,-0.10,0.10),
                        (0.,-0.27,0.27),(1.,0.,0.)]);
                }
            }
            DEVON_REX => {
                // 成对的波峰贴在额头与后脑，转到侧面时跟着头部曲面收窄。
                for side in [-1.,1.] {
                    for angle in [0., PI] {
                        self.patch(p,angle+side*0.34,coat.shade,&[(-21.,-0.08,0.08),
                            (-18.,-0.41,0.41),(-13.,-0.31,0.31),(-16.,-0.12,0.12)]);
                    }
                }
            }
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
            // 窄白鼻梁在眼下分向两颊，白下巴接到胸口。
            COW_CAT => self.blaze(p,coat.bib,&[(-10.,0.),(-6.,0.075),(0.,0.11),
                (4.,0.18),(6.,0.32),(8.,0.67),(10.,0.99),(14.,1.17),(19.,1.23),
                (23.,1.17),(26.,1.14)]),
            GOLDEN_SHADED => self.blaze(p,coat.bib,&[(2.,0.),(5.,0.17),(7.,0.47),(10.,0.77),
                (14.,0.92),(18.,1.),(21.,1.14),(24.,1.3),(26.,1.5)]),
            LI_HUA | ABYSSINIAN => self.blaze(p,coat.bib,&[(5.,0.04),(8.,0.36),(11.,0.56),(15.,0.67),(20.,0.60),(24.,0.55)]),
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
    }
}

fn eye(p: &mut Pen, coat: &Coat, side: f32, state: u8, blink: f32, k: f32, turn: f32) {
    let ink = coat.ink;
    let lid_color = if coat.kind == COW_CAT { mix(coat.fur,coat.bib,0.60) } else { ink };
    if state == 14 {
        p.line(lid_color, 2.6*k, [(3.8*side,-4.), (-3.*side,0.), (3.8*side,4.)]);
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
    let wide = match coat.kind { 2 | GOLDEN_SHADED | COW_CAT => 1.10, 3 => 0.96, DEVON_REX | MUNCHKIN => 1.2, _ => 1. };
    let open = 1. - blink;
    if open > 0.01 {
        let mut e = p.local(0., y, wide * (1. - lid), open, 0.);
        e.oval(ink, 0., 0., 6.55, h);
        e.oval(coat.iris, 0., 0.5, 5.15, h-1.65);
        e.oval(mix(coat.iris, 0xfff9ce, 0.52), 0., h-3., 3.4, 1.52);
        let dx = 0.85*turn - 0.24*side;
        let pupil = if matches!(coat.kind,1|2|LI_HUA|MAINE_COON|GOLDEN_SHADED|ABYSSINIAN|COW_CAT) { 3.25 } else { 4.0 };
        e.oval(0x241d31, dx, -0.95, pupil, h-2.4);
        e.oval(0xffffff, dx-1.62, -0.40*h, 2.17, 2.22);
        e.oval(0xffffff, dx+2.58, 0.8, 1.03, 1.06);
    }
    if blink > 0.55 {
        let bend = curve*lid;
        p.line(lid_color, 2.65*k*smooth((blink-0.55)/0.30), [(-5.2,1.), (-3.0,1.+0.72*bend), (0.,1.+bend), (3.,1.+0.72*bend), (5.2,1.)]);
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
pub fn draw(canvas: &mut Canvas, center: Pt, yaw: f32, tilt: f32, view: f32, ears: [f32; 2], blink: f32, mouth: f32, state: u8, coat: &Coat) {
    let (s,c) = tilt.sin_cos();
    let (back, left) = yaw.sin_cos();
    let angle = (-left).atan2(-back) + left * (0.55 + 0.08*back);
    let (turn, front) = angle.sin_cos();
    let sx = 1. - view*(0.10 + 0.09*left*left + 0.045*back);
    let sy = 1. - view*(0.09 + 0.04*back);
    let mut p = Pen { c: canvas, origin: center, x: (c*sx,s*sx), y: (-s*sy,c*sy), face:None };
    // 耳朵按深度从远到近画；只有互不相交时顺序才切换。
    let order = if turn > 0. { [1, 0] } else { [0, 1] };
    for i in order {
        let side = 2.*i as f32 - 1.;
        ear(&mut p, coat, side, turn, front, ears[i], view);
    }
    let head = Head::new(coat.kind, angle, view);
    head.fur(&mut p, coat);
    let mut surface = p.curved(head.lens, angle, false);
    for side in [-1., 1.] {
        let x = side * match coat.kind { 2 | GOLDEN_SHADED => 13.6, DEVON_REX => 14.5, _ => 12.75 };
        let depth = (angle+x/34.).cos();
        if depth < -0.24 { continue; }
        let (height, slant) = match coat.kind {
            GOLDEN_SHADED => (1.01,0.),
            DEVON_REX | MUNCHKIN => (1.08,0.), ABYSSINIAN => (0.83,-0.18*side), _ => (0.94,0.),
        };
        let mut q = surface.local(x,0.,1.05,height,slant);
        if depth > head.lens.ratio-0.2 {
            let stroke = smooth((depth-head.lens.ratio+0.12)/0.42);
            eye(&mut q, coat, side, state, blink.clamp(0.,1.), stroke, turn);
        }
        let blush = match coat.kind { 1 | 3 => mix(coat.inner, coat.stripe, 0.43), _ => coat.inner };
        if depth > head.lens.ratio {
            q.oval(blush, 3.8*side, 8.5, 4., 1.75);
        }
        let k = smooth(((angle+0.78*side).cos()-head.lens.ratio)/0.44);
        if k > 0.01 {
            surface.line(coat.ink, 1.25*k, [(20.*side,9.),(34.*side,7.8)]);
            surface.line(coat.ink, 1.15*k, [(19.*side,11.5),(32.*side,13.)]);
        }
    }
    let k = smooth((front+0.02)/0.42);
    if k > 0.015 {
        let width = if coat.kind == MAINE_COON { 1.22 } else { 1. };
        let mut snout = p.curved(head.lens,angle,true);
        let mut q = snout.local(0.,6.,width,0.9,0.);
        muzzle(&mut q, coat, k, mouth.clamp(0.,1.), state == 6);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curved_face_foreshortens_and_occludes_the_far_eye() {
        let lens = Lens::new(1.);
        let project = |angle,side: f32| {
            let p = FaceSurface { lens, center:(0.,0.), right:(1.,0.), down:(0.,1.), angle, snout:false };
            let x = side*12.75;
            (p.point(x,0.),p.point(x+6.,0.).0-p.point(x-6.,0.).0)
        };
        let (near,w) = project(0.65,-1.);
        let (far,v) = project(0.65,1.);
        assert!(near.1 > far.1 + 2. && w > 1.8*v);
        assert!(project(1.30,1.).1.abs() < 0.001);
        assert!(project(1.30,-1.).1 > 4.);
        for i in 0..=32 {
            let a = i as f32*PI/32.;
            let ((x,y),_) = project(a,1.);
            let ((u,v),_) = project(-a,-1.);
            assert!((x+u).abs() < 0.001 && (y-v).abs() < 0.001);
        }
    }
}
