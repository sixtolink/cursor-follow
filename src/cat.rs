//! 用运行时关节投影生成矢量图。所有部件共用一张画布，合成后只描一次轮廓。
use crate::{canvas::Canvas, face, rig::{Joint, Leg, Skeleton}};
use std::f32::consts::TAU;

#[derive(Clone, Copy)]
pub struct Coat {
    pub name: &'static str, pub kind: u8,
    pub fur: u32, pub light: u32, pub shade: u32, pub stripe: u32, pub bib: u32, pub ink: u32, pub iris: u32, pub inner: u32,
}

pub const COATS: [Coat; 7] = [
    Coat { name: "橘白虎斑", kind: 0,
        fur: 0xffb754, light: 0xffda76, shade: 0xed8840, stripe: 0xd9632d,
        bib: 0xfffbee, ink: 0x432734, iris: 0x278995, inner: 0xff9b9a },
    Coat { name: "玄猫", kind: 1,
        fur: 0x393444, light: 0x57505e, shade: 0x2b2839, stripe: 0x242231,
        bib: 0x494450, ink: 0x1d1927, iris: 0xeaa733, inner: 0xcd8194 },
    Coat { name: "英短蓝猫", kind: 2,
        fur: 0x8496b1, light: 0xadbed3, shade: 0x617394, stripe: 0x52627a,
        bib: 0xbdcada, ink: 0x293349, iris: 0xc67a2b, inner: 0xe09eac },
    Coat { name: "暹罗", kind: 3,
        fur: 0xefd3ae, light: 0xffeacc, shade: 0xc59674, stripe: 0x573c40,
        bib: 0xffedd1, ink: 0x392733, iris: 0x38a7dc, inner: 0xe69795 },
    Coat { name: "三花", kind: 4,
        fur: 0xfff6df, light: 0xfffdf3, shade: 0xf19745, stripe: 0x403748,
        bib: 0xfffdf5, ink: 0x402d31, iris: 0x809837, inner: 0xff9b9a },
    Coat { name: "银渐层", kind: 5,
        fur: 0xc5cbd1, light: 0xe9eef1, shade: 0x97a2b0, stripe: 0x657081,
        bib: 0xfffcf6, ink: 0x37425a, iris: 0x399a70, inner: 0xe996a1 },
    Coat { name: "布偶", kind: 6,
        fur: 0xf4eadf, light: 0xfffaf3, shade: 0xc6aa99, stripe: 0x80666b,
        bib: 0xfffdf8, ink: 0x493440, iris: 0x469fea, inner: 0xed99a5 },
];

pub fn coat(id: i32) -> &'static Coat { COATS.get(id as usize).unwrap_or(&COATS[0]) }

type Point = (f32, f32);
fn xy(p: Joint) -> Point { (p.x, p.y) }
fn mix(a: Point, b: Point, t: f32) -> Point { (a.0 + (b.0-a.0)*t, a.1 + (b.1-a.1)*t) }
fn disk(c: &mut Canvas, p: Point, r: f32, color: u32) { c.ellipse(p.0, p.1, r, r, color); }

fn tail(c: &mut Canvas, s: &Skeleton, k: &Coat) {
    let points = s.tail.map(xy);
    let base = match k.kind { 3 | 4 | 6 => k.stripe, _ => k.shade };
    let width = match k.kind { 2 | 5 => 12., 6 => 14., _ => 10.5 };
    c.line(&points, width, base);
    if matches!(k.kind, 0 | 5) {
        for i in [1, 3, 5] {
            let mid = mix(points[i], points[i+1], 0.35);
            disk(c, mid, width*0.50, k.stripe);
        }
    }
    if matches!(k.kind, 0 | 4 | 5) {
        c.line(&[mix(points[7], points[8], 0.55), points[8]], width, k.bib);
    }
}

fn leg(c: &mut Canvas, b: &Leg, k: &Coat, far: bool) {
    let (root, knee, foot) = (xy(b.root), xy(b.knee), xy(b.foot));
    let width = match k.kind { 2 | 6 => 14.5, 3 => 11., _ => 13. };
    let fur = if far && k.kind != 4 { k.shade } else { k.fur };
    c.line(&[root, knee, foot], width, fur);
    let toes = match k.kind { 1 | 2 => fur, 3 => k.stripe, _ => k.bib };
    if matches!(k.kind, 3 | 6) {
        c.line(&[mix(knee, foot, 0.36), foot], width - 0.2, k.stripe);
    }
    let r = width * 0.5 + 1.;
    if b.pad < 0.2 {
        c.ellipse(foot.0, foot.1, r, r*0.86, toes);
    } else {
        disk(c, foot, r+0.5, toes);
        c.ellipse(foot.0, foot.1+1.8, 3.9*b.pad, 2.9*b.pad, 0xe97484);
        for u in [-1., 0., 1.] {
            disk(c, (foot.0 + 3.8*u, foot.1-4.1+1.3*u*u), 1.56*b.pad, k.inner);
        }
    }
}

fn torso(c: &mut Canvas, s: &Skeleton, k: &Coat) {
    let (back, chest) = (xy(s.pelvis), xy(s.chest));
    let axis = mix(back, chest, 0.5);
    let width = match k.kind { 2 => 22., 3 => 18., 6 => 21.5, _ => 20. } + 1.3*s.yaw.sin().abs() - 1.8*s.down;
    let (sn, cs) = s.roll.sin_cos();
    let offset = |p: Point, a: f32, b: f32| (p.0 + a*cs - b*sn, p.1 + a*sn + b*cs);
    c.line(&[back, chest], width*2., k.fur);
    disk(c, back, width + 1.5, k.fur);
    disk(c, chest, width + s.sit, k.fur);
    // 颈部跟胸和颅骨共同运动，蹦跳时不露缝。
    c.line(&[chest, mix(chest, xy(s.head), 0.72)], width*1.46, k.fur);
    let up = -(width-7.);
    if k.kind == 4 {
        disk(c, offset(back, 0., -7.), 11.5, k.shade);
        disk(c, offset(mix(back, chest, 0.75), 0., -9.), 9., k.stripe);
    } else if matches!(k.kind, 0 | 5) {
        for t in [0.1, 0.48] {
            let p = mix(back, chest, t);
            c.line(&[offset(p, 0., up-2.), offset(p, 0., up+4.)], 5., k.stripe);
        }
    } else if k.kind == 3 {
        disk(c, offset(back, 0., -7.), 10., k.shade);
    }
    let front = ((s.chest.z-s.pelvis.z)/25. + 0.68).clamp(0., 1.);
    let belly = mix(axis, chest, 0.65);
    if front > 0.02 {
        disk(c, offset(belly, 0., 5.), (12.+4.*s.sit)*front, k.bib);
        if k.kind == 6 {
            for u in -2..=2 {
                disk(c, offset(chest, u as f32*6., 9.-(u as f32).abs()*2.), 6.5*front, k.bib);
            }
        }
        let neck = offset(mix(chest, xy(s.head), 0.35), 0., 8.-3.*s.down);
        disk(c, neck, 4.3*front, k.ink);
        disk(c, neck, 3.1*front, 0xffce54);
        disk(c, offset(neck, -0.8, -0.8), 1.1*front, 0xfffcdf);
    }
}

fn effects(c: &mut Canvas, s: &Skeleton, state: u8, phase: f32, k: &Coat) {
    let (x, y) = xy(s.head);
    let t = phase*TAU;
    match state {
        11 => {
            for p in [phase, (phase+0.5).fract()] {
                let px = (x + 24. + 5.*p).min(109.);
                let py = (y - 30. - 26.*p).max(6.);
                let r = 4. + 6.*p;
                c.line(&[(px,py), (px+r,py), (px,py+r), (px+r,py+r)], 2., 0x54828a);
            }
        }
        13 => {
            for i in 0..8 {
                let a = t + i as f32 * TAU/8.;
                let p = ((x+32.).min(108.) + 9.*a.cos(), (y-34.).max(15.) + 9.*a.sin());
                disk(c, p, 3.1-0.23*i as f32, if i == 0 { 0xffb549 } else { 0x42838e });
            }
        }
        15 | 16 if (0.08..0.88).contains(&phase) => {
            let r = 5.*(phase*std::f32::consts::PI).sin();
            let (px,py) = ((x+35.).min(115.),(y-23.-phase*18.).max(11.));
            let mut pts = [(0.,0.); 24];
            for (i,p) in pts.iter_mut().enumerate() {
                let a = TAU * i as f32/24.;
                *p = (px + r*a.sin().powi(3), py-r*(13.*a.cos()-5.*(2.*a).cos()-2.*(3.*a).cos()-(4.*a).cos())/16.);
            }
            c.polygon(&pts, 0xf67b88);
        }
        14 if phase >= 0.66 => {
            for i in 0..3 {
                let a = t*2.+TAU*i as f32/3.;
                let (u,v) = (x.clamp(30.,98.)+23.*a.sin(), (y-33.).max(16.)+8.*a.cos());
                c.polygon(&[(u,v-5.),(u+1.6,v-1.),(u+4.,v),(u+1.6,v+1.),
                            (u,v+5.),(u-1.6,v+1.),(u-4.,v),(u-1.6,v-1.)], 0xffc247);
            }
        }
        2..=4 if (0.2..0.8).contains(&phase) => {
            for b in &s.legs[..2] {
                if b.pad < 0.6 { continue; }
                let u = b.foot.x.clamp(6.,122.);
                let v = (b.foot.y-13.).max(6.);
                c.polygon(&[(u,v-3.),(u+2.5,v),(u,v+3.),(u-2.5,v)], k.light);
            }
        }
        _ => {}
    }
}

/// 远腿/尾 → 身体 → 近腿/头。耳朵和胡须在面部自己的局部平面内作投影。
pub fn draw<'a>(c: &'a mut Canvas, s: &Skeleton, state: u8, phase: f32, k: &Coat) -> &'a [u8] {
    c.clear();
    let mut order = [0, 1, 2, 3];
    let depth = |i: usize| {
        let b = s.legs[i];
        (b.root.z + b.knee.z + b.foot.z) / 3.
    };
    order.sort_by(|&i, &j| depth(i).total_cmp(&depth(j)));
    let face = |c: &mut Canvas| face::draw(c, xy(s.head), s.head_yaw, s.tilt + s.roll,
        s.ears, s.blink, s.mouth, state, k);
    let mid = (s.chest.z + s.pelvis.z)*0.5;
    let back_view = s.head.z < mid-8.;
    let tail_front = s.tail[4].z > mid+4.;
    if !tail_front { tail(c, s, k); }
    if back_view { face(c); }
    for i in order {
        if depth(i) < mid && s.legs[i].pad < 0.15 { leg(c, &s.legs[i], k, true); }
    }
    torso(c, s, k);
    for i in order {
        if depth(i) >= mid && s.legs[i].pad < 0.15 { leg(c, &s.legs[i], k, false); }
    }
    if !back_view { face(c); }
    if tail_front { tail(c, s, k); }
    for i in order {
        if s.legs[i].pad >= 0.15 { leg(c, &s.legs[i], k, false); }
    }
    effects(c, s, state, phase, k);
    c.finish(k.ink)
}
