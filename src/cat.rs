//! 用运行时关节投影生成矢量图。所有部件共用一张画布，合成后只描一次轮廓。
use crate::{canvas::Canvas, face, rig::{Joint, Leg, Skeleton}};
use std::f32::consts::TAU;

#[path = "coat_catalog.rs"]
mod catalog;
pub use catalog::*;

pub const LI_HUA: u8 = 7;
pub const MAINE_COON: u8 = 8;
pub const GOLDEN_SHADED: u8 = 9;
pub const DEVON_REX: u8 = 10;
pub const ABYSSINIAN: u8 = 11;
pub const MUNCHKIN: u8 = 12;
pub const COW_CAT: u8 = 13;

impl Coat {
    // 让蜂蜜金占据大半个过渡区，最深的焦糖色留给毛尖。
    pub(crate) fn toasted(&self, t: f32) -> u32 {
        let t = t.clamp(0.,1.);
        if t < 0.27 { face::mix(self.bib,self.light,t/0.27) }
        else if t < 0.57 { face::mix(self.light,self.fur,(t-0.27)/0.30) }
        else if t < 0.83 { face::mix(self.fur,self.shade,(t-0.57)/0.26) }
        else { face::mix(self.shade,self.stripe,(t-0.83)/(1.-0.83)) }
    }

    // 金渐层需要较细的色阶，避免大面积的暖色渐变出现断层。其余品种保留原调色板。
    pub(crate) fn palette(&self, color: impl Fn(f32) -> u32) -> impl Fn(f32) -> u32 {
        let mut tones = [0; 128];
        let steps = if self.kind == GOLDEN_SHADED { 127 } else { 47 };
        for (i, shade) in tones[..=steps].iter_mut().enumerate() {
            let t = i as f32 / steps as f32;
            *shade = if self.kind == GOLDEN_SHADED { self.toasted(t) } else { color(t) };
        }
        move |t: f32| tones[(t.clamp(0.,1.)*steps as f32) as usize]
    }
}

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
    let radius = |i: usize| match k.kind {
        2 | 5 | MUNCHKIN => 6.,
        GOLDEN_SHADED => [5.8,6.4,6.8,7.1,7.4,7.5,7.4,7.,6.4][i],
        6 => [4.8,6.3,8.7,10.,10.4,10.,9.5,8.4,6.1][i],
        MAINE_COON => [6.,8.,10.,11.,11.5,11.,10.,8.4,5.8][i],
        DEVON_REX => 4.5 - 0.23*i as f32,
        ABYSSINIAN => 5.3 - 0.22*i as f32,
        _ => 5.25,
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
            if covered.is_some() && occluded(s,x,y,a.z+(b.z-a.z)*t+dz2.sqrt()) { return None; }
            let color = match k.kind {
                LI_HUA if along > 6.9 || along % 1.85 < 0.76 => k.stripe,
                LI_HUA => k.fur,
                MAINE_COON if along > 7.1 => k.light,
                MAINE_COON if (dx*v-dy*u) > 0.38*r*length => k.fur,
                MAINE_COON if along < 2.5 => k.stripe,
                GOLDEN_SHADED => k.toasted(0.50 + 0.50*(along/8.).powi(3) - 0.12*v/r + 0.05*u/r),
                DEVON_REX if along > 6.8 => k.stripe,
                ABYSSINIAN => face::mix(k.fur,k.stripe,((along-3.5)/3.).clamp(0.,1.)),
                MUNCHKIN if along > 7. || along % 2. < 0.7 => k.stripe,
                MUNCHKIN => k.fur,
                0 | 4 | 5 if along > 7.25 => k.bib,
                0 | 5 if (1.1..6.).contains(&along) && along % 2. > 1. => k.stripe,
                6 if (3.1..7.7).contains(&along) && length > 1.
                    && ((dx*v-dy*u)/length - 0.49*r).abs() < 1.9 => 0xa88c89,
                3 | 4 | 6 | COW_CAT => k.stripe,
                _ => k.shade,
            };
            let shade = (0.18*(v/r+0.45*u/r) - 0.035).clamp(0.,0.21);
            Some(face::mix(color, k.ink, shade))
        });
    }
}

// 两个关节圆沿外公切线相连。看向镜头的短肢段投影可能完全重合。
fn taper(c: &mut Canvas, a: Point, b: Point, r: f32, q: f32, color: u32) {
    disk(c, a, r, color);
    disk(c, b, q, color);
    let (x,y) = (b.0-a.0, b.1-a.1);
    let d = x*x + y*y;
    if d <= (r-q)*(r-q) { return; }
    let n = (d - (r-q)*(r-q)).sqrt();
    let edge = |sign: f32| ((x*(r-q) - sign*y*n)/d, (y*(r-q) + sign*x*n)/d);
    let point = |p: Point, rad, (u,v): Point| (p.0+rad*u, p.1+rad*v);
    let (u,v) = (edge(1.),edge(-1.));
    c.polygon(&[point(a,r,u),point(b,q,u),point(b,q,v),point(a,r,v)],color);
}

fn leg_color(k: &Coat, far: f32) -> u32 {
    if k.kind == GOLDEN_SHADED { return k.toasted(0.22+0.26*far); }
    let dark = if k.kind == 4 { face::mix(k.fur,k.ink,0.21) } else { k.shade };
    face::mix(k.fur, dark, far)
}

fn leg(c: &mut Canvas, b: &Leg, k: &Coat, far: f32, base: Joint) {
    // 从胸胯内侧起笔，根部的轮廓完全藏进身体。用膝肘控制曲率，
    // 从肩到脚腕连续收细，避免抬腿时出现凸出的关节球。
    let root = mix(xy(base), xy(b.root), 0.20);
    let knee = mix(xy(base), xy(b.knee), 0.70);
    let (ankle, foot) = (xy(b.hock), xy(b.foot));
    let width = k.leg;
    let fur = leg_color(k, far);
    let mut last = root;
    let mut radius = width*0.92;
    for i in 1..=4 {
        let t = i as f32/4.;
        let point = mix(mix(root,knee,t),mix(knee,ankle,t),t);
        let r = width*(0.50 + 0.42*(1.-t).powi(2));
        taper(c,last,point,radius,r,fur);
        last = point;
        radius = r;
    }
    taper(c,ankle,foot,width*0.50,width*0.53,fur);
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
        c.line(&[mix(knee,ankle,0.48),ankle,foot], width*1.02,k.stripe);
    }
    paw(c,b,k,far);
}

fn paw(c: &mut Canvas, b: &Leg, k: &Coat, far: f32) {
    let (ankle, foot) = (xy(b.hock), xy(b.foot));
    let width = k.leg;
    let sock = match k.kind { 1 | 2 => leg_color(k, far), 3 => k.stripe, LI_HUA => k.light, ABYSSINIAN => k.shade, _ => k.bib };
    let toes = face::mix(sock, k.ink, 0.10*far);
    let r = width * 0.5 + 1.2;
    if b.pad < 0.2 {
        // 袜口连到掌背，趾尖只用两道短弧分开。
        taper(c,mix(ankle,foot,0.58),foot,width*0.48,r*0.80,toes);
        c.ellipse(foot.0,foot.1-0.65,r*1.16,r*0.83,toes);
        for offset in [-0.60,0.,0.60] {
            c.ellipse(foot.0+offset*r,foot.1+r*(0.33-0.22*offset*offset),r*0.48,r*0.51,toes);
        }
        let crease = face::mix(toes,k.ink,0.38);
        for side in [-1.,1.] {
            let x = foot.0+side*r*0.31;
            c.line(&[(x,foot.1+r*0.70),(x-side*0.28,foot.1+r*0.53),
                (x+side*0.14,foot.1+r*0.36)],1.,crease);
        }
    } else {
        disk(c, foot, r+0.5, toes);
        c.ellipse(foot.0, foot.1+1.8, 3.9*b.pad, 2.9*b.pad, 0xe97484);
        for u in [-1., 0., 1.] {
            disk(c, (foot.0 + 3.8*u, foot.1-4.1+1.3*u*u), 1.56*b.pad, k.inner);
        }
    }
}

// 胸、腰、臀三个曲面平滑相接。混合的是厚度平方，交界处只有一条轮廓。
// 返回合并后的厚度与第二个曲面的权重，同时用于法线插值。
fn join(a: f32, b: f32, band: f32) -> (f32, f32) {
    let t = (0.5 + 0.5*(b-a)/band).clamp(0.,1.);
    (a + (b-a)*t + band*t*(1.-t),t)
}

fn back_fur(c: &mut Canvas, s: &Skeleton, k: &Coat, r: f32) {
    let (a,b) = (s.pelvis,s.chest);
    let (x,y,z) = (b.x-a.x,b.y-a.y,b.z-a.z);
    let span = (x*x + y*y).max(0.001);
    let inv = 1./span;
    let length = (span + z*z).sqrt();
    let (wx,wy) = (s.waist.x-a.x,s.waist.y-a.y);
    let rump = r + 3.6 - 1.5*s.down - 1.5*s.sit;
    let belly = r + 0.4;
    let shoulder = r + 0.4;
    let band = r*r*0.73;
    let (sn,cs) = s.roll.sin_cos();
    let (sp,cp) = Skeleton::elevation(s.view);
    let shade = if k.kind == 4 {face::mix(k.fur,k.ink,0.18)} else {k.shade};
    let tone_color = k.palette(|t| {
        if t < 0.62 { face::mix(shade,k.fur,t/0.62) }
        else { face::mix(k.fur,k.light,(t-0.62)*1.45) }
    });
    let side = s.yaw.cos().abs();
    let extent = rump + 3.;
    let min = (a.x.min(b.x).min(s.waist.x)-extent,a.y.min(b.y).min(s.waist.y)-extent);
    let max = (a.x.max(b.x).max(s.waist.x)+extent,a.y.max(b.y).max(s.waist.y)+extent);
    c.shade(min, max, |px,py,_| {
        let (dx,dy) = (px-a.x,py-a.y);
        let hip = rump*rump - dx*dx - dy*dy;
        let mid = belly*belly - (dx-wx).powi(2) - (dy-wy).powi(2);
        let chest = shoulder*shoulder - (dx-x).powi(2) - (dy-y).powi(2);
        let (lower,u) = join(hip,mid,band);
        let (depth,v) = join(lower,chest,band);
        if depth <= 0. { return None; }
        let d = depth.sqrt();
        let nx = dx - u*(1.-v)*wx - v*x;
        let ny = dy - u*(1.-v)*wy - v*y;
        let norm = 1./(nx*nx + ny*ny + depth).sqrt();
        let (nx,ny,nz) = (nx*norm,ny*norm,d*norm);
        let t = ((dx*x+dy*y)*inv).clamp(0.,1.);
        let along = (dx*x + dy*y + (z*t + d)*z) / length;
        let up = cp*(sn*nx - cs*ny) + sp*nz;
        let light = 0.55 - 0.09*nx - 0.18*ny + 0.18*nz;
        // 背部着色跟随脊柱翻转，两侧和腹部留浅色。
        let tone = if k.kind == GOLDEN_SHADED {
            let ridge = up.max(0.).powi(6);
            let highlight = (1.-2.4*(nx+0.45).powi(2)-3.6*(up-0.66).powi(2)).max(0.);
            // 交错的浅短毛贴在躯干曲面上，沿脊柱和肋侧移动。
            let row = 12.*up + 0.05*along;
            let pitch = along*0.25 + 0.37*row.floor();
            let tip = (1.-3.8*(pitch-pitch.round()).abs()-3.2*(row.fract()-0.5).abs()).max(0.);
            let tips = 0.064*tip*up.max(0.)*(1.-ridge)*side;
            0.32 + 0.50*up + 0.085*ridge + 0.03*nx - 0.075*highlight - tips
        } else { light };
        let fur = tone_color(tone);
        let bar = |center: f32, width: f32| (along - center - 6.*(1.-up)).abs() < width;
        Some(match k.kind {
            ABYSSINIAN => {
                // 深色背线和短毛的深浅毛尖都随脊柱运动，避免屏幕坐标噪点。
                let ridge = up.max(0.).powi(12);
                let row = (18.*up).floor();
                let ticks = (along*0.29 + row*0.61).fract().abs();
                let tip = (1.-(ticks-0.5).abs()*4.).max(0.);
                face::mix(fur,k.stripe,0.55*ridge + 0.21*tip)
            }
            DEVON_REX if up > 0. => {
                // 沿脊柱排布短卷毛，一明一暗两道弧随躯干一起转动。
                let wave = along + 2.5*(9.*up).cos();
                let fold = (wave + 5.5).rem_euclid(11.) - 5.5;
                let depth = (up*2.).min(1.) * (1.-fold.abs()/3.).max(0.);
                face::mix(fur,if fold < 0. { k.light } else { k.stripe },0.65*depth)
            }
            0 | 5 if up > 0.24 && (bar(-4., 3.7*up) || bar(7., 3.1*up)) => k.stripe,
            LI_HUA if up > 0.98 || (up > -0.12 &&
                [-8.,1.,10.,19.].iter().any(|&v| bar(v, 1.1+1.9*up))) => k.stripe,
            4 if (along-19.).powi(2) + 420.*(1.-up) < 110. => k.stripe,
            3 | 4 if along*along + 410.*(1.-up) < 200. => k.shade,
            _ => fur,
        })
    });
}

// 围巾在垂直于颈部的平面里绕一圈。先撤销翻滚，再投影回画布。
fn scarf(c: &mut Canvas, s: &Skeleton) {
    let (sn,cs) = s.roll.sin_cos();
    let (sp,cp) = Skeleton::elevation(s.view);
    let (x,y,z) = (s.head.x-s.chest.x, s.head.y-s.chest.y, s.head.z-s.chest.z);
    let (x,y) = (cs*x+sn*y, cs*y-sn*x);
    // 还原颈部的水平朝向。头先于身体转动时，领口仍贴着脖子。
    let forward = y*sp+z*cp;
    let reach = x.hypot(forward).max(0.001);
    let (side,front) = (-x/reach,forward/reach);
    // 颈轴与肩宽方向叉乘，得到从颈心朝喉咙的方向。
    let right = (front, side*sp, side*cp);
    let (a,b,d) = (y*right.2-z*right.1, z*right.0-x*right.2, x*right.1-y*right.0);
    let span = (a*a+b*b+d*d).sqrt().max(0.001);
    let chin = (a/span,b/span,d/span);
    let center = mix(xy(s.chest),xy(s.head),0.07);
    let point = |u:f32,v:f32| (center.0+cs*u-sn*v,center.1+sn*u+cs*v);
    let red = 0xc21d38;
    let shadow = 0x861731;
    let gold = 0xffd575;
    // 迎面走跑时头胸重叠，围巾向两肩铺开，后领藏在脑后。
    let overhead = ((z/span-0.74)/0.26).clamp(0.,1.)*(1.-s.down);
    let mut ring = [(0.,0.,0.); 25];
    for (i,p) in ring.iter_mut().enumerate() {
        let (u,v) = (TAU*i as f32/24.).sin_cos();
        *p = ((u*right.0+v*chin.0)*(1.+0.44*overhead),
              (u*right.1+v*chin.1)*(1.-0.12*overhead),u*right.2+v*chin.2);
    }
    let band = |r:f32,t:f32| ring.map(|(u,v,_)| point(r*u+t*x,r*v+t*y+8.*overhead));
    // 斜搭的围巾末端和吊牌共用一个结。转到远侧或趴下时逐渐收进颈下。
    let (u,v) = (0.78*side-0.12).sin_cos();
    let depth = u*right.2+v*chin.2;
    let drape = ((depth-0.14)*1.7).clamp(0.,1.)*(1.-s.down)*(1.-s.head_yaw.sin()).clamp(0.,1.);
    let knot = mix((x,y-8.),(17.*(u*right.0+v*chin.0),17.*(u*right.1+v*chin.1)),drape);
    let cloth = |x:f32,y:f32| point(knot.0+x-0.27*y,knot.1+y);
    if drape > 0. {
        let hem = |w:f32,h:f32| [cloth(-w,0.),cloth(w,0.),cloth(w,h-1.),cloth(-w,h)];
        for x in [-5.,-2.,1.,4.] {
            c.line(&[cloth(x,13.),cloth(x-0.4,17.-0.10*x)],2.1,red);
        }
        c.polygon(&hem(6.8,15.2),shadow);
        c.polygon(&hem(5.9,14.2),red);
        for x in [-4.,-1.,2.,5.] {
            c.line(&[cloth(x,2.),cloth(x,13.-0.10*x)],1.1,0xe3434d);
        }
        c.line(&[cloth(-5.,12.),cloth(5.,11.)],1.35,gold);
    }
    c.line(&band(19.2,0.),14.,shadow);
    c.line(&band(19.,0.045),12.,red);
    c.line(&band(17.,0.12),3.2,0xe74350);
    c.line(&band(21.,-0.065),1.65,0x9b1233);
    // 针脚只沿近侧排布，侧边顺着弧度收窄。
    let seam = band(19.,0.05);
    let edge = band(20.,-0.04);
    for i in 0..24 {
        let width = (ring[i].2*2.).clamp(0.,1.4);
        c.line(&[seam[i],mix(edge[i],edge[i+1],0.38)],width,0xe74350);
    }
    if drape > 0. {
        let tag = |u:f32,v:f32| point(knot.0+4.5+u+0.16*v,knot.1+v-0.16*u);
        lucky_tag(c,tag);
    }
}

fn lucky_tag(c: &mut Canvas, tag: impl Fn(f32,f32) -> Point) {
    let plaque = |w:f32,h:f32| {
        let top = 9.-h;
        let bot = 9.+h;
        [tag(-w+2.,top),tag(w-2.,top),tag(w,top+2.),tag(w,bot-2.),
         tag(w-2.,bot),tag(-w+2.,bot),tag(-w,bot-2.),tag(-w,top+2.)]
    };
    c.polygon(&plaque(6.6,11.),0x861731);
    c.polygon(&plaque(5.9,10.3),0xffd575);
    c.polygon(&plaque(4.6,8.9),0xae172b);
    // 金线沿笔画连接，减小缩放时字模散点的闪烁。
    let mut stroke = |pts: &[Point]| c.line(pts,1.,0xffeb98);
    stroke(&[tag(-3.5,3.6),tag(-1.2,3.6)]);
    stroke(&[tag(-2.3,2.),tag(-2.3,8.),tag(-3.2,8.)]);
    stroke(&[tag(-3.5,6.),tag(-1.2,5.1)]);
    stroke(&[tag(-0.5,2.4),tag(3.2,2.4),tag(2.9,4.6),tag(2.,4.6)]);
    stroke(&[tag(1.,2.6),tag(0.6,4.),tag(-0.6,5.)]);
    stroke(&[tag(-0.3,5.9),tag(3.1,5.9),tag(3.1,8.1),tag(-0.3,8.1),tag(-0.3,5.9)]);
    stroke(&[tag(-3.3,14.4),tag(-3.3,10.),tag(-0.5,10.),tag(-0.5,14.4)]);
    stroke(&[tag(-1.9,11.5),tag(-1.9,14.2),tag(-3.5,16.)]);
    stroke(&[tag(-1.6,14.8),tag(-0.3,16.)]);
    stroke(&[tag(0.5,11.8),tag(3.6,11.8)]);
    stroke(&[tag(2.6,9.7),tag(2.6,16.),tag(1.6,16.)]);
    stroke(&[tag(2.4,12.),tag(0.4,14.7)]);
}

fn torso(c: &mut Canvas, s: &Skeleton, k: &Coat) {
    let chest = xy(s.chest);
    // 纵向走时让远侧爪藏在圆润的身形里，避免爪尖从腰侧露出一小截。
    let width = k.torso
        + (2.6*s.yaw.sin().powi(2) - 1.6)*s.view - 1.8*s.down;
    let (sn, cs) = s.roll.sin_cos();
    let offset = |p: Point, a: f32, b: f32| (p.0 + a*cs - b*sn, p.1 + a*sn + b*cs);
    // 颈部跟胸和颅骨共同运动，蹦跳时不露缝。
    taper(c,chest,mix(chest,xy(s.head),0.70),width*0.95,width*0.78,k.fur);
    back_fur(c,s,k,width);
    // 跟着颈部伸缩的胸毛，把下巴的浅色顺到胸前。
    let fluff = s.view*(1.-s.sit)*(1.-s.down)*(1.-1.6*s.yaw.sin()).clamp(0.,1.);
    if fluff > 0.01 {
        let center = mix(chest,xy(s.head),0.34);
        let tuft = [(-10.,-2.),(-11.,8.),(-8.,16.),(-5.,14.),(-2.,19.),
                    (2.,21.),(5.,16.),(9.,17.),(10.,8.),(8.,-2.)];
        c.polygon(&tuft.map(|(x,y)| offset(center,x*fluff-2.*s.yaw.cos(),y*fluff)), k.bib);
    }
    // 坐着转身时，迎面能看到两只前爪，背面把前腿收在臀部后面。
    if s.sit > 0.5 {
        for b in &s.legs[..2] {
            if b.foot.z > s.pelvis.z + 5. {
                leg(c,b,k,0.26,s.chest);
            }
        }
    }
    if k.kind == MUNCHKIN {
        scarf(c,s);
        return;
    }
    let front = (0.58-s.yaw.sin()).clamp(0.,1.)*(1.-s.view)*(1.-s.down);
    if front > 0.02 {
        // 坐直时颈部缩短，铃铛和胸毛随肩下移，露出下巴。
        let collar = mix(chest,xy(s.head),0.35 - 0.55*s.view*s.sit);
        if k.kind == COW_CAT {
            // 白胸毛在两爪间收尖，转身时随颈轴缩窄。
            let tuft = [(-15.,-4.),(15.,-4.),(14.,12.),(9.,22.),(8.,18.),
                (0.,30.),(-8.,18.),(-9.,22.),(-14.,12.)];
            c.polygon(&tuft.map(|(x,y)| offset(collar,(x-0.27*y*s.yaw.cos())*front,y*front)),k.bib);
        } else {
            let bib = offset(collar, -6.*s.yaw.cos(), 18.*front);
            taper(c,collar,bib,15.*front,9.*front,k.bib);
        }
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
        let neck = offset(collar, -4.*s.yaw.cos(), 12.+2.*s.view);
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
                let px = x + (24. + 5.*p)*s.yaw.cos();
                let py = (y - 30. - 26.*p).max(6.);
                let r = 4. + 6.*p;
                c.line(&[(px,py), (px+r,py), (px,py+r), (px+r,py+r)], 2., 0x54828a);
            }
        }
        13 => {
            for i in 0..8 {
                let a = t + i as f32 * TAU/8.;
                let p = ((x+32.*s.yaw.cos().signum()).clamp(20.,108.) + 9.*a.cos(), (y-34.).max(15.) + 9.*a.sin());
                disk(c, p, 3.1-0.23*i as f32, if i == 0 { 0xffb549 } else { 0x42838e });
            }
        }
        15 | 16 if (0.08..0.88).contains(&phase) => {
            let r = 5.*(phase*std::f32::consts::PI).sin();
            let side = if state == 16 { s.yaw.cos().signum() } else { 1. };
            let (px,py) = ((x+35.*side).clamp(13.,115.),(y-23.-phase*18.).max(11.));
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

/// 足端与腿 → 躯干 → 头和尾链。举爪只让抬起的部分越过脸。
pub fn draw<'a>(c: &'a mut Canvas, s: &Skeleton, state: u8, phase: f32, k: &Coat) -> &'a [u8] {
    c.clear();
    // 曼基康缩短承重腿的垂直段，保留迈步跨度、抬爪高度和尾坠锚点。
    let mut short;
    let s = if k.kind == MUNCHKIN {
        short = *s;
        let (sn,cs) = s.roll.sin_cos();
        for leg in &mut short.legs {
            let length = cs*(leg.foot.y-leg.root.y) - sn*(leg.foot.x-leg.root.x);
            let lift = (length*0.21).clamp(0.,6.)*(1.-leg.pad)*(1.-s.down);
            for (p,t) in [(&mut leg.knee,0.4),(&mut leg.hock,0.84),(&mut leg.foot,1.)] {
                p.x += sn*lift*t;
                p.y -= cs*lift*t;
            }
        }
        &short
    } else { s };
    let mut order = [0, 1, 2, 3];
    let depth = |i: usize| {
        let b = s.legs[i];
        (b.root.z + b.knee.z + b.hock.z + b.foot.z) / 4.
    };
    order.sort_by(|&i, &j| depth(i).total_cmp(&depth(j)));
    let side = s.yaw.cos();
    for i in order {
        let near = if i % 2 == 0 {side} else {-side};
        let base = if i < 2 { s.chest } else { s.pelvis };
        leg(c, &s.legs[i], k, 0.53-0.27*near, base);
    }
    torso(c, s, k);
    face::draw(c, xy(s.head), s.head_yaw, s.tilt + s.roll, s.view,
        s.ears, s.blink, s.mouth, state, k);
    tail(c, s, k);
    for i in order {
        let b = &s.legs[i];
        if b.pad >= 0.15 && i < 2 && b.foot.z > s.head.z {
            if s.sit > 0.5 {
                let forearm = mix(xy(b.knee),xy(b.hock),0.28);
                taper(c,forearm,xy(b.foot),k.leg*0.5,k.leg*0.4,k.fur);
            }
            paw(c,b,k,0.);
        }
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
    fn shifting_a_hind_leg_does_not_paint_a_shadow_over_the_coat() {
        let mut c = Canvas::new(128);
        let mut s = Rig::default().sample(0,8,0.,TAU/8.);
        let k = fixture(0);
        let before = draw(&mut c,&s,8,0.,k).to_vec();
        s.legs[2].knee.x -= 6.;
        let after = draw(&mut c,&s,8,0.,k);
        // 左上角度的胯部应只随躯干变化，屈膝不能在这里留下暗色三角。
        for dy in 0..=12 {
            let row = (s.pelvis.y as usize + dy)*128;
            let start = (row + s.pelvis.x as usize - 12)*4;
            let band = start..start+12*4;
            assert_eq!(&before[band.clone()], &after[band]);
        }
    }

    #[test]
    fn legs_stay_connected_and_the_face_stays_clear_while_turning() {
        let mut full = Canvas::new(96);
        let mut head = Canvas::new(96);
        let k = fixture(0);
        let pixel = |(x,y): Point| ((y*0.75) as usize * 96 + (x*0.75) as usize)*4;
        for state in [8,9,1] {
            let mut rig = Rig::default();
            for i in 0..32 {
                let phase = (i % 9) as f32 / 9.;
                let s = rig.sample(40*i, state, phase, TAU*i as f32 / 32.);
                let img = draw(&mut full,&s,state,phase,k);
                for b in s.legs {
                    for pair in [b.root,b.knee,b.hock,b.foot].windows(2) {
                        for j in 0..=8 {
                            let point = mix(xy(pair[0]),xy(pair[1]),j as f32 / 8.);
                            assert_eq!(img[pixel(point)+3], 255, "{state} {i} {point:?}");
                        }
                    }
                }
                head.clear();
                face::draw(&mut head,xy(s.head),s.head_yaw,s.tilt,s.view,s.ears,s.blink,s.mouth,state,k);
                let face = head.finish(k.ink);
                for y in -6..=10 {
                    let start = pixel((s.head.x-15.,s.head.y+y as f32));
                    let row = start..start+22*4;
                    assert_eq!(&img[row.clone()], &face[row], "{state} {i}");
                }
            }
        }
    }

    #[test]
    fn tail_can_wrap_across_the_hip_without_painting_through_the_face() {
        let mut s = Rig::default().sample(0,8,0.,0.);
        let h = s.head;
        let p = s.pelvis;
        assert!(occluded(&s,h.x,h.y,h.z-1.));
        assert!(occluded(&s,p.x,p.y,p.z+8.));
        assert!(!occluded(&s,p.x,p.y,p.z+30.));
        let mut canvas = Canvas::new(128);
        let k = fixture(6);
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
    fn golden_shading_has_a_smooth_honey_center_and_a_dark_tip() {
        let k = fixture(GOLDEN_SHADED as usize);
        let shade = k.palette(|_| unreachable!());
        assert_eq!(shade(0.), k.bib);
        assert_eq!(shade(1.), k.stripe);
        let green = |t| (shade(t) >> 8) as i32 & 255;
        assert!((175..200).contains(&green(0.5)));
        for i in 1..128 {
            let step = green((i-1) as f32/127.) - green(i as f32/127.);
            assert!((0..=4).contains(&step), "tone {i}: {step}");
        }
    }

    #[test]
    fn munchkin_scarf_stays_below_the_face_and_the_tag_tucks_away() {
        let mut c = Canvas::new(64);
        let k = fixture(MUNCHKIN as usize);
        for state in [0,8,9,1,11] {
            for facing in [-1.,1.] {
                let s = Rig::default().sample(0,state,0.,facing*TAU/4.);
                let img = draw(&mut c,&s,state,0.,k);
                let mut red = 0;
                let mut gold = 0;
                for (i,p) in img.chunks_exact(4).enumerate() {
                    if p[0] > 135 && p[1] < 85 && p[2] < 115 {
                        // 迎面走跑时，两耳之间不能冒出一块红领。
                        assert!((i/64) as f32 > s.head.y*0.5-6., "{state} {facing}");
                        red += 1;
                    }
                    if p[0] > 225 && p[1] > 140 && p[2] < 150 { gold += 1; }
                }
                assert!(red > 10, "{state} {facing}: {red}");
                if state == 0 && facing < 0. {
                    assert!(gold >= 8, "gold: {gold}");
                } else {
                    assert_eq!(gold,0,"{state} {facing}");
                }
            }
        }
    }

    #[test]
    fn cow_cat_is_mostly_black_with_white_paws_and_chest() {
        let mut c = Canvas::new(96);
        let k = fixture(COW_CAT as usize);
        for yaw in [-TAU/4.,0.,TAU/4.,TAU/2.] {
            let s = Rig::default().sample(0,0,0.,yaw);
            let img = draw(&mut c,&s,0,0.,k);
            let pixels = img.chunks_exact(4).filter(|p| p[3] == 255);
            let dark = pixels.clone().filter(|p| p[0] < 90).count();
            let white = pixels.filter(|p| p[0] > 210 && p[2] > 210).count();
            assert!(dark > 2*white && white > 30, "yaw {yaw}: {dark} dark, {white} white");
            if yaw < 0. {
                let chest = (s.head.y as usize + 28)*3/4;
                assert!(img[chest*96*4..(chest+1)*96*4].chunks_exact(4)
                    .filter(|p| p[0] > 230 && p[2] > 230 && p[3] == 255).count() >= 6);
            }
        }
    }

    #[test]
    fn new_coats_fit_in_the_smallest_canvas_during_motion() {
        let mut c = Canvas::new(64);
        for kind in [LI_HUA, MAINE_COON, GOLDEN_SHADED, DEVON_REX, ABYSSINIAN, MUNCHKIN, COW_CAT] {
            for state in [0, 2, 8, 14, 17, 18, 20] {
                for i in 0..12 {
                    let phase = i as f32 / 12.;
                    let s = Rig::default().sample(i*67,state,phase,phase*TAU);
                    let img = draw(&mut c,&s,state,phase,fixture(kind as usize));
                    for x in 0..64 {
                        for edge in [x, x*64, x*64+63, 63*64+x] {
                            assert!(img[edge*4+3] < 210, "coat {kind}, state {state}, phase {phase}");
                        }
                    }
                }
            }
        }
        // 斜向起跳时，转动的耳尖毛也要留在画布里。
        let s = Rig::default().sample(0,20,0.415,0.84);
        let img = draw(&mut c,&s,20,0.415,fixture(MAINE_COON as usize));
        assert!((0..64).all(|x| img[x*4+3] < 200));
    }

    #[test]
    fn dizzy_longhair_has_clearance_at_the_outer_cheek() {
        let mut c = Canvas::new(64);
        for i in [93, 94, 95] {
            let phase = ((i*13)%41) as f32/41.;
            let s = Rig::default().sample(i*67,14,phase,0.44*i as f32);
            let img = draw(&mut c,&s,14,phase,fixture(6));
            assert!((0..64).all(|y| img[(y*64+63)*4+3] < 200));
        }
    }
}
