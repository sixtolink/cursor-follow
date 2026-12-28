//! 三维骨架。只混合局部姿态，之后才解脚、累积尾链和正交投影。
use std::f32::consts::{PI, TAU};

// 一维速度轴的三个运动采样点，单位为逻辑像素/秒。零速端为站定。
const WALK: f32 = 300.;
const RUN: f32 = 900.;
const SPRINT: f32 = 1500.;

#[derive(Clone, Copy, Debug, Default)]
pub struct Joint {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Leg {
    pub root: Joint,
    pub knee: Joint,
    pub hock: Joint, // 前腕或后跗，随伸展收直
    pub foot: Joint,
    pub pad: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Skeleton {
    pub pelvis: Joint,
    pub waist: Joint,
    pub chest: Joint,
    pub head: Joint,
    pub legs: [Leg; 4], // 猫自身的前左、前右、后左、后右
    pub tail: [Joint; 9],
    pub yaw: f32,
    pub head_yaw: f32,
    pub view: f32, // 侧平视到俯视的混合权重，五官和躯干共用。
    pub tilt: f32,
    pub ears: [f32; 2],
    pub blink: f32,
    pub mouth: f32,
    pub sit: f32,
    pub down: f32,
    pub roll: f32,
    pub greeting: Option<f32>,
    pub rise: f32, // 跳扑的额外离地高度，作用于窗口而不是挤压画布。
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smooth(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn pulse(t: f32, start: f32, peak: f32, end: f32) -> f32 {
    smooth((t - start) / (peak - start)) * smooth((end - t) / (end - peak))
}

impl Skeleton {
    pub fn elevation(view: f32) -> (f32, f32) {
        (0.84*view).sin_cos()
    }

    // 在原有转身姿势上叠加表情，不重置换脚、尾摆或头部追踪。
    pub fn greet(&mut self, phase: f32) {
        self.greeting = Some(phase);
        let joy = pulse(phase,0.,0.35,1.);
        self.tilt += 0.16*joy*self.head_yaw.cos();
        self.ears = [0.2*joy, -0.2*joy];
        self.mouth = 0.55*joy;
    }
}

// 局部 x 沿脊柱向后，y 向下，z 指向猫自身左侧。
impl Joint {
    fn offset(self, x: f32, y: f32, z: f32) -> Self {
        Self { x: self.x + x, y: self.y + y, z: self.z + z }
    }

    fn turn(self, (s,c): (f32,f32)) -> Self {
        Self { x: self.x*c-self.z*s, y: self.y, z: self.x*s+self.z*c }
    }

    fn blend(self, other: Self, t: f32) -> Self {
        Self { x: mix(self.x, other.x, t), y: mix(self.y, other.y, t), z: mix(self.z, other.z, t) }
    }
}

// 肩胯是父节点，头颈、足端目标与尾根用相对位移。
#[derive(Clone, Copy, Default)]
struct Pose {
    hip: Joint,
    spine: Joint,
    neck: Joint,
    feet: [Joint; 4],
    pads: [f32; 4],
    yaw: f32,
    look: f32,
    bend: f32, // 胸部相对骨盆的偏航角，弧度。
    arch: f32, // 腰相对肩胯连线向上拱起的距离。
    view: f32,
    curl: f32,
    tilt: f32,
    ears: [f32; 2],
    blink: f32,
    mouth: f32,
    sit: f32,
    down: f32,
    roll: f32,
    rise: f32,
    tuck: f32,
    wag: f32,
    tail_lift: f32,
    tail_lag: f32,
}

impl Pose {
    fn blend(self, b: Self, t: f32) -> Self {
        let lerp = |x, y| mix(x, y, t);
        Self {
            hip: self.hip.blend(b.hip, t),
            spine: self.spine.blend(b.spine, t),
            neck: self.neck.blend(b.neck, t),
            feet: std::array::from_fn(|i| self.feet[i].blend(b.feet[i], t)),
            pads: std::array::from_fn(|i| lerp(self.pads[i], b.pads[i])),
            yaw: lerp(self.yaw, b.yaw),
            look: lerp(self.look, b.look),
            bend: lerp(self.bend, b.bend),
            arch: lerp(self.arch, b.arch),
            view: lerp(self.view, b.view),
            curl: lerp(self.curl, b.curl),
            tilt: lerp(self.tilt, b.tilt),
            ears: std::array::from_fn(|i| lerp(self.ears[i], b.ears[i])),
            blink: lerp(self.blink, b.blink),
            mouth: lerp(self.mouth, b.mouth),
            sit: lerp(self.sit, b.sit),
            down: lerp(self.down, b.down),
            roll: lerp(self.roll, b.roll),
            rise: lerp(self.rise, b.rise),
            tuck: lerp(self.tuck, b.tuck),
            wag: lerp(self.wag, b.wag),
            tail_lift: lerp(self.tail_lift, b.tail_lift),
            tail_lag: lerp(self.tail_lag, b.tail_lag),
        }
    }

    fn project(self) -> Skeleton {
        let (s, c) = self.yaw.sin_cos();
        let (sr, cr) = self.roll.sin_cos();
        let (sp, cp) = Skeleton::elevation(self.view);
        let hip = self.hip;
        // 胸、胯绕腰部两侧转动。以同一组轴解腿，换重时脚能留在原落点。
        let shoulders = self.bend.sin_cos();
        let front = hip.offset(self.spine.x, self.spine.y, self.spine.z);
        let chest = front.turn(shoulders);
        // 腰向弯道外侧弓起，偏移沿肩胯的角平分线取法向，左右弯的幅度一致。
        let bow = 14.*shoulders.0;
        let (ws,wc) = (0.5*self.bend).sin_cos();
        let waist = hip.blend(chest,0.49).offset(-ws*bow, 4.4*self.view-self.arch, wc*bow);
        let head = chest.offset(self.neck.x, self.neck.y, self.neck.z);
        // 沿地面转身，再以固定俯角看向地面。保留相机深度，换脚时落点不滑。
        let camera = |p: Joint| {
            let (x, d) = (p.x * c - p.z * s, p.x * s + p.z * c);
            let h = p.y - 64.;
            let (y, z) = (h * cp + d * sp, d * cp - h * sp);
            Joint { x: 64. + x * cr - y * sr, y: 64. + x * sr + y * cr, z }
        };
        // 起跳时把耳尖或蓬尾超出视口的那部分高度交给窗口，所有关节一起移动。
        let tail = self.tail().map(camera);
        let ears = 36.5 + 4.*smooth(self.tilt.abs()/0.32);
        let extra = tail.iter().fold((ears - camera(head).y).max(0.),
            |dy,p| dy.max(13.-p.y));
        let project = |p: Joint| {
            camera(p).offset(0., extra, 0.)
        };
        let legs = std::array::from_fn(|i| {
            let fore = i < 2;
            let side = if i % 2 == 0 { 1. } else { -1. };
            let base = if fore { chest } else { hip };
            let orient = |v: Joint| if fore { v.turn(shoulders) } else { v };
            let shoulder = orient(Joint { x: if fore { 0. } else { -2. }, y: 2., z: (10. + 2. * self.view) * side });
            let root = base.offset(shoulder.x, shoulder.y, shoulder.z);
            let d = orient(self.feet[i]);
            let mut foot = base.offset(d.x, d.y, d.z);
            // 斜向迈大步时，给近侧的圆爪预留边距。只沿地面收回过远的落点，
            // 高度不变，在解膝腕前就把整条腿放回可见范围。
            let over = project(foot).y - 114.;
            if over > 0. && sp*cr > 0.5 {
                let back = over*over / ((over+3.)*sp*cr);
                foot = foot.offset(-s*back, 0., -c*back);
            }
            // 前肘向后，腕部收向爪垫；后腿折成膝向前、跗关节向后的 Z 形。
            // 迈步、抬爪或起跳时由足端距离控制折叠量，不把脚牵离落点。
            let reach = (root.x-foot.x).hypot(root.y-foot.y).hypot(root.z-foot.z);
            let bend = 1. - smooth((reach-15.)/24.);
            let hinge = |t, x: f32, y: f32| {
                let v = orient(Joint { x: x*bend, y: y*bend, z: 0. });
                root.blend(foot, t).offset(v.x,v.y,v.z)
            };
            let knee = hinge(0.42, if fore { 5. } else { -11. }, -2.);
            let hock = hinge(0.81, if fore { 1.5 } else { 6. }, -1.6);
            Leg { root: project(root), knee: project(knee), hock: project(hock), foot: project(foot), pad: self.pads[i] }
        });
        Skeleton {
            pelvis: project(hip), waist: project(waist), chest: project(chest), head: project(head), legs,
            tail: tail.map(|p| p.offset(0.,extra,0.)), yaw: self.yaw, head_yaw: self.yaw + self.look,
            view: self.view,
            tilt: self.tilt, ears: self.ears, blink: self.blink, mouth: self.mouth,
            sit: self.sit, down: self.down, roll: self.roll, rise: self.rise + extra, greeting: None,
        }
    }

    fn lead_turn(&mut self, neck: f32, shoulders: f32) {
        self.bend = shoulders;
        self.look += neck;
        self.neck = self.neck.turn((0.90*neck).sin_cos());
        self.tilt += 0.20*neck;
        self.ears[0] -= 0.13*neck;
        self.ears[1] += 0.13*neck;
    }

    fn tail(self) -> [Joint; 9] {
        let wrap = self.curl.abs();
        // 坐直时把尾根留在臀后，给垂直落地的前爪让出位置。
        let mut joint = self.hip.offset(4. - 6. * self.down + 5.*self.sit*wrap, -3., 0.);
        let mut chain = [joint; 9];
        // 节间相对弯角与摆动波沿链累积；卧下时由向上翘变成向侧面环抱。
        let away = self.yaw.sin().max(0.)*self.view;
        let toward = (-self.yaw.sin()).max(0.)*self.view*smooth(self.tail_lift/0.11);
        // 正背面尾巴偏向屏幕右侧。转向右上时把尾尖抬起绕过臀部，
        // 避免整条尾链沿视线缩成一个点。
        let sweep = smooth(-2.*self.yaw.cos()*away);
        let mut pitch = 0.12 - 0.36*self.down + 0.22*self.tuck + 0.14*self.view - 0.36*away + 0.34*sweep;
        let mut twist = -(0.54 + 0.52*self.view) * self.yaw.sin() + 0.35*away + 0.92*sweep + 0.52*toward;
        for (i, end) in chain[1..].iter_mut().enumerate() {
            // 尾根跟着后胯抬起，转向的余摆更多留在尾梢，保留尾尖原有的卷度。
            let t = i as f32 / 7.;
            let swing = self.tail_lag*(0.36 + 0.95*t)*(1.-0.48*away);
            let lift = self.tail_lift*(1.-1.3*t)*(1.-away);
            pitch += 0.038 * (self.wag - i as f32 * 0.43).sin();
            twist += 0.075 * (self.wag - i as f32 * 0.62).cos();
            // 休息时从臀侧绕到身前，左右朝向各自把尾尖收在近侧。
            let bend = [0.05, 0.55, 1.26, 2.05, 2.63, 2.98, 3.22, 3.52][i];
            let drop = [-0.36, -0.47, -0.38, -0.21, -0.07, 0.01, 0.04, 0.11][i];
            // 卷尾由竖直弧转为水平弧，过渡中保留弯度，避免中途伸直。
            let arc = (0.97*wrap*(1.-wrap)+0.48*self.down*(1.-self.down))*(i as f32 - 1.5);
            let (up, radius) = (mix(pitch+lift, drop, wrap)+arc).sin_cos();
            let (side, back) = ((twist+swing)*(1.-wrap) +
                self.curl*(bend + 0.13*(self.wag-0.54*i as f32).sin())).sin_cos();
            joint = joint.offset(7.5 * radius * back, -7.5 * up, 7.5 * radius * side);
            *end = joint;
            // 迎面跑时上翘的尾尖再卷回来一点，给下沿的前爪留出空间。
            pitch += 0.37 - 0.17*self.down + 0.11*self.tuck - 0.065*self.view - 0.04*away
                + 0.08*toward;
            twist += 0.55*self.down - 0.07*self.sit - 0.07*self.yaw.sin() - 0.06*away;
        }
        chain
    }
}

impl Pose {
    // 三段共用同一相位，跨过采样点时保持脚步连续。
    fn gait(time_ms: i64, phase: f32, yaw: f32, speed: f32, run: f32) -> Self {
        let mut walk = Self::target(time_ms,9,phase,yaw);
        let amplitude = (speed/WALK).clamp(0.,1.);
        if speed < WALK {
            let still = Self::target(time_ms,8,0.,yaw);
            walk = still.blend(walk,amplitude);
        }
        let mut fast = if run > 0. { Self::target(time_ms,1,phase,yaw) } else { walk };
        // 走路时左右交替，奔跑时两爪接近同步。先按短弧对齐每只爪的
        // 最远落点，再混合抬脚高度，避免中速时相反的摆幅互相抵消。
        let a = phase*TAU;
        for i in 0..4 {
            let fore = i<2;
            let side = if i%2 == 0 { 1. } else { -1. };
            let step = a + if side<0. { PI } else { 0. } + if fore { 0. } else { 0.65*PI };
            let offset = if fore { PI+0.45 } else { 0.22 };
            let stride = mix(step,unwrap_angle(step,a+side*0.24+offset),run);
            let (s,c) = stride.sin_cos();
            walk.feet[i].x += (if fore { 11.5 } else { 10. })*c*amplitude;
            walk.feet[i].y -= 10.*s.max(0.).powi(2)*amplitude;
            if run <= 0. { continue; }
            let swing = ((stride-offset)/TAU - if fore { 0.31 } else { 0.72 }).rem_euclid(1.);
            if fore {
                fast.feet[i].x += 11.*c - 6.;
                fast.feet[i].y -= 19.*smooth(swing/0.27)*smooth((0.87-swing)/0.40);
            } else {
                fast.feet[i].x += 1.5 + 12.*c;
                fast.feet[i].y -= 19.*(PI*(swing/0.80).min(1.)).sin().powi(2);
            }
        }
        if speed > RUN {
            // 高速蹬地时压低肩颈并向前探爪，腾空后收腹抬爪，尾根随重心抬起。
            let sprint = smooth((speed-RUN)/(SPRINT-RUN));
            let stretch = (0.5+0.5*(phase*TAU).cos())*sprint;
            let gather = sprint-stretch;
            fast.hip.x += 1.6*stretch - gather;
            fast.spine.x -= 2.6*stretch - 2.*gather;
            fast.spine.y += 3.*stretch;
            fast.neck.y += 2.*stretch;
            fast.arch += 2.5*gather;
            fast.tail_lift += 0.12*gather;
            fast.ears = [0.16*stretch; 2];
            for (i, foot) in fast.feet.iter_mut().enumerate() {
                if i < 2 {
                    foot.x -= 6.*stretch;
                    foot.y -= 3.*stretch;
                } else {
                    foot.x += 5.*stretch;
                }
            }
        }
        walk.blend(fast,run)
    }

    fn target(time_ms: i64, state: u8, phase: f32, yaw: f32) -> Self {
        let u = phase.clamp(0., 1.);
        let a = TAU * u;
        let mut p = Self {
            yaw,
            view: 1.,
            // 取余后再转浮点；长时间驻留、按住按键停在中帧时尾尖也能呼吸。
            wag: TAU * (time_ms.rem_euclid(1800) as f32 / 1800.),
            ..Self::default()
        };
        let mut lift = 0.;
        let mut stretch = 0.;
        let mut leap = 0.;
        let mut bound = 0.;
        let mut reach = 0.;
        let mut slap = 0.;
        let mut lick = 0.;
        let mut spin = 0.;
        let mut spin_lead = 0.;
        let mut breath = 0.;
        if matches!(state, 2..=6 | 13 | 16) {
            // 胸胯留一点侧倾，头部始终对准当前指针方位。
            p.look = 0.38*yaw.cos();
            p.yaw = yaw-p.look;
            p.sit = 1.;
            p.view = 0.30;
            breath = 1.3 * a.sin();
        }
        match state {
            1 => lift = 4.5 + 4.5 * a.cos(),
            2..=4 => {
                slap = smooth(u / 0.36) * smooth((1. - u) / 0.36);
                p.tilt = match state { 2 => -0.1, 3 => 0.1, _ => 0. } * slap;
            }
            5 => {
                p.tilt = 0.22 * a.sin();
                p.ears = [0.27 * a.cos(), 0.27 * (a - 0.55).cos()];
            }
            6 => {
                lick = smooth(u / 0.24) * smooth((1. - u) / 0.24);
                p.mouth = pulse(u, 0.26, 0.38, 0.48) + pulse(u, 0.52, 0.62, 0.73);
                p.blink = lick;
                p.tilt = -0.17 * lick * yaw.cos();
            }
            7 => {
                stretch = (1. - a.cos()) * 0.5;
                p.tilt = 0.14 * yaw.cos() * stretch;
                p.blink = stretch;
            }
            8 => {
                breath = 1.4 * a.sin();
                p.blink = pulse(u, 0.81, 0.86, 0.92);
            }
            9 => lift = 1.6 * (1. - (2. * a).cos()),
            0 | 10..=12 => {
                // 左右两侧共用同一套坐卧动作，趴下与起身沿同一条轨迹。
                p.down = match state { 0 => 0., 10 => smooth(u), 11 => 1., _ => 1. - smooth(u) };
                let side = yaw.cos().signum();
                p.view = 0.32 - 0.12*p.down;
                p.look = (0.59-0.37*p.down)*side;
                p.sit = 1. - p.down;
                p.curl = side;
                p.tilt = -0.12 * p.down * side;
                if state == 0 {
                    p.blink = pulse(u, 0.61, 0.67, 0.74);
                    breath = 1.3 * a.sin();
                } else {
                    p.blink = smooth((p.down - 0.2) / 0.6);
                    breath = p.down * 1.25 * a.sin();
                }
                if state == 12 { p.mouth = pulse(u, 0.05, 0.38, 0.71); }
            }
            13 => {
                p.tilt = 0.1 * a.sin();
                p.blink = 0.55;
                breath -= 4.;
            }
            14 => {
                // 保持前 800 ms 的失衡、落地与音效同步，后段晃头，最后收稳。
                let fall = (u*3.).min(1.);
                let dizzy = (u*3.-1.).max(0.)*0.5;
                let sway = (dizzy*TAU*3.).sin() * (1.-dizzy);
                p.yaw += TAU * smooth(fall);
                spin_lead = 2.8*fall*(1.-fall);
                p.down = smooth(2.*fall-1.) * (1.-smooth((u-0.88)/0.12));
                p.view = 1. - 0.80*p.down;
                spin = 1. - smooth(2.*fall-1.);
                p.tilt = 0.15*(2.*TAU*fall).sin() - 0.10*p.down + 0.17*sway;
                p.look = 0.19*sway;
                p.ears = [0.15*sway, -0.15*sway];
                p.blink = 0.85;
                lift = 6.*pulse(fall,0.,0.5,1.) + 3.*pulse(u,0.34,0.38,0.43);
            }
            15 => {
                p.yaw += TAU * smooth(u);
                spin_lead = 2.8*u*(1.-u);
                spin = 1.;
                p.blink = 1.;
                p.tilt = 0.09 * (3. * a).sin();
            }
            16 => {
                p.mouth = pulse(u, 0.05, 0.48, 0.9);
                p.blink = p.mouth;
                breath += 5. * p.mouth;
            }
            17 => {
                p.roll = -TAU * smooth(u);
                p.tuck = smooth(u / 0.2) * smooth((1. - u) / 0.2);
                p.rise = 19.*(PI*u).sin().powi(2);
                p.view = 1. - 0.8*p.tuck;
                p.blink = p.tuck;
                p.tilt = -0.17 * p.tuck;
            }
            18 | 19 => {
                leap = pulse(u, 0.16, 0.5, 0.84);
                let crouch = pulse(u, 0., 0.13, 0.26) + pulse(u, 0.74, 0.87, 1.);
                if state == 19 { reach = leap; }
                lift = 18. * leap - 7. * reach - 9. * crouch;
                p.tilt = -0.13 * yaw.cos() * reach;
                p.ears = [0.21 * leap; 2];
                p.blink = 0.7 * crouch;
            }
            20 => {
                // 410 ms 冲刺：压低、离地伸展、落地收腿缓冲一次；不是弹簧。
                bound = pulse(u, 0.12, 0.47, 0.8);
                let crouch = pulse(u, 0., 0.1, 0.21) + pulse(u, 0.74, 0.86, 1.);
                lift = 18. * bound - 8. * crouch;
                leap = bound;
                p.rise = 22.*bound;
                p.tilt = -0.12 * yaw.cos() * bound;
                p.ears = [0.33 * bound; 2];
                p.blink = 0.5 * crouch;
            }
            _ => {}
        }

        let (sit, down, tuck) = (p.sit, p.down, p.tuck);
        let rest = p.curl.abs();
        let moving = p.view * (1. - rest);
        let stagger = if rest > 0. { p.curl } else if state == 1 { 0.2 } else { 1. };
        // 蹲坐时把肩抬到臀部上方，头收回到前爪上方。趴下时再向前舒展。
        let upright = sit * (0.55 + 0.45*rest);
        let mut hip_y = 80. + 13. * sit + 15. * down - 6. * stretch - lift - 3. * tuck - 4.*moving;
        let mut chest_y = 80. + 15. * down + 12. * stretch - lift - breath - 8. * tuck - 4.*moving - 12.*upright;
        let mut head_y = 57. - 8. * sit + 29. * down + 16. * stretch + 10. * reach
            - 5.*upright + 3.*moving
            - 5. * slap + 6. * lick + 2. * p.mouth * lick - lift - breath - 5. * tuck;
        let mut hip_x = 19. - 4.*tuck - 6.*upright;
        let mut span = 29. - 7.*tuck - 9.*upright;
        let mut neck = 14. - sit - 9.*tuck + 3.*moving - 7.*upright;
        let mut sway = 0.;
        // 先算承重的肩、胯，再从地面反求足端，肩背起伏时支撑爪仍能着地。
        match state {
            9 => {
                let rock = (2.*a-0.6).sin();
                sway = 2.3*a.sin();
                hip_y -= 1.85*rock;
                chest_y += 1.85*rock;
                head_y += 0.4*lift + 1.45*(2.*a-1.2).sin() - 1.8;
                hip_x += 0.9*rock;
                span += 1.8*rock;
                p.arch = 1.7 - 1.6*rock;
                p.tail_lift = 0.24 + 0.12*(2.*a-1.6).sin();
                p.tilt += 0.065*(a-0.45).sin();
            }
            1 => {
                // 前掌先接地，后胯从上方跟进。收腹时缩短肩胯间距并把腰拱起。
                let gather = 0.5 - 0.5*a.cos();
                let rock = 4.9*a.sin();
                sway = 1.1*a.sin();
                hip_y -= rock;
                chest_y += rock;
                head_y += 0.32*lift + 3.1*(a-0.45).sin() - 1.5;
                hip_x += 2.5 - 6.*gather;
                span += 3.5 - 11.*gather;
                neck -= 2.6*gather;
                p.arch = 10.*gather;
                p.tail_lift = 0.30 - 0.16*(a-0.9).cos();
                p.tilt += 0.095*a.sin()*yaw.cos();
            }
            20 => {
                // 蹬地时肩先离地，落地时前爪先接住，后腿再收回腹下。
                let gather = pulse(u,0.,0.12,0.31) + pulse(u,0.58,0.83,1.);
                let rock = 6.*(pulse(u,0.46,0.68,0.93) - pulse(u,0.1,0.30,0.48));
                hip_y -= rock;
                chest_y += rock;
                head_y += 0.7*rock;
                hip_x += 2.6*bound - 6.5*gather;
                span += 4.*bound - 6.5*gather;
                neck -= 2.*gather;
                p.arch = 8.*gather;
                p.tail_lift = 0.18*bound + 0.45*pulse(u,0.42,0.76,1.);
            }
            _ => {}
        }
        p.hip = Joint { x: hip_x, y: hip_y, z: sway };
        p.spine = Joint { x: -span, y: chest_y - hip_y, z: -2.*sway };
        p.neck = Joint { x: -neck, y: head_y - chest_y, z: 0.6*sway };
        for i in 0..4 {
            let fore = i < 2;
            let side = if i % 2 == 0 { 1. } else { -1. };
            let height = if fore { chest_y } else { hip_y };
            // 站立时脚掌锁在地面，躯干呼吸不带动爪。前后脚略错开，避免侧视重叠。
            let mut d = Joint {
                x: if fore { -3. - 2.*sit } else { -4. - 3.*sit }
                    + side*2.5*(1.-sit)*stagger,
                y: 108. + 3.*moving - height - if fore { 0. } else { 4.*sit + 2.*down },
                z: side * (if fore { 8.6 - 0.5*sit } else { 9.4 + sit } + 3.*moving)
                    + if fore { sway } else { -sway },
            };
            let mut pad = 0.;
            if fore {
                // 蹲下时两掌错落在胸前；趴下时下巴落在伸出的前爪上。
                d.x += 3.5*side*p.curl - 1.5*upright;
                d.z += side*2.3*rest;
                d.y += rest;
            }
            let step = a + if side < 0. { PI } else { 0. };
            d.y -= spin * 8. * (step * 3.).sin().max(0.);
            d.y -= leap * (27. + side * 3.);
            if state == 20 {
                let reach = if fore { pulse(u,0.15,0.49,0.80) } else { pulse(u,0.14,0.43,0.76) };
                d.y -= 9.*reach + if fore { 6.*pulse(u,0.11,0.28,0.47) } else { 14.*pulse(u,0.48,0.70,0.87) };
                d.x += if fore { -24.*reach } else { 25.*reach - 10.*pulse(u,0.57,0.78,1.) };
            }
            d.x += if fore { -12. * stretch - 14. * down - 25. * reach } else { 9. * reach };
            d.y -= 6.*stretch;
            if fore {
                pad += reach;
                // 朝鼠标探爪，两键各占目标一侧，再转回肩的局部坐标。
                if state == 4 || state == (if i == 1 { 2 } else { 3 }) {
                    let target = Joint {
                        x: -16.*yaw.cos() + 21.*side, y: -11., z: 9.-23.*yaw.sin(),
                    }.turn((-p.yaw).sin_cos());
                    d = d.blend(target, slap);
                    pad = slap;
                }
                if i == 1 && lick > 0. {
                    let muzzle = Joint {
                        x: -32.*yaw.cos(), y: -3.-2.*p.mouth, z: 11.-29.*yaw.sin(),
                    }.turn((-p.yaw).sin_cos());
                    d = d.blend(muzzle,lick);
                    pad = lick;
                }
            }
            let curled = Joint { x: -4., y: if fore { 9. } else { 17. }, z: side * 13. };
            p.feet[i] = d.blend(curled, tuck);
            p.pads[i] = mix(pad, 1., tuck);
        }
        if spin_lead > 0. {
            p.yaw -= spin_lead*0.55;
            p.lead_turn(spin_lead,0.52*spin_lead);
            p.tail_lag = -0.44*spin_lead;
        }
        p
    }
}

// 每只爪在地面保留自己的朝向，躯干转过一小段后才抬脚换重。
#[derive(Clone, Copy, Default)]
struct Pivot {
    planted: f32,
    progress: f32,
}

impl Pivot {
    fn step(&mut self, d: &mut Joint, forward: f32, yaw: f32, threshold: f32, dt: f32) {
        let delta = self.planted - yaw;
        if self.progress > 0. || delta.abs() > threshold {
            self.progress = (self.progress + dt / 95.).min(1.);
        }
        let (s, c) = (delta * (1. - smooth(self.progress))).sin_cos();
        let x = d.x + forward;
        d.x = x * c - d.z * s - forward;
        d.z = x * s + d.z * c;
        d.y -= 5. * (PI * self.progress).sin();
        if self.progress >= 1. {
            self.planted = yaw;
            self.progress = 0.;
        }
    }
}

#[derive(Default)]
pub struct Rig {
    state: Option<u8>,
    start: i64,
    last: i64,
    from: Pose,
    current: Pose,
    heading: f32,
    shoulders: f32,
    tail_heading: f32,
    step_angle: f32,
    pivot: [Pivot; 4],
    run: f32,
    phase: f32,
    rest_right: bool,
    rest_gaze: f32,
    seated_look: bool,
    flip_right: bool,
    flip_yaw: f32,
    flip_sign: f32,
}

fn unwrap_angle(previous: f32, next: f32) -> f32 {
    previous + (next - previous + PI).rem_euclid(TAU) - PI
}

impl Rig {
    fn turn(&mut self, p: &mut Pose, dt: f32, state: u8) {
        // Follow 已经平滑过视线。胸肩跟视线，后胯跟胸肩，速度越快越早收住弯度。
        let delay = |target: f32, last: f32, ms: f32, limit: f32| {
            let lag = (target-last)*(-dt/ms).exp();
            if lag.abs() < 0.0005 { target } else { target-lag.clamp(-limit,limit) }
        };
        let seated = state == 0;
        let watching = if seated { self.seated_look } else { matches!(self.state, Some(1 | 8 | 9 | 20)) };
        let standing = state == 8;
        let head = p.yaw;
        self.shoulders = if watching {
            delay(head,self.shoulders,if seated {180.} else if standing {135.} else {92.},0.58)
        } else { head };
        if watching {
            // 换脚承重时胯部暂缓，下一拍再跟上，匀速绕圈也能看到身体伸屈。
            let hip_delay = if seated {265.} else if standing {185. + 90.*self.step_angle.cos()} else {132.};
            p.yaw = delay(self.shoulders,self.heading,hip_delay,if standing {0.48} else {0.61});
        }
        let lead = head-p.yaw;
        if watching {
            self.step_angle = (self.step_angle+6.*(p.yaw-self.heading).abs()).rem_euclid(TAU);
        }
        let weight = smooth(lead.abs()/0.52);
        let (step,shift) = self.step_angle.sin_cos();
        p.lead_turn(lead, self.shoulders-p.yaw);
        if seated {
            // 臀部留在坐垫中央，前掌以肩为轴交替挪动，绕圈时尾巴始终收在原侧。
            p.hip.x = 5.;
            p.spine.x = -14.;
            p.neck.y -= 1.5*weight;
            p.tilt -= 0.07*lead;
            for (i, foot) in p.feet[..2].iter_mut().enumerate() {
                let side = if i == 0 { 1. } else { -1. };
                foot.y -= 3.5*weight*(step*side).max(0.);
            }
            return;
        }
        // 后胯转过后尾巴才回摆，折返时尾尖短暂保留上一侧的方向。
        self.tail_heading = if watching { delay(p.yaw,self.tail_heading,155.,0.65) } else { p.yaw };
        p.tail_lag = 0.78*(self.tail_heading-p.yaw) - 0.17*lead;
        // 转身时交替压肩、抬下巴，停下后振幅随转角差一起归零。
        let dip = 2.4*weight*step;
        p.spine.y += dip;
        p.arch += weight*(2.4-1.5*shift);
        p.neck.y -= weight*(1.8 + 1.4*shift + step);
        p.tilt += 0.075*weight*shift;
        // 急转时缩短跑步步幅，四爪收回重心下方，直线时恢复伸展。
        for (i, foot) in p.feet.iter_mut().enumerate() {
            if i < 2 { foot.y -= dip; }
            if matches!(state,1 | 9) {
                // 内侧爪步幅更短，外侧爪多迈一点绕过弯心。
                let side = if i%2 == 0 { 1. } else { -1. };
                foot.x *= 1. - weight*(0.13 + 0.11*self.run) + 0.10*side*lead;
            }
        }
        if !standing || self.state != Some(8) {
            self.pivot = std::array::from_fn(|i| Pivot {
                planted: if i < 2 { self.shoulders } else { p.yaw }, progress: 0.
            });
            return;
        }
        for (i, foot) in p.feet.iter_mut().enumerate() {
            let threshold = if i == 0 || i == 3 { 0.17 } else { 0.39 };
            let (x,angle) = if i < 2 { (-10., self.shoulders) } else { (19.,p.yaw) };
            self.pivot[i].step(foot,x,angle,threshold,dt);
        }
    }

    // 固定动作的单帧预览取轴上的标准速度。
    #[allow(dead_code)]
    pub fn sample(&mut self, time_ms: i64, state: u8, phase: f32, yaw: f32) -> Skeleton {
        self.sample_motion(time_ms,state,phase,yaw,if state == 1 { RUN } else { WALK },false)
    }

    #[allow(dead_code)]
    pub fn sample_motion(&mut self, time_ms: i64, state: u8, phase: f32, yaw: f32,
                         speed: f32, seated_look: bool) -> Skeleton {
        self.sample_action(time_ms,state,phase,yaw,speed,seated_look,1.)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sample_action(&mut self, time_ms: i64, state: u8, phase: f32, yaw: f32,
                         speed: f32, seated_look: bool, roll_dir: f32) -> Skeleton {
        // 在正上/正下保留最近一次明确的左右朝向，避免休息时反复翻面。
        let seated_look = state == 0 && seated_look;
        let watch_changed = seated_look != self.seated_look;
        let gaze = yaw;
        let resting = matches!(state, 0 | 10..=12);
        if resting && (!matches!(self.state,Some(0 | 10..=12)) || seated_look || self.seated_look) {
            self.rest_gaze = gaze;
        }
        let horizontal = yaw.cos();
        if (!resting || !matches!(self.state, Some(0 | 10..=12)) || (watch_changed && !seated_look))
            && horizontal.abs() > 0.18 {
            self.rest_right = horizontal < 0.;
        }
        let flip_start = state == 17 && (self.state != Some(17) || phase < self.phase);
        if flip_start {
            self.flip_right = self.rest_right;
            self.flip_yaw = yaw;
            self.flip_sign = if roll_dir < 0. { -1. } else { 1. };
        }
        let yaw = if state == 17 {
            self.flip_yaw
        } else if resting {
            if self.rest_right { PI } else { 0. }
        } else { yaw };
        let dt = time_ms.saturating_sub(self.last).max(0) as f32;
        self.last = time_ms;
        let changed = self.state != Some(state);
        let gait = matches!(state, 1 | 9);
        let shift = gait && matches!(self.state, Some(1 | 9));
        if shift && changed && dt == 0. { return self.current.project(); }
        if self.state.is_none() {
            self.start = i64::MIN;
        } else if (changed && !shift) || watch_changed {
            // 打断从当前混合值接手，不回到上一动作的起点。
            self.from = self.current;
            self.start = time_ms;
            self.heading = self.current.yaw;
        }
        // 一次冲刺尚未落地，不因重复输入倒回蓄力。
        self.phase = if state == 20 && !changed { self.phase.max(phase) } else { phase };
        let mut goal = if gait {
            let run = smooth((speed-WALK)/(RUN-WALK));
            if !shift { self.run = run; } else {
                self.run += (run - self.run).clamp(-dt / 95., dt / 95.);
            }
            Pose::gait(time_ms,phase,yaw,speed,self.run)
        } else {
            Pose::target(time_ms, state, self.phase, yaw)
        };
        if seated_look {
            goal.yaw = gaze;
            goal.look = 0.;
        } else if resting {
            // 坐卧保留收尾的一侧。睡眠和醒来的 gaze 由 Follow 锁在入睡时。
            goal.yaw = self.rest_gaze-goal.look;
        }
        if state == 17 {
            // 面朝右时前空翻为顺时针。一次翻转内锁定方向，防止滚轮连发时倒转。
            let side = if self.flip_right { -1. } else { 1. };
            goal.roll *= side*self.flip_sign;
            goal.tilt *= side*self.flip_sign;
            goal.neck.y += self.flip_sign*3.*goal.tuck;
        }
        if self.state.is_some() { goal.yaw = unwrap_angle(self.heading, goal.yaw); }
        if seated_look || matches!(state, 1 | 8 | 9 | 20) { self.turn(&mut goal, dt, state); }
        self.heading = goal.yaw;
        let ms = match state {
            0 => 210.,
            2..=4 => 90.,
            1 | 9 => 125.,
            20 => 70.,
            12 => 55.,
            _ => 150.,
        };
        let age = time_ms.saturating_sub(self.start) as f32 / ms;
        let t = smooth(age);
        if self.state.is_some() && t < 1. {
            goal.roll = unwrap_angle(self.from.roll, goal.roll);
            goal.wag = unwrap_angle(self.from.wag, goal.wag);
            self.current = self.from.blend(goal, t);
            if matches!(state,1 | 8 | 9) {
                // 从坐姿起身时，视线先离开原来的方向，身体仍走完整的过渡。
                let gaze = goal.yaw + goal.look - self.from.yaw - self.from.look;
                let early = ((smooth(age/0.60)-t)*gaze).clamp(-0.72,0.72);
                self.current.look += early;
                self.current.neck = self.current.neck.turn((0.55*early).sin_cos());
            }
        } else {
            self.current = goal;
        }
        self.state = Some(state);
        self.seated_look = seated_look;
        self.current.project()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose(state: u8, phase: f32, yaw: f32) -> Skeleton {
        Rig::default().sample(0, state, phase, yaw)
    }

    fn distance(a: Joint, b: Joint) -> f32 {
        (a.x - b.x).hypot(a.y - b.y).hypot(a.z - b.z)
    }

    #[test]
    fn proportions_and_depth_at_cardinal_views() {
        let left = pose(8, 0., 0.);
        let sit = pose(0, 0., 0.);
        for (j, x, y) in [
            (left.head, 37., 61.), (left.chest, 54., 72.), (left.pelvis, 83., 72.),
            (sit.head, 53., 47.), (sit.chest, 58., 69.), (sit.pelvis, 75., 90.),
        ] {
            assert!((j.x - x).hypot(j.y - y) < 1., "{j:?}");
        }
        assert!(sit.head_yaw.abs() < 0.001 && sit.yaw < -0.5);
        let right = pose(8, 0., PI);
        assert!(left.legs[0].root.z > left.legs[1].root.z);
        assert!(right.legs[0].root.z < right.legs[1].root.z);
        assert!((left.head.x + right.head.x - 128.).abs() < 0.01);
        assert!(left.legs[0].foot.y > left.legs[1].foot.y + 15.);
        let front = pose(8, 0., 1.5 * PI);
        let back = pose(8, 0., PI / 2.);
        assert!(back.head.z < back.pelvis.z && front.head.z > front.pelvis.z);
        assert!(front.legs[0].foot.x > front.legs[1].foot.x);
        assert!(back.tail[0].z > back.chest.z && front.tail[0].z < front.chest.z);
    }

    #[test]
    fn vertical_travel_projects_the_spine_and_orders_both_pairs_of_paws() {
        for state in [8, 9, 1, 20] {
            for side in [-1., 1.] {
                let s = pose(state, 0., side*PI/2.);
                assert!((s.pelvis.y-s.chest.y)*side > 19.);
                assert!((s.pelvis.y-s.head.y)*side > 19.);
                // 迈步时同侧前后足会交错，比较两对支撑点的中心。
                let [fl,fr,hl,hr] = s.legs.map(|leg| leg.foot.y);
                assert!((hl+hr-fl-fr)*side*0.5 > 16.);
                assert!(s.legs.iter().all(|l| l.pad == 0.));
            }
        }
    }

    #[test]
    fn turn_is_a_rotation_without_drift_or_angle_bins() {
        let mut rig = Rig::default();
        let mut last = rig.sample(0, 8, 0., 6.2);
        let mut lifted = false;
        let mut planted = false;
        for i in 1..=138 {
            let yaw = (6.2 + i as f32 * 0.073) % TAU;
            let now = rig.sample(i * 15, 8, 0., yaw);
            let dx = distance(last.head, now.head);
            assert!((0.1..2.5).contains(&dx), "{yaw}: {dx}");
            // 两段分别绕腰转。原先要求头、肩、胯永久共线会把弯腰误判为漂移。
            assert!((now.chest.x - 64. + 10.*rig.shoulders.cos()).abs() < 0.01);
            assert!((now.pelvis.x - 64. - 19.*now.yaw.cos()).abs() < 0.01);
            assert!((28.1..29.1).contains(&distance(now.chest,now.pelvis)));
            assert!(now.head_yaw > rig.shoulders && rig.shoulders > now.yaw);
            assert!(now.head_yaw > now.yaw && now.yaw >= last.yaw);
            let (sp,cp) = Skeleton::elevation(now.view);
            for (a, b) in last.legs.iter().zip(now.legs) {
                assert!(distance(a.foot, b.foot) < 14. && b.pad == 0.);
                // 还原离地高度，避免把透视中较远的脚也算成抬脚。
                let y = 64. + cp*(b.foot.y-64.-now.rise) - sp*b.foot.z;
                lifted |= y < 107.;
                planted |= i > 10 && distance(a.foot, b.foot) < 0.01;
            }
            last = now;
        }
        assert!(lifted && planted);
    }

    #[test]
    fn turn_follows_the_gaze_in_both_directions_and_settles() {
        for dir in [-1.,1.] {
            let mut rig = Rig::default();
            let start = -0.25*dir;
            let mut prev = rig.sample(0,8,0.,start);
            for i in 1..=100 {
                let target = start + (50 - (i-50i64).abs()) as f32*dir*0.058;
                let now = rig.sample(i*16,8,0.,target.rem_euclid(TAU));
                assert!((now.head_yaw-target).abs() < 0.001);
                assert!(distance(prev.head,now.head) < 4.);
                if i == 45 || i == 95 {
                    let sign = if i < 50 { dir } else { -dir };
                    assert!((now.head_yaw-rig.shoulders)*sign > 0.25);
                    assert!((rig.shoulders-now.yaw)*sign > 0.2);
                    assert!(distance(now.waist,now.pelvis.blend(now.chest,0.49)) > 4.5);
                }
                prev = now;
            }
            for i in 101..=240 {
                prev = rig.sample(i*16,8,0.,start);
            }
            assert!((prev.yaw-start).abs()<0.001);
            assert!(distance(prev.head,pose(8,0.,start).head)<0.05);
        }
    }

    #[test]
    fn sitting_balances_over_front_paws_then_lowers_to_sleep() {
        for yaw in [0.,PI] {
            for i in 0..=16 {
                let phase = i as f32 / 16.;
                let s = pose(0, phase, yaw);
                let [a,b,_,_] = s.legs;
                assert!((s.head.x - (a.foot.x+b.foot.x)*0.5).abs() < 2.);
                assert!(s.pelvis.y-s.chest.y > (s.pelvis.x-s.chest.x).abs());
                assert!(a.foot.y.min(b.foot.y) > s.chest.y + 35.);
                let lying = pose(10,phase,yaw);
                let waking = pose(12,1.-phase,yaw);
                // 起卧反向走同一条轨迹，呼吸始终向前播放，两帧最多相差两个振幅。
                assert!((lying.head.x-waking.head.x).abs() < 0.001);
                assert!(distance(lying.head,waking.head) <= 2.5*lying.down + 0.001);
                assert!(distance(lying.chest,waking.chest) <= 2.5*lying.down + 0.001);
            }
            let asleep = pose(11,0.,yaw);
            assert!((asleep.head.x-asleep.pelvis.x).abs() > 40.);
            assert!(asleep.head.y > pose(0,0.,yaw).head.y + 35.);
        }
    }

    #[test]
    fn rest_keeps_the_last_side_through_sitting_sleep_and_waking() {
        for id in [0,10,11,12] {
            let left = pose(id,0.45,0.);
            let right = pose(id,0.45,PI);
            assert!(left.head.x < left.pelvis.x - 20.);
            assert!(left.head_yaw.cos() > 0.5 && right.head_yaw.cos() < -0.5);
            let mirrored = |mut p: Joint,q: Joint| {
                p.x = 128. - p.x;
                assert!(distance(p,q)<0.001,"{id} {p:?} {q:?}");
            };
            mirrored(left.head,right.head);
            mirrored(left.tail[8],right.tail[8]);
            for i in 0..4 { mirrored(left.legs[i].foot,right.legs[i^1].foot); }
        }
        for yaw in [0.,PI] {
            let mut rig = Rig::default();
            rig.sample(0,8,0.,yaw);
            for (i,id) in [0,10,11,12].into_iter().enumerate() {
                let t = (i+1) as i64 * 1000;
                rig.sample(t,id,0.,PI/2.+0.02);
                let s = rig.sample(t+300,id,0.5,PI/2.-0.02);
                assert_eq!(s.head.x > s.pelvis.x,yaw == PI);
            }
        }
    }

    #[test]
    fn bound_has_one_anticipation_flight_and_landing() {
        for yaw in [0., 0.71, PI, 4.73] {
            let at = |u| pose(20, u, yaw);
            assert!(at(0.1).chest.y > at(0.).chest.y + 5.);
            assert!(at(0.47).rise > 20. && at(1.).rise == 0.);
            let flight = at(0.47);
            assert!(flight.head.y - flight.rise < at(0.).head.y - 30.);
            for (air, ground) in flight.legs.iter().zip(at(0.).legs) {
                assert!(air.foot.y - flight.rise < ground.foot.y - 20.);
            }
            assert!(distance(at(0.47).legs[0].foot, at(0.47).legs[2].foot) > 65.);
            assert!(at(0.86).chest.y > at(1.).chest.y + 4.);
            assert!((at(0.47).yaw - yaw).abs() < 0.01);
            assert!(distance(at(1.).head, pose(8, 0., yaw).head) < 0.01);
        }
        let mut rig = Rig::default();
        let old = rig.sample(0, 20, 0.51, 0.);
        let reset = rig.sample(15, 20, 0., 0.);
        assert!(distance(old.head, reset.head) < 0.01);
    }

    #[test]
    fn running_gathers_the_back_and_transfers_weight_between_paws() {
        for yaw in [0., 0.71, PI/2., PI, 4.2, 5.5] {
            let run = |u| pose(1,u,yaw);
            let long = run(0.);
            let short = run(0.5);
            let span = |s: Skeleton| distance(s.chest,s.pelvis);
            assert!(span(long) > span(short)+9.);
            // 逆投影到地面坐标，排除俯角和画布避让造成的高度差。
            let height = |s: Skeleton, j: Joint| {
                let (sp,cp) = Skeleton::elevation(s.view);
                64. + cp*(j.y-64.-s.rise) - sp*j.z
            };
            let arch = |s: Skeleton| height(s,s.chest.blend(s.pelvis,0.5)) - height(s,s.waist);
            assert!(arch(long) < -3. && arch(short) > 4.);
            for (phase, front) in [(0.25,true),(0.64,false)] {
                let s = run(phase);
                assert_eq!(height(s,s.chest) > height(s,s.pelvis),front);
                for (i,leg) in s.legs.iter().enumerate() {
                    let lift = 111.-height(s,leg.foot);
                    if (i<2) == front { assert!(lift.abs()<0.01); }
                    else { assert!(lift>8.); }
                }
            }
        }
    }

    #[test]
    fn a_running_turn_reaches_the_tail_last_and_settles() {
        for dir in [-1.,1.] {
            let mut rig = Rig::default();
            for i in 0..=144 {
                let angle = dir*0.067*(48-(i-48i64).abs()).max(0) as f32;
                let s = rig.sample(i*16,1,(i%20) as f32/20.,angle.rem_euclid(TAU));
                check(s);
                if i == 45 || i == 93 {
                    let sign = if i<48 { dir } else { -dir };
                    assert!((s.head_yaw-rig.shoulders)*sign > 0.2);
                    assert!((rig.shoulders-s.yaw)*sign > 0.3);
                    assert!((s.yaw-rig.tail_heading)*sign > 0.3);
                }
            }
            let s = rig.sample(4500,1,0.5,0.);
            let straight = Rig::default().sample(4500,1,0.5,0.);
            assert!(distance(s.tail[8],straight.tail[8]) < 0.01);
        }
    }

    #[test]
    fn gait_switch_evaluates_current_phase_and_rises_from_sit() {
        let mut rig = Rig::default();
        let sitting = rig.sample(0, 0, 0., 0.);
        assert!(distance(sitting.head, rig.sample(10, 9, 0., 1.3).head) < 0.001);
        let mut prev = sitting.sit;
        for i in 1..=9 {
            let moving = rig.sample(10 + 15 * i, 9, i as f32 / 50., 1.3);
            assert!(moving.sit <= prev);
            prev = moving.sit;
        }
        assert!(prev < 0.05);
        // 状态编号跨过走跑分界，鼠标速度仍在走路采样点。
        let at_switch = rig.sample_motion(160, 1, 0.25, 1.3, WALK, false);
        assert!(distance(at_switch.legs[0].foot, pose(9, 0.25, 1.3).legs[0].foot) < 0.01);
        let later = rig.sample(271, 1, 0.43, 1.3);
        assert!(distance(later.legs[0].foot, pose(1, 0.43, 1.3).legs[0].foot) < 0.01);
    }

    #[test]
    fn speed_axis_is_continuous_and_independent_of_the_gait_label() {
        let at = |speed, state| Rig::default().sample_motion(123, state, 0., 0., speed, false);
        // 第 0 相位右前爪前伸，左前爪在走路时正好后蹬。
        let span = |s: Skeleton| distance(s.legs[1].foot,s.legs[3].foot);
        let mut last = at(0.,9);
        for speed in [60.,WALK,600.,RUN,1200.,SPRINT] {
            let next = at(speed,1);
            let same = at(speed,9);
            assert!(distance(next.head,same.head) < 0.001);
            assert!((span(next)-span(same)).abs() < 0.001);
            assert!(span(next)>span(last)+1., "{speed} {} {}",span(next),span(last));
            last = next;
        }
        for speed in [WALK,RUN,SPRINT] {
            let l = at(speed-0.1,9);
            let r = at(speed+0.1,1);
            assert!(distance(l.head,r.head)<0.02);
            for (a,b) in l.legs.iter().zip(r.legs) { assert!(distance(a.foot,b.foot)<0.02); }
        }
    }

    #[test]
    fn seated_tracking_turns_both_ways_without_getting_up_or_flipping_the_tail() {
        for dir in [-1.,1.] {
            let mut rig = Rig::default();
            let mut prev = rig.sample(0,0,0.,0.);
            for i in 1..=240 {
                let a = dir*TAU*i as f32/120.;
                let s = rig.sample_motion(i*16,0,i as f32/241.,a.rem_euclid(TAU),1200.,true);
                check(s);
                assert!(s.sit == 1. && s.down == 0.);
                assert!(s.pelvis.y > s.chest.y + 16.);
                assert!(distance(prev.tail[8],s.tail[8])<6.);
                assert!(distance(prev.head,s.head)<4.);
                if i >= 15 {
                    assert!((s.head_yaw-a).abs()<0.001);
                    assert!((s.head_yaw-s.yaw)*dir > 0.2);
                }
                prev = s;
            }
        }
    }

    #[test]
    fn action_gaze_covers_all_angles_and_flips_keep_the_launch_direction() {
        for i in 0..32 {
            let yaw = TAU*i as f32/32.;
            for state in [0,1,2,3,4,5,6,7,8,9,10,11,12,13,16,17,18,19,20] {
                let s = pose(state,0.45,yaw);
                assert!((s.head_yaw-yaw).abs()<0.001,"{state} {yaw}");
            }
        }
        for side in [-1.,1.] {
            let yaw = if side>0. {0.24} else {PI-0.24};
            for dir in [-1.,1.] {
                let mut rig = Rig::default();
                rig.sample_action(0,17,0.,yaw,0.,false,dir);
                for i in 1..=40 {
                    let u = i as f32/40.;
                    let s = rig.sample_action(20*i,17,u,yaw+PI,0.,false,-dir);
                    check(s);
                    assert!((s.head_yaw-yaw).abs()<0.001);
                    assert!((s.roll+TAU*smooth(u)*side*dir).abs()<0.001);
                }
            }
        }
    }

    #[test]
    fn actions_match_screen_buttons_gait_and_cues() {
        for yaw in [0., 1.1, PI, 5.67] {
            for id in 2..=4 {
                let [r, l, _, _] = pose(id, 0.5, yaw).legs;
                assert!(l.foot.x < r.foot.x);
                assert_eq!(l.pad > 0.9 && l.foot.y < 75., id != 3);
                assert_eq!(r.pad > 0.9 && r.foot.y < 75., id != 2);
            }
        }
        let at = |id| pose(id, 0.5, 0.);
        assert!(at(5).ears[0].abs() > 0.1 && pose(6, 0.38, 0.).mouth > 0.8);
        let standing = at(8);
        assert!(at(7).head.y > standing.head.y+10.);
        assert!(at(7).legs[0].foot.x < standing.legs[0].foot.x-10.);
        assert!(at(10).down > 0.3 && at(11).blink == 1. && at(12).mouth > 0.2);
        assert!(at(13).blink > 0.2 && pose(14, 0.67, 0.).down > 0.95);
        let spin = at(15);
        assert!(spin.yaw < PI && spin.head_yaw > PI);
        assert!(spin.yaw.cos() < -0.90 && at(16).mouth > 0.95);
        assert!(at(17).roll.cos() < -0.99 && at(17).head.y > 64.);
        assert!(at(18).head.y < standing.head.y-10. && at(19).legs[0].foot.x < 30.);
        assert!(at(18).legs.iter().all(|l| l.foot.y < 90.));
        for id in [1, 9] {
            let a = pose(id, 0.321, 0.337);
            let b = pose(id, 0.322, 0.337);
            assert!(distance(a.legs[0].foot, b.legs[0].foot) > 0.01);
            for (l, r) in pose(id, 0., 0.).legs.iter().zip(pose(id, 1., 0.).legs) {
                assert!(distance(l.foot, r.foot) < 0.001);
            }
        }
        let mut rig = Rig::default();
        let first = rig.sample(0, 8, 0., 0.);
        assert!(distance(first.tail[8], rig.sample(7, 8, 0., 0.).tail[8]) > 0.01);
    }

    fn check(s: Skeleton) {
        let inside = |p: Joint, margin: f32| {
            assert!((margin..=128. - margin).contains(&p.x)
                && (margin..=128. - margin).contains(&p.y) && p.z.is_finite(),
                "{p:?} margin {margin} yaw {} roll {}", s.yaw, s.roll);
        };
        inside(s.head, 34.);
        inside(s.chest, 21.);
        inside(s.waist, 21.);
        inside(s.pelvis, 21.);
        for leg in s.legs {
            for p in [leg.root, leg.knee, leg.hock, leg.foot] { inside(p, 9.); }
            assert!((0.0..=1.).contains(&leg.pad));
        }
        for p in s.tail { inside(p, 8.); }
        for pair in s.tail.windows(2) {
            assert!((distance(pair[0], pair[1]) - 7.5).abs() < 0.001);
        }
        for v in [s.sit, s.down, s.blink, s.mouth] { assert!((0.0..=1.).contains(&v)); }
    }

    #[test]
    fn entire_rig_fits_at_arbitrary_phases_and_headings() {
        for id in 0..=20 {
            for i in 0..73 {
                for j in 0..59 {
                    check(Rig::default().sample(103 * i + j, id, i as f32 / 72., j as f32 * 0.109));
                }
            }
        }
    }

    #[test]
    fn interruptions_blend_one_pose_including_partial_rolls() {
        for from in 0..=20 {
            for to in 0..=20 {
                if from == to { continue; }
                let mut rig = Rig::default();
                let start = rig.sample(0, from, 0.42, 3.1);
                let switched = rig.sample(0, to, 0.37, 0.);
                assert!(distance(start.head, switched.head) < 0.001);
                assert!(distance(start.tail[8], switched.tail[8]) < 0.001);
                for t in 1..=30 { check(rig.sample(t * 10, to, 0.37, 0.)); }
                let rest = |id| matches!(id, 0 | 10..=12);
                let goal = pose(to, 0.37, if rest(from) && rest(to) { 3.1 } else { 0. });
                // 动作混合在 210ms 内完成，转向还需要让胸胯依次跟上。
                let settle = if matches!(to,1|8|9|20) {2500} else {301};
                let actual = rig.sample(settle, to, 0.37, 0.);
                assert!(distance(actual.head, goal.head) < 0.001, "{from} -> {to}");
            }
        }
    }

    #[test]
    fn paws_land_under_shoulders_and_seated_hocks_fold_under_hips() {
        let front = pose(8, 0., -PI/2.);
        for leg in front.legs {
            assert!((leg.foot.x-leg.root.x).abs()<1.);
        }
        assert!(front.legs[0].foot.x-front.legs[1].foot.x > 20.);
        let sitting = pose(0,0.,0.);
        for i in 2..4 { assert!(sitting.legs[i].foot.y < sitting.legs[0].foot.y-2.); }
        let leap = pose(20,0.47,0.);
        assert!(distance(leap.legs[0].foot,leap.legs[2].foot)>78.);
    }

    #[test]
    fn greeting_keeps_turning_feet_and_ends_without_a_snap() {
        let mut s = pose(8,0.2,0.01);
        let start = s;
        s.greet(0.35);
        assert!(s.mouth>0.5 && s.tilt>0.1);
        assert_eq!(s.legs[0].foot.x, start.legs[0].foot.x);
        assert_eq!(s.tail[8].z, start.tail[8].z);
        let mut end = start;
        end.greet(1.);
        assert_eq!(end.tilt, start.tilt);
        assert_eq!(end.mouth, start.mouth);
    }
}
