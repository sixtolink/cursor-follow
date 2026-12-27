//! 用运行时关节投影生成矢量图。所有部件共用一张画布，合成后只描一次轮廓。
use crate::{canvas::Canvas, face, rig::{Joint, Leg, Skeleton}};
use std::f32::consts::TAU;

#[derive(Clone, Copy)]
pub struct Coat {
    pub name: &'static str, pub kind: u8,
    pub fur: u32, pub light: u32, pub shade: u32, pub stripe: u32, pub bib: u32, pub ink: u32, pub iris: u32, pub inner: u32,
}

// 下标写入 ini，也作为网页选色编号。新增品种只追加。
pub const LI_HUA: u8 = 7;
pub const MAINE_COON: u8 = 8;
pub const COATS: [Coat; 9] = [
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
    Coat { name: "狸花猫", kind: LI_HUA,
        fur: 0xb8895c, light: 0xe5b978, shade: 0x896044, stripe: 0x503532,
        bib: 0xffe4b7, ink: 0x35262a, iris: 0x78ad49, inner: 0xf39a86 },
    Coat { name: "缅因猫", kind: MAINE_COON,
        fur: 0x626777, light: 0xadb3bf, shade: 0x494b5e, stripe: 0x343447,
        bib: 0xfff2d8, ink: 0x242132, iris: 0xf6b438, inner: 0xef9b9d },
];

pub fn coat(id: i32) -> &'static Coat { COATS.get(id as usize).unwrap_or(&COATS[0]) }

type Point = (f32, f32);
fn xy(p: Joint) -> Point { (p.x, p.y) }
fn mix(a: Point, b: Point, t: f32) -> Point { (a.0 + (b.0-a.0)*t, a.1 + (b.1-a.1)*t) }
fn disk(c: &mut Canvas, p: Point, r: f32, color: u32) { c.ellipse(p.0, p.1, r, r, color); }

// 用胸、胯、头的近侧曲面判断遮挡。同一节尾巴可以只露出一部分。
pub fn occluded(s: &Skeleton, x: f32, y: f32, z: f32) -> bool {
    let covers = |p: Joint, rx: f32, ry: f32, rz: f32| {
        let dx = (x-p.x)/rx;
        let dy = (y-p.y)/ry;
        let dz = (z-p.z).max(0.)/rz;
        dx*dx + dy*dy + dz*dz < 1.
    };
    // 头的轮廓在正投影中较扁；远侧尾尖不能穿过脸、眼睛和耳朵。
    covers(s.head, 36., 33., 25.) || covers(s.chest, 24., 24., 20.)
        || covers(s.pelvis, 25., 24., 21.)
}

fn tail(c: &mut Canvas, s: &Skeleton, k: &Coat) {
    let mut order = [0,1,2,3,4,5,6,7];
    let depth = |i: usize| s.tail[i].z + s.tail[i+1].z;
    order.sort_by(|&i,&j| depth(i).total_cmp(&depth(j)));
    let width = match k.kind { 2 | 5 => 6., _ => 5.25 };
    let radius = |i: usize| match k.kind {
        6 => [4.8,6.3,8.7,10.,10.4,10.,9.5,8.4,6.1][i],
        MAINE_COON => [6.,8.,10.,11.,11.5,11.,10.,8.4,5.8][i],
        _ => width,
    };
    for i in order {
        let (a,b) = (s.tail[i], s.tail[i+1]);
        let (dx,dy) = (b.x-a.x, b.y-a.y);
        let len2 = (dx*dx + dy*dy).max(0.001);
        let (r0,r1) = (radius(i), radius(i+1));
        let length = len2.sqrt();
        let r = f32::max(r0,r1);
        let min = (a.x.min(b.x)-r, a.y.min(b.y)-r);
        let max = (a.x.max(b.x)+r, a.y.max(b.y)+r);
        c.shade(min, max, |x,y,covered| {
            let t = ((x-a.x)*dx + (y-a.y)*dy)/len2;
            // 相邻段只在外弯补圆角，避免每个圆头都盖住下一节的毛色。
            if t > 1. && i < 7 {
                let q = s.tail[i+2];
                if (x-b.x)*(q.x-b.x)+(y-b.y)*(q.y-b.y) > 0. { return None; }
            }
            if t < 0. && i > 0 {
                let q = s.tail[i-1];
                if (x-a.x)*(q.x-a.x)+(y-a.y)*(q.y-a.y) > 0. { return None; }
            }
            let t = t.clamp(0.,1.);
            let (u,v) = (x-a.x-dx*t, y-a.y-dy*t);
            let along = i as f32 + t;
            let r = r0 + (r1-r0)*t;
            let dz2 = r*r - u*u - v*v;
            if dz2 < 0. { return None; }
            if covered && occluded(s,x,y,a.z+(b.z-a.z)*t+dz2.sqrt()) { return None; }
            let color = match k.kind {
                LI_HUA if along > 6.9 || along % 1.85 < 0.76 => k.stripe,
                LI_HUA => k.fur,
                MAINE_COON if along > 7.1 => k.light,
                MAINE_COON if (dx*v-dy*u) > 0.38*r*length => k.fur,
                MAINE_COON if along < 2.5 => k.stripe,
                0 | 4 | 5 if along > 7.25 => k.bib,
                0 | 5 if (1.1..6.).contains(&along) && along % 2. > 1. => k.stripe,
                6 if (3.1..7.7).contains(&along) && length > 1.
                    && ((dx*v-dy*u)/length - 0.49*r).abs() < 1.9 => 0xa88c89,
                3 | 4 | 6 => k.stripe,
                _ => k.shade,
            };
            Some(color)
        });
    }
}

fn leg(c: &mut Canvas, b: &Leg, k: &Coat, far: bool, fore: bool) {
    let (root, knee, ankle, foot) = (xy(b.root), xy(b.knee), xy(b.hock), xy(b.foot));
    let width = match k.kind { 2 | 6 => 13., 3 => 10.5, MAINE_COON => 14., _ => 12. };
    let fur = if far && k.kind != 4 { k.shade } else { k.fur };
    // 后腿根包成圆胯，向腕跗收细。爪垫只在真正抬掌时朝外。
    if !fore {
        c.line(&[root,mix(root,knee,0.58)], width*1.82, fur);
    }
    c.line(&[root,knee], if fore {width*1.13} else {width*1.32},fur);
    c.line(&[knee,ankle,foot], width*0.84,fur);
    let toes = match k.kind { 1 | 2 => fur, 3 => k.stripe, LI_HUA => k.light, _ => k.bib };
    if k.kind == LI_HUA {
        // 跟着前臂和后跗转动的横纹。
        let (dx,dy) = (ankle.0-knee.0, ankle.1-knee.1);
        let scale = 3.5 / dx.hypot(dy).max(5.);
        for t in [0.13, 0.58] {
            let (x,y) = mix(knee,ankle,t);
            c.line(&[(x-dy*scale,y+dx*scale),(x+dy*scale,y-dx*scale)], 2.7, k.stripe);
        }
    }
    if matches!(k.kind, 3 | 6) {
        c.line(&[mix(knee,ankle,0.48),ankle,foot], width*0.85,k.stripe);
    }
    let r = width * 0.5 + 1.2;
    if b.pad < 0.2 {
        c.ellipse(foot.0, foot.1, r*1.06, r*0.82, toes);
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
    let width = match k.kind { 2 => 22., 3 => 18., 6 => 21.5, MAINE_COON => 22.5, _ => 20. } + 1.3*s.yaw.sin().abs() - 1.8*s.down;
    let (sn, cs) = s.roll.sin_cos();
    let offset = |p: Point, a: f32, b: f32| (p.0 + a*cs - b*sn, p.1 + a*sn + b*cs);
    c.line(&[back, chest], width*2., k.fur);
    disk(c, back, width + 1.5, k.fur);
    disk(c, chest, width + s.sit, k.fur);
    // 颈部跟胸和颅骨共同运动，蹦跳时不露缝。
    c.line(&[chest, mix(chest, xy(s.head), 0.72)], width*1.46, k.fur);
    let up = -(width-7.);
    if k.kind == LI_HUA {
        // 深色脊线和向腹侧变尖的鱼骨纹随脊柱缩短，正背面保留两侧条纹。
        let side = s.yaw.cos();
        c.line(&[offset(back,0.,up-2.),offset(chest,0.,up-2.)],4.5,k.stripe);
        for t in [-0.28, 0.04, 0.38, 0.72] {
            let p = mix(back, chest, t);
            c.polygon(&[(-3.,up-2.), (3.,up-1.), (1.,-8.), (-3.,3.), (-4.,-6.)]
                .map(|(x,y)| offset(p,side*x,y)), k.stripe);
        }
    } else if k.kind == 4 {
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
        if k.kind == MAINE_COON {
            let center = mix(chest,xy(s.head),0.18);
            for (scale,color) in [(1.,k.light),(0.75,k.bib)] {
                let mane = [(-22.,-10.),(-26.,6.),(-19.,3.),(-20.,16.),(-13.,12.),
                    (-10.,23.),(-6.,19.),(0.,28.),(6.,19.),(10.,23.),(13.,12.),
                    (20.,16.),(19.,3.),(26.,6.),(22.,-10.)];
                c.polygon(&mane.map(|(x,y)| offset(center, x*scale*front,
                    y*scale*front*(1.-0.55*s.down))),color);
            }
        } else if k.kind == 6 {
            // 顺肩部向两侧展开，再在胸口收成柔软的尖。
            let center = mix(chest,xy(s.head),0.14);
            let length = (1.-0.45*s.down)*front;
            let collar = [(-21.,-7.),(-18.,3.),(-22.,9.),(-15.,8.),(-15.,15.),
                (-9.,13.),(-6.,20.),(0.,17.),(5.,21.),(10.,13.),(15.,15.),
                (15.,8.),(21.,9.),(18.,2.),(20.,-7.)];
            c.polygon(&collar.map(|(x,y)| offset(center,x*front,y*length)), k.bib);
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
        14 if (1./3.0..0.96).contains(&phase) => {
            for i in 0..3 {
                let a = t*4.+TAU*i as f32/3.;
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

/// 远腿 → 身体 → 近腿/头 → 按曲面深度裁切尾链 → 举起的爪。
pub fn draw<'a>(c: &'a mut Canvas, s: &Skeleton, state: u8, phase: f32, k: &Coat) -> &'a [u8] {
    c.clear();
    let mut order = [0, 1, 2, 3];
    let depth = |i: usize| {
        let b = s.legs[i];
        (b.root.z + b.knee.z + b.hock.z + b.foot.z) / 4.
    };
    order.sort_by(|&i, &j| depth(i).total_cmp(&depth(j)));
    let face = |c: &mut Canvas| face::draw(c, xy(s.head), s.head_yaw, s.tilt + s.roll,
        s.ears, s.blink, s.mouth, state, k);
    let mid = (s.chest.z + s.pelvis.z)*0.5;
    let back_view = s.head.z < mid-8.;
    // 坐卧时后跗和脚掌藏在臀毛下面，不在侧腹上留下孤立的白圆点。
    let tucked = |i| i >= 2 && (s.sit > 0.6 || s.down > 0.6);
    if back_view { face(c); }
    for i in order {
        if (depth(i) < mid || tucked(i)) && s.legs[i].pad < 0.15 { leg(c, &s.legs[i], k, true, i<2); }
    }
    torso(c, s, k);
    for i in order {
        if depth(i) >= mid && !tucked(i) && s.legs[i].pad < 0.15 { leg(c, &s.legs[i], k, false, i<2); }
    }
    if !back_view { face(c); }
    tail(c, s, k);
    for i in order {
        if s.legs[i].pad >= 0.15 { leg(c, &s.legs[i], k, false, i<2); }
    }
    if let Some(lap) = s.greeting {
        effects(c, s, 15, lap, k);
    } else {
        effects(c, s, state, phase, k);
    }
    c.finish(k.ink)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig::Rig;

    #[test]
    fn tail_can_wrap_across_the_hip_without_painting_through_the_face() {
        let mut s = Rig::default().sample(0,8,0.,0.);
        let h = s.head;
        let p = s.pelvis;
        assert!(occluded(&s,h.x,h.y,h.z-1.));
        assert!(occluded(&s,p.x,p.y,p.z+8.));
        assert!(!occluded(&s,p.x,p.y,p.z+30.));
        let mut canvas = Canvas::new(128);
        let k = &COATS[6];
        let index = |j: Joint| (j.y as usize*128 + j.x as usize)*4;
        let initial = draw(&mut canvas,&s,8,0.,k).to_vec();
        for (i,t) in s.tail.iter_mut().enumerate() {
            let u = i as f32/8.;
            *t = Joint { x: h.x + u*(p.x-h.x), y: h.y + u*(p.y-h.y), z: -30.+65.*u };
        }
        let second = draw(&mut canvas,&s,8,0.,k);
        let (a,b) = (index(h), index(p));
        assert_eq!(&initial[a..a+4], &second[a..a+4]);
        assert_ne!(&initial[b..b+4], &second[b..b+4]);
    }

    #[test]
    fn new_coats_fit_in_the_smallest_canvas_during_motion() {
        let mut c = Canvas::new(64);
        for kind in [LI_HUA, MAINE_COON] {
            for state in [0, 2, 8, 14, 17, 18, 20] {
                for i in 0..12 {
                    let phase = i as f32 / 12.;
                    let s = Rig::default().sample(i*67,state,phase,phase*TAU);
                    let img = draw(&mut c,&s,state,phase,coat(kind.into()));
                    for x in 0..64 {
                        for edge in [x, x*64, x*64+63, 63*64+x] {
                            assert!(img[edge*4+3] < 210, "coat {kind}, state {state}, phase {phase}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn dizzy_longhair_has_clearance_at_the_outer_cheek() {
        let mut c = Canvas::new(64);
        for i in [93, 94, 95] {
            let phase = ((i*13)%41) as f32/41.;
            let s = Rig::default().sample(i*67,14,phase,0.44*i as f32);
            let img = draw(&mut c,&s,14,phase,&COATS[6]);
            assert!((0..64).all(|y| img[(y*64+63)*4+3] < 200));
        }
    }
}
