//! 三维骨架。只混合局部姿态，之后才解脚、累积尾链和正交投影。
use std::f32::consts::{PI, TAU};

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
    pub chest: Joint,
    pub head: Joint,
    pub legs: [Leg; 4], // 猫自身的前左、前右、后左、后右
    pub tail: [Joint; 9],
    pub yaw: f32,
    pub head_yaw: f32,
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
            tail_lag: lerp(self.tail_lag, b.tail_lag),
        }
    }

    fn project(self) -> Skeleton {
        let (s, c) = self.yaw.sin_cos();
        let (sr, cr) = self.roll.sin_cos();
        let project = |p: Joint| {
            // 绕竖轴转身，再绕相机视轴翻滚。保留以逻辑像素表示的深度，越大越近。
            let x = p.x * c - p.z * s;
            let y = p.y - 64.;
            Joint { x: 64. + x * cr - y * sr, y: 64. + x * sr + y * cr, z: p.x * s + p.z * c }
        };
        let hip = self.hip;
        let chest = hip.offset(self.spine.x, self.spine.y, self.spine.z);
        let head = chest.offset(self.neck.x, self.neck.y, self.neck.z);
        let legs = std::array::from_fn(|i| {
            let fore = i < 2;
            let side = if i % 2 == 0 { 1. } else { -1. };
            let base = if fore { chest } else { hip };
            let root = base.offset(if fore { 0. } else { -2. }, 3., 10. * side);
            let d = self.feet[i];
            let foot = base.offset(d.x, d.y, d.z);
            // 前肘向后，腕部收向爪垫；后腿折成膝向前、跗关节向后的 Z 形。
            // 迈步、抬爪或起跳时由足端距离控制折叠量，不把脚牵离落点。
            let reach = (root.x-foot.x).hypot(root.y-foot.y).hypot(root.z-foot.z);
            let bend = 1. - smooth((reach-15.)/24.);
            let knee = root.blend(foot, 0.42).offset(
                if fore { 5.*bend } else { -11.*bend }, -2.*bend, 0.);
            let hock = root.blend(foot, 0.81).offset(
                if fore { 1.5*bend } else { 6.*bend }, -1.6*bend, 0.);
            Leg { root: project(root), knee: project(knee), hock: project(hock), foot: project(foot), pad: self.pads[i] }
        });
        Skeleton {
            pelvis: project(hip), chest: project(chest), head: project(head), legs,
            tail: self.tail().map(project), yaw: self.yaw, head_yaw: self.yaw + self.look,
            tilt: self.tilt, ears: self.ears, blink: self.blink, mouth: self.mouth,
            sit: self.sit, down: self.down, roll: self.roll, rise: self.rise, greeting: None,
        }
    }

    fn tail(self) -> [Joint; 9] {
        let mut joint = self.hip.offset(4. - 6. * self.down, -3., 0.);
        let mut chain = [joint; 9];
        // 节间相对弯角与摆动波沿链累积；卧下时由向上翘变成向侧面环抱。
        let mut pitch = 0.12 - 0.36 * self.down + 0.22 * self.tuck;
        let mut twist = -0.54 * self.yaw.sin() + self.tail_lag;
        for (i, end) in chain[1..].iter_mut().enumerate() {
            pitch += 0.038 * (self.wag - i as f32 * 0.43).sin();
            twist += 0.075 * (self.wag - i as f32 * 0.62).cos();
            let (up, radius) = pitch.sin_cos();
            let (side, back) = twist.sin_cos();
            joint = joint.offset(7.5 * radius * back, -7.5 * up, 7.5 * radius * side);
            *end = joint;
            pitch += 0.37 - 0.17 * self.down + 0.11 * self.tuck;
            twist += 0.47 * self.down - 0.07 * self.sit - 0.07 * self.yaw.sin();
        }
        chain
    }
}

impl Pose {
    fn target(time_ms: i64, state: u8, phase: f32, yaw: f32) -> Self {
        let u = phase.clamp(0., 1.);
        let a = TAU * u;
        let mut p = Self {
            yaw,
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
        let mut breath = 0.;
        if matches!(state, 0 | 2..=6 | 13 | 16) {
            // 胸胯斜向左前；脖子单独转向观众，按键不随指针方向镜像。
            p.yaw = -0.82;
            p.look = -0.58;
            p.sit = 1.;
            breath = 1.3 * a.sin();
        }
        match state {
            0 => p.blink = pulse(u, 0.61, 0.67, 0.74),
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
                p.tilt = -0.17 * lick;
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
            10..=12 => {
                p.down = match state { 10 => smooth(u), 11 => 1., _ => 1. - smooth(u) };
                p.tilt = -0.12 * p.down;
                p.blink = smooth((p.down - 0.2) / 0.6);
                breath = p.down * 1.25 * a.sin();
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
                p.down = smooth(2.*fall-1.) * (1.-smooth((u-0.88)/0.12));
                spin = 1. - smooth(2.*fall-1.);
                p.tilt = 0.15*(2.*TAU*fall).sin() - 0.10*p.down + 0.17*sway;
                p.look = 0.19*sway;
                p.ears = [0.15*sway, -0.15*sway];
                p.blink = 0.85;
                lift = 6.*pulse(fall,0.,0.5,1.) + 3.*pulse(u,0.34,0.38,0.43);
            }
            15 => {
                p.yaw += TAU * smooth(u);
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
        let hip_y = 80. + 13. * sit + 15. * down - 6. * stretch - lift - 3. * tuck;
        let chest_y = 80. + 15. * down + 12. * stretch - lift - breath - 8. * tuck;
        let head_y = 57. - 8. * sit + 29. * down + 22. * stretch + 10. * reach
            - 5. * slap + 6. * lick + 2. * p.mouth * lick - lift - breath - 5. * tuck;
        p.hip = Joint { x: 19. - 4. * tuck, y: hip_y, z: 0. };
        p.spine = Joint { x: -29. + 7. * tuck, y: chest_y - hip_y, z: 0. };
        p.neck = Joint { x: -14. + sit + 9. * tuck, y: head_y - chest_y, z: 0. };
        for i in 0..4 {
            let fore = i < 2;
            let side = if i % 2 == 0 { 1. } else { -1. };
            let height = if fore { chest_y } else { hip_y };
            // 站立时脚掌锁在地面，躯干呼吸不带动爪。前后脚略错开，避免侧视重叠。
            let mut d = Joint {
                x: if fore { -3. - 2.*sit } else { -4. - 3.*sit } + side * 2.5 * (1. - sit),
                y: 108. - height - if fore { 0. } else { 4.*sit + 2.*down },
                z: side * if fore { 8.6 - 0.5*sit } else { 9.4 + sit },
            };
            let mut pad = 0.;
            let step = a + if side < 0. { PI } else { 0. };
            if state == 9 {
                // 四拍行走，摆动半周期抬爪；支撑半周期向后蹬。
                let stride = step + if fore { 0. } else { 0.65 * PI };
                d.x += 8. * stride.cos();
                d.y -= 8. * stride.sin().max(0.).powi(2);
            } else if state == 1 {
                // 奔跑在伸展时腾空，前后腿成对收拢，左右落脚略有先后。
                let stride = a + side * 0.47;
                d.x += if fore { -16. } else { 15. } * stride.cos();
                d.y -= lift + 6. * (step.sin() + 0.3).max(0.);
                pad = smooth((lift - 4.) / 5.) * 0.36;
            }
            d.y -= spin * 8. * (step * 3.).sin().max(0.);
            d.y -= leap * (27. + side * 3.) + 5. * bound;
            d.x += if fore { -26. } else { 25. } * bound;
            d.x += if fore { -22. * stretch - 14. * down - 25. * reach } else { 9. * reach };
            if fore {
                pad += reach;
                // 坐姿局部坐标下的两个击打目标，换算到屏幕约为 x=22、83。
                if state == 4 || state == (if i == 1 { 2 } else { 3 }) {
                    let target = Joint { x: -20. + 21. * side, y: -16., z: 13. + 22. * side };
                    d = d.blend(target, slap);
                    pad = slap;
                }
                if i == 1 && lick > 0. {
                    d = d.blend(Joint { x: -21., y: -6. - 3. * p.mouth, z: 5. }, lick);
                    pad = lick;
                }
            }
            let curled = Joint { x: -4., y: if fore { 9. } else { 17. }, z: side * 13. };
            p.feet[i] = d.blend(curled, tuck);
            p.pads[i] = mix(pad, 1., tuck);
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
    pivot: [Pivot; 4],
    run: f32,
    phase: f32,
}

fn unwrap_angle(previous: f32, next: f32) -> f32 {
    previous + (next - previous + PI).rem_euclid(TAU) - PI
}

impl Rig {
    fn turn(&mut self, p: &mut Pose, dt: f32) {
        if self.state != Some(8) {
            self.pivot = [Pivot { planted: p.yaw, progress: 0. }; 4];
            return;
        }
        // 已平滑的目标先驱动头；胸胯略迟，再沿尾链传递。
        let lead = (p.yaw - self.heading) * (-dt / 42.).exp();
        p.look = lead.clamp(-0.6, 0.6);
        p.yaw -= p.look;
        p.tail_lag = -0.72 * p.look;
        let (s, c) = p.look.sin_cos();
        p.neck.z = p.neck.x * s;
        p.neck.x *= c;
        for (i, foot) in p.feet.iter_mut().enumerate() {
            let threshold = if i == 0 || i == 3 { 0.17 } else { 0.39 };
            self.pivot[i].step(foot, if i < 2 { -10. } else { 19. }, p.yaw, threshold, dt);
        }
    }

    pub fn sample(&mut self, time_ms: i64, state: u8, phase: f32, yaw: f32) -> Skeleton {
        let dt = time_ms.saturating_sub(self.last).max(0) as f32;
        self.last = time_ms;
        let changed = self.state != Some(state);
        let gait = matches!(state, 1 | 9);
        let shift = gait && matches!(self.state, Some(1 | 9));
        if shift && changed && dt == 0. { return self.current.project(); }
        if self.state.is_none() {
            self.start = i64::MIN;
        } else if changed && !shift {
            // 打断从当前混合值接手，不回到上一动作的起点。
            self.from = self.current;
            self.start = time_ms;
            self.heading = self.current.yaw;
        }
        // 一次冲刺尚未落地，不因重复输入倒回蓄力。
        self.phase = if state == 20 && !changed { self.phase.max(phase) } else { phase };
        let mut goal = if gait {
            // 换挡时两套步态共用行为层当前相位，只渐变走跑权重。
            let run = if state == 1 { 1. } else { 0. };
            if !shift { self.run = run; } else if !changed {
                self.run += (run - self.run).clamp(-dt / 95., dt / 95.);
            }
            Pose::target(time_ms, 9, phase, yaw).blend(Pose::target(time_ms, 1, phase, yaw), self.run)
        } else {
            Pose::target(time_ms, state, self.phase, yaw)
        };
        if self.state.is_some() { goal.yaw = unwrap_angle(self.heading, goal.yaw); }
        if state == 8 { self.turn(&mut goal, dt); }
        self.heading = goal.yaw;
        let ms = match state {
            0 => 210.,
            2..=4 => 90.,
            1 | 9 => 125.,
            20 => 70.,
            _ => 150.,
        };
        let t = smooth(time_ms.saturating_sub(self.start) as f32 / ms);
        if self.state.is_some() && t < 1. {
            goal.roll = unwrap_angle(self.from.roll, goal.roll);
            goal.wag = unwrap_angle(self.from.wag, goal.wag);
            self.current = self.from.blend(goal, t);
        } else {
            self.current = goal;
        }
        self.state = Some(state);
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
            (left.head, 40., 57.), (left.chest, 54., 80.), (left.pelvis, 83., 80.),
            (sit.head, 48., 49.), (sit.chest, 57., 80.), (sit.pelvis, 77., 93.),
        ] {
            assert!((j.x - x).hypot(j.y - y) < 1., "{j:?}");
        }
        assert!(sit.head_yaw.sin() < -0.95 && sit.head_yaw.cos() > 0.);
        let right = pose(8, 0., PI);
        assert!(left.legs[0].root.z > left.legs[1].root.z);
        assert!(right.legs[0].root.z < right.legs[1].root.z);
        assert!((left.head.x + right.head.x - 128.).abs() < 0.01);
        assert!((left.legs[0].foot.y + 8. - 116.).abs() < 1.);
        let front = pose(8, 0., 1.5 * PI);
        let back = pose(8, 0., PI / 2.);
        assert!(back.head.z < back.pelvis.z && front.head.z > front.pelvis.z);
        assert!(front.legs[0].foot.x > front.legs[1].foot.x);
        assert!(back.tail[0].z > back.chest.z && front.tail[0].z < front.chest.z);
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
            assert!((now.chest.x * 19. + now.pelvis.x * 10. - 29. * 64.).abs() < 0.01);
            assert!((distance(now.chest, now.pelvis) - 29.).abs() < 0.01);
            assert!(now.head_yaw > now.yaw && now.yaw >= last.yaw);
            for (a, b) in last.legs.iter().zip(now.legs) {
                assert!(distance(a.foot, b.foot) < 14. && b.pad == 0.);
                lifted |= b.foot.y < 105.;
                planted |= i > 10 && distance(a.foot, b.foot) < 0.01;
            }
            last = now;
        }
        assert!(lifted && planted);
        for yaw in [-PI, -0.001, 0., PI] {
            assert!(distance(pose(0, 0., yaw).head, pose(0, 0., 0.).head) < 0.001);
        }
    }

    #[test]
    fn bound_has_one_anticipation_flight_and_landing() {
        for yaw in [0., 0.71, PI, 4.73] {
            let at = |u| pose(20, u, yaw);
            assert!(at(0.1).chest.y > at(0.).chest.y + 5.);
            assert!(at(0.47).rise > 20. && at(1.).rise == 0.);
            assert!(at(0.47).head.y < 42. && at(0.47).legs.iter().all(|l| l.foot.y < 82.));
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
        let at_switch = rig.sample(160, 1, 0.25, 1.3);
        assert!(distance(at_switch.legs[0].foot, pose(9, 0.25, 1.3).legs[0].foot) < 0.01);
        let later = rig.sample(271, 1, 0.43, 1.3);
        assert!(distance(later.legs[0].foot, pose(1, 0.43, 1.3).legs[0].foot) < 0.01);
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
        assert!(at(7).head.y > 72. && at(7).legs[0].foot.x < 33.);
        assert!(at(10).down > 0.3 && at(11).blink == 1. && at(12).mouth > 0.2);
        assert!(at(13).blink > 0.2 && pose(14, 0.67, 0.).down > 0.95);
        assert!(at(15).yaw.cos() < -0.99 && at(16).mouth > 0.95);
        assert!(at(17).roll.cos() < -0.99 && at(17).head.y > 64.);
        assert!(at(18).head.y < 42. && at(19).legs[0].foot.x < 30.);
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
                let goal = pose(to, 0.37, 0.);
                let actual = rig.sample(301, to, 0.37, 0.);
                assert!(distance(actual.head, goal.head) < 0.001);
            }
        }
    }

    #[test]
    fn paws_land_under_shoulders_and_seated_hocks_fold_under_hips() {
        let front = pose(8, 0., -PI/2.);
        let span = |i:usize| (front.legs[i].foot.x-front.legs[i+1].foot.x).abs();
        assert!((13.0..=18.).contains(&span(0)));
        assert!(span(2) < 22.);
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
