//! 仅由渲染线程持有：所有计时都用调用者的单调毫秒数，坐标用逻辑像素。
use crate::sound::Cue;

pub struct Pose {
    pub state: u8,
    pub phase: f32, // [0,1) 连续相位，由实时骨架求值。
    pub speed: f32, // 步态混合轴，逻辑像素/秒。
    pub seated_look: bool,
    pub roll_dir: f32, // 正值前空翻，负值后空翻。
    pub cue: Option<Cue>,
}

type Point = (f32, f32);

/// 重心移动决定是否起步。鼠标速度控制步幅、步频和身体伸展。
#[derive(Clone, Copy)]
pub struct Tracking {
    pub cursor: Point,
    pub center: Point,
    pub looking: bool,
    pub wake: bool,
    pub circling: bool,
    pub bound: Option<f32>,
}
const LIE_AT: i64 = 15_000;
const SIT_AT: i64 = 2_000;
const SLEEP_AT: i64 = LIE_AT + 800;
const DRAG: f32 = 8.0;

fn cycle(ms: i64, period: i64) -> f32 {
    ms.rem_euclid(period) as f32 / period as f32
}

fn distance(a: Point, b: Point) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

// 单次动作与实时骨架共用状态编号，常态不排队。
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Action {
    Left = 2, Right = 3, Both = 4, Listen = 5, Lick = 6, Stretch = 7,
    Wake = 12, SpinFall = 14, PurrTurn = 15, Meow = 16, Roll = 17, Jump = 18, Pounce = 19,
}

impl Action {
    fn duration(self) -> i64 {
        use Action::*;
        match self {
            Left | Right | Both => 300,
            Jump | Pounce | Meow => 500,
            Listen | Roll => 800,
            Wake => 190,
            PurrTurn => 850,
            Lick | Stretch => 1200,
            SpinFall => 2400,
        }
    }

    fn cue(self) -> Option<Cue> {
        use Action::*;
        Some(match self {
            Left | Right => Cue::Pat,
            Both | Pounce => Cue::Pats,
            Jump | Listen | Wake => Cue::Mew,
            Meow => Cue::Meow,
            Roll => Cue::Roll,
            PurrTurn => Cue::Purr,
            Lick | Stretch | SpinFall => return None,
        })
    }
}

// 同一轴用两种幅度独立追踪极值；细碎抖动不算转向，小幅动作也不清空大幅历史。
#[derive(Default)]
struct Sweep {
    extreme: f32,
    direction: f32,
    strokes: [i64; 4],
}

impl Sweep {
    fn update(&mut self, now: i64, pos: f32, width: f32, window: i64) -> bool {
        let delta = pos - self.extreme;
        if delta * self.direction > 0. {
            self.extreme = pos;
        } else if delta.abs() >= width {
            self.direction = delta.signum();
            self.extreme = pos;
            self.strokes.rotate_left(1);
            self.strokes[3] = now;
            // 首程加三次折返，滑窗只保留这四次过阈值的时间。
            return now.saturating_sub(self.strokes[0]) <= window;
        }
        false
    }
}

#[derive(Default)]
struct Motion {
    point: Point,
    cursor: Point,
    time: Option<i64>,
    last_move: Option<i64>,
    travel_speed: f32,
    cursor_speed: f32,
    running: bool,
    stride: f32,
    sweeps: [Sweep; 4],
}

impl Motion {
    fn moving(&self, now: i64) -> bool {
        self.last_move.is_some_and(|t| now.saturating_sub(t) < 120)
    }

    fn speed(&self, now: i64) -> f32 {
        // 甩远后指针先停，追赶中的猫保留步幅。真正停住后用最后 120ms 收脚。
        let Some(last) = self.last_move else { return 0.; };
        let brake = (1. - now.saturating_sub(last) as f32 / 120.).clamp(0.,1.);
        self.cursor_speed.max(0.42*self.travel_speed).min(1500.)*brake
    }

    fn update(&mut self, now: i64, tracking: Tracking, allow_shake: bool) -> (bool, Option<Action>) {
        let point = tracking.cursor;
        let prev = self.time.replace(now);
        let dt = now.saturating_sub(prev.unwrap_or(now)).max(1);
        let dist = distance(tracking.center, self.point);
        let moved = prev.is_some() && dist > 0.;
        self.point = tracking.center;
        let seconds = dt as f32 * 0.001;
        // 以两轴位移的长度取样。限制单帧跳点，滤波时间与显示刷新率无关。
        let mouse = (distance(point,self.cursor)/seconds).min(3000.);
        self.cursor = point;
        if prev.is_none() || dt > 200 {
            self.cursor_speed = 0.;
        } else if prev != Some(now) {
            self.cursor_speed += (mouse-self.cursor_speed)*(1.-(-seconds/0.048).exp());
        }
        if !allow_shake || prev.is_none() || dt > 200 {
            for (s, pos) in self.sweeps.iter_mut().zip([point.0, point.1, point.0, point.1]) {
                *s = Sweep { extreme: pos, direction: 0., strokes: [i64::MIN; 4] };
            }
        }

        let moving = self.moving(now);
        let speed = dist / seconds;
        if moved && !moving {
            self.travel_speed = speed;
        } else {
            self.travel_speed += (speed - self.travel_speed) * dt as f32 / (32. + dt as f32);
        }
        if moved { self.last_move = Some(now); }
        if moving {
            // 全部速度共享同一只脚的周期，越过走跑分界也不重置相位。
            let speed = self.speed(now);
            let cycles = 0.62 + 0.0026*speed.min(900.) + 0.0011*(speed-900.).max(0.);
            self.stride = (self.stride + seconds*cycles).fract();
        } else {
            self.stride = 0.;
            self.running = false;
        }
        if moved {
            // 行为编号与唤醒优先级沿用实际追赶速度，渲染不依赖这两个阈值换姿势。
            self.running = self.travel_speed >= if self.running { 360. } else { 540. };
        }

        // 两轴都要更新；大幅快速折返可以打断已经开始的呼噜。
        let [x, y, fast_x, fast_y] = &mut self.sweeps;
        let light = x.update(now, point.0, 24., 600) | y.update(now, point.1, 24., 600);
        let strong = fast_x.update(now, point.0, 64., 360) | fast_y.update(now, point.1, 64., 360);
        let shake = if strong { Some(Action::SpinFall) }
            else if light { Some(Action::PurrTurn) } else { None };
        (moved, shake)
    }
}

#[derive(Default)]
pub struct Behavior {
    motion: Motion,
    active_at: i64,
    seated_at: Option<i64>,
    buttons: u32,
    tap: Option<(u32, i64, Point)>,
    origin: Point,
    drag: Option<i64>,
    action: Option<Action>,
    started: i64,
    roll_dir: f32,
    last_sound: [Option<i64>; 9],
}

impl Behavior {
    pub fn new() -> Self { Self::default() }

    fn press(&mut self, now: i64, point: Point, down: u32, held: u32) -> Action {
        use Action::*;
        let last = self.tap.take();
        if down & 7 == 0 { return if down & 8 != 0 { Lick } else { Stretch }; }
        if (down | held) & 3 == 3 { return Both; }
        let button = down & 7;
        if let Some((previous, time, pos)) = last {
            if button == previous && (60..=300).contains(&now.saturating_sub(time))
                && distance(point, pos) <= DRAG
            {
                return match button { 1 => Pounce, 2 => Listen, _ => Jump };
            }
        }
        self.tap = Some((button, now, point));
        match button { 1 => Left, 2 => Right, _ => Both }
    }

    fn sound(&mut self, now: i64, cue: Cue) -> Option<Cue> {
        let gap = match cue {
            Cue::Pat => 100, Cue::Pats => 320, Cue::Meow => 650, Cue::Mew => 350,
            Cue::Rub => 320, Cue::Drop => 220, Cue::Purr => 1500,
            Cue::Roll => 800, Cue::Fall => 1200,
        };
        let last = &mut self.last_sound[cue as usize];
        if last.is_some_and(|t| now.saturating_sub(t) < gap) { return None; }
        *last = Some(now);
        Some(cue)
    }

    // 按住左键优先计算距按下点的总位移，跨过阈值后直到松开才结束。
    fn drag(&mut self, now: i64, point: Point, buttons: u32, down: u32) -> bool {
        let was_drag = self.drag.is_some();
        if buttons & 1 == 0 || down & 1 != 0 {
            self.origin = point;
            self.drag = None;
        } else if buttons & 3 == 3 && !was_drag {
            self.origin = point; // 两键组合不触发新拖拽
        } else if !was_drag && distance(point, self.origin) >= DRAG {
            self.drag = Some(now);
            self.tap = None;
            self.action = None; // 从左爪或双击扑抓转为拖拽
        }
        was_drag && self.drag.is_none()
    }

    fn advance(&mut self, now: i64, held: Option<Action>) {
        if let Some(a) = self.action {
            let elapsed = now.saturating_sub(self.started);
            if Some(a) == held && elapsed > 150 {
                // 伸爪中帧停住，放开再播放后半程。
                self.started = now - 150;
            } else if elapsed >= a.duration() {
                self.action = None;
            }
        }
    }

    fn pose(&self, now: i64, busy: bool) -> (u8, f32) {
        if let Some(a) = self.action {
            return (a as u8, now.saturating_sub(self.started) as f32 / a.duration() as f32);
        }
        if let Some(start) = self.drag {
            return (Action::Stretch as u8, cycle(now.saturating_sub(start), 1200));
        }
        if busy { return (13, cycle(now, 800)); }
        if self.motion.moving(now) {
            return (if self.motion.running { 1 } else { 9 }, self.motion.stride);
        }
        let rest = now.saturating_sub(self.active_at);
        match rest {
            SLEEP_AT.. => (11, cycle(rest - SLEEP_AT, 2400)),
            LIE_AT.. => (10, cycle(rest - LIE_AT, 800)),
            _ if self.seated_at.is_some() || rest >= SIT_AT => {
                let since = self.seated_at.unwrap_or_else(|| self.active_at.saturating_add(SIT_AT));
                (0, cycle(now.saturating_sub(since), 2000))
            }
            _ => (8, cycle(now, 1600)),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        now: i64,
        tracking: Tracking,
        buttons: u32,
        pressed: u32,
        wheel: i32,
        volume_key: bool,
        busy: bool,
    ) -> Pose {
        use Action::*;
        let prev = self.motion.time.unwrap_or(now);
        let now = now.max(prev);
        if self.motion.time.is_none() { self.active_at = now; }
        let down = (pressed | (buttons & !self.buttons)) & 31;
        self.buttons = buttons;
        let input = down != 0 || wheel != 0 || volume_key;
        let point = tracking.cursor;
        let rest = now.saturating_sub(self.active_at);
        let locked = rest >= LIE_AT || matches!(self.action,Some(SpinFall | Wake));
        let (moved, shake) = self.motion.update(now, tracking, !locked && !input && buttons == 0 && !tracking.circling);
        // 小幅挪动可以吸引醒着的猫转头，但不会让它起步或从睡梦中跳起。
        let waking = (tracking.wake || moved) && rest >= LIE_AT;
        if waking || moved || input || buttons != 0 || busy || shake.is_some() {
            self.seated_at = None;
            self.active_at = now;
        } else if tracking.looking && rest < LIE_AT {
            // 坐下后近处绕行只推迟入睡，呼吸相位仍从坐下时算起。
            self.active_at = now;
        }
        if wheel != 0 || volume_key { self.tap = None; }

        let dropped = self.drag(now, point, buttons, down);
        let held = match buttons & 7 {
            0 => None,
            1 if self.drag.is_some() => None,
            1 => Some(Left),
            2 => Some(Right),
            _ => Some(Both),
        };
        self.advance(now, held);

        // 新按键可打断当前动作，强摇可打断呼噜。连续输入不重置同一动作。
        let next = if down != 0 {
            Some(self.press(now, point, down, buttons))
        } else if volume_key {
            Some(Meow)
        } else if wheel != 0 {
            Some(Roll)
        } else if shake == Some(SpinFall) && matches!(self.action, None | Some(PurrTurn)) {
            shake
        } else if self.action.is_none() && !dropped {
            if waking { Some(Wake) } else { shake }
        } else {
            None
        };

        let mut cue = dropped.then_some(Cue::Drop);
        if let Some(a) = next {
            let repeat = down != 0 && matches!(a, Left | Right | Both)
                && now.saturating_sub(self.started) >= 160;
            if self.action != Some(a) || repeat {
                self.action = Some(a);
                self.started = now;
                if a == Roll { self.roll_dir = wheel.signum() as f32; }
                if a == Wake && rest < SLEEP_AT {
                    // 趴到一半被叫醒，从当前高度折返。
                    self.started -= ((SLEEP_AT-rest)*a.duration()/800).min(a.duration()-1);
                }
                cue = a.cue();
            }
        } else if self.action.is_none() {
            // 其它短动作结束后无声恢复仍按住的爪或拖拽。
            if let Some(a) = held {
                self.action = Some(a);
                self.started = now.saturating_sub(150);
            } else if self.drag.is_some() && (moved || tracking.looking) {
                cue = Some(Cue::Rub);
            }
        }
        if self.action == Some(SpinFall) {
            let before = prev.saturating_sub(self.started);
            let age = now.saturating_sub(self.started);
            // 转圈开始后 400ms 下坠、800ms 着地。跨帧只补最近一次，打断后不补播。
            if before < 800 && age >= 800 { cue = Some(Cue::Drop); }
            else if before < 400 && age >= 400 { cue = Some(Cue::Fall); }
        }
        let cue = cue.and_then(|sound| self.sound(now, sound));
        // 追赶和远距离跳扑不能跳过撑起或晕倒的收尾。
        if matches!(self.action,Some(SpinFall | Wake)) { self.active_at = now; }
        let (mut state, mut phase) = self.pose(now, busy);
        if let Some(p) = tracking.bound {
            // 伸爪、滚轮、摇晃等显式输入优先，不能每拍重置起跳时间。
            if matches!(state, 1 | 8 | 9) && buttons == 0 {
                state = 20;
                phase = p;
            }
        }
        if state == 0 {
            self.seated_at.get_or_insert_with(|| self.active_at.saturating_add(SIT_AT));
        } else {
            self.seated_at = None;
        }
        let seated_look = state == 0 && now.saturating_sub(self.active_at) < SIT_AT;
        Pose { state, phase, speed: self.motion.speed(now), seated_look, roll_dir: self.roll_dir, cue }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn travel(point: Point) -> Tracking {
        Tracking { cursor: point, center: point, looking: false, wake: false, circling: false, bound: None }
    }

    #[test]
    fn looking_is_not_a_step_or_a_wake_but_keeps_gestures() {
        let mut b = Behavior::new();
        let mut aim = Tracking { looking: true, ..travel((0.,0.)) };
        for i in 0..150 {
            aim.cursor.0 = (i % 8) as f32;
            expect(b.tick(i * 16, aim, 0, 0, 0, false, false), 8, None);
        }
        expect(b.tick(20_000, aim, 0, 0, 0, false, false), 11, None);
        aim.cursor.0 += 4.;
        expect(b.tick(20_016, aim, 0, 0, 0, false, false), 11, None);
        expect(b.tick(20_032, aim, 1, 1, 0, false, false), 2, Some(Cue::Pat));
        aim.cursor.0 += 9.;
        expect(b.tick(20_048, aim, 1, 0, 0, false, false), 7, Some(Cue::Rub));
        expect(b.tick(20_064, aim, 0, 0, 0, false, false), 8, Some(Cue::Drop));
        for (i,x) in [0., 32., 0., 32., 0.].into_iter().enumerate() {
            aim.cursor.0 = x;
            let pose = b.tick(21_000 + i as i64 * 60, aim, 0, 0, 0, false, false);
            if i == 4 { expect(pose, 15, Some(Cue::Purr)); }
        }
    }

    fn step(b: &mut Behavior, ms: i64, x: f32, held: u32, down: u32) -> Pose {
        b.tick(ms, travel((x, 0.0)), held, down, 0, false, false)
    }

    fn expect(pose: Pose, state: u8, cue: Option<Cue>) {
        assert_eq!((pose.state, pose.cue), (state, cue));
        assert!((0.0..1.0).contains(&pose.phase));
    }

    #[test]
    fn pointer_speed_drives_the_axis_at_equal_travel_speed_on_both_axes() {
        for dt in [8,16,33] {
            for mouse in [120.,560.,1100.,1500.] {
                let mut b = Behavior::new();
                for i in 0..=60 {
                    let t = i*dt;
                    let seconds = t as f32/1000.;
                    let mut aim = travel((0.,seconds*mouse));
                    aim.center = (seconds*200.,0.);
                    let pose = b.tick(t,aim,0,0,0,false,false);
                    if i == 60 {
                        assert_eq!(pose.state,9);
                        assert!((pose.speed-mouse).abs()<1.);
                    }
                }
            }
        }
    }

    #[test]
    fn speed_and_settling_are_time_based() {
        for dt in [8, 16] {
            let mut b = Behavior::new();
            expect(step(&mut b, 0, -500., 0, 0), 8, None);
            let mut x = -500.;
            for i in 1..=40 {
                x += dt as f32 * if i < 10 || i > 20 { 0.2 } else { 1.2 };
                let p = step(&mut b, i * dt, x, 0, 0);
                match i {
                    1..=9 | 32..=40 => expect(p, 9, None),
                    15..=20 => expect(p, 1, None),
                    _ => {}
                }
            }
            expect(step(&mut b, 40 * dt + 90, x, 0, 0), 9, None);
            expect(step(&mut b, 40 * dt + 120, x, 0, 0), 8, None);
        }
    }

    #[test]
    fn idle_lies_down_once_then_sleeps_and_wakes() {
        let mut b = Behavior::new();
        for (t, state) in [(0, 8), (1999, 8), (2000, 0), (15000, 10)] {
            expect(step(&mut b, t, 0., 0, 0), state, None);
        }
        assert_eq!(step(&mut b, 15400, 0., 0, 0).phase, 0.5);
        expect(step(&mut b, 15800, 0., 0, 0), 11, None);
        expect(step(&mut b, 40000, 0., 0, 0), 11, None);
        expect(step(&mut b, 40016, 1., 0, 0), 12, Some(Cue::Mew));
        expect(step(&mut b, 40176, 1., 0, 0), 12, None);
        expect(step(&mut b, 40206, 1., 0, 0), 8, None);
    }

    #[test]
    fn immediate_actions_bypass_or_interrupt_wake() {
        for wake_first in [false, true] {
            let mut b = Behavior::new();
            step(&mut b, 0, 0., 0, 0);
            step(&mut b, 20000, 0., 0, 0);
            if wake_first { step(&mut b, 20008, 1., 0, 0); }
            expect(step(&mut b, 20016, 1., 0, 1), 2, Some(Cue::Pat));
        }
    }

    #[test]
    fn short_presses_long_holds_and_chords() {
        for (button, state, cue) in [
            (1, 2, Cue::Pat), (2, 3, Cue::Pat), (4, 4, Cue::Pats), (3, 4, Cue::Pats),
        ] {
            let mut b = Behavior::new();
            expect(step(&mut b, 0, 0., 0, button), state, Some(cue));
            expect(step(&mut b, 299, 0., 0, 0), state, None);
            expect(step(&mut b, 300, 0., 0, 0), 8, None);
            expect(step(&mut b, 500, 0., button, 0), state, Some(cue));
            let held = step(&mut b, 30000, 0., button, 0);
            assert_eq!(held.phase, 0.5);
            expect(held, state, None);
            expect(step(&mut b, 30016, 0., 0, 0), state, None);
            expect(step(&mut b, 30166, 0., 0, 0), 8, None);
        }
        let mut b = Behavior::new();
        step(&mut b, 0, 0., 1, 1);
        expect(step(&mut b, 80, 0., 3, 2), 4, Some(Cue::Pats));
        expect(step(&mut b, 96, 0., 3, 0), 4, None);
    }

    #[test]
    fn double_taps_require_same_button_time_and_place() {
        for (button, state, cue) in [(1, 19, Cue::Pats), (2, 5, Cue::Mew), (4, 18, Cue::Mew)] {
            let mut b = Behavior::new();
            step(&mut b, 0, 0., 0, button);
            expect(step(&mut b, 200, 1., 0, button), state, Some(cue));
            expect(step(&mut b, 1100, 1., 0, 0), 8, None);
        }
        let mut b = Behavior::new();
        step(&mut b, 0, 0., 0, 1);
        expect(step(&mut b, 160, 20., 0, 1), 2, Some(Cue::Pat));
        expect(step(&mut b, 500, 20., 0, 1), 2, Some(Cue::Pat));
        expect(step(&mut b, 620, 20., 0, 2), 3, Some(Cue::Pat));
    }

    #[test]
    fn dragging_uses_total_displacement_and_drops_once() {
        let mut b = Behavior::new();
        step(&mut b, 0, 0., 1, 1);
        expect(step(&mut b, 16, 5., 1, 0), 2, None);
        expect(step(&mut b, 32, 8., 1, 0), 7, Some(Cue::Rub));
        expect(step(&mut b, 48, 80., 1, 0), 7, None);
        expect(step(&mut b, 400, 80., 1, 0), 7, None);
        expect(step(&mut b, 416, 70., 1, 0), 7, Some(Cue::Rub));
        expect(step(&mut b, 432, 70., 0, 0), 1, Some(Cue::Drop));
        expect(step(&mut b, 600, 70., 0, 0), 8, None);
        step(&mut b, 720, 70., 1, 1);
        expect(step(&mut b, 736, 72., 0, 0), 2, None);
    }

    #[test]
    fn busy_is_a_fallback_not_a_lock() {
        let mut b = Behavior::new();
        for (t, key, state) in [(0, 0, 13), (16, 8, 6), (32, 16, 7), (2000, 0, 13)] {
            let pose = b.tick(t, travel((0., 0.)), 0, key, 0, false, true);
            assert_eq!(pose.state, state);
        }
        expect(step(&mut b, 2016, 0., 0, 0), 8, None);
    }

    #[test]
    fn wheel_and_volume_repeats_do_not_freeze_or_spam() {
        let mut b = Behavior::new();
        for t in (0..800).step_by(8) {
            let wheel = if t < 400 { 120 } else { -120 };
            let pose = b.tick(t, travel((0., 0.)), 0, 0, wheel, false, false);
            assert_eq!(pose.phase, t as f32 / 800.);
            assert_eq!(pose.roll_dir,1.);
            expect(pose, 17, (t == 0).then_some(Cue::Roll));
        }
        let back = b.tick(800, travel((0., 0.)), 0, 0, -1, false, false);
        assert_eq!(back.roll_dir,-1.);
        expect(back, 17, Some(Cue::Roll));
        for t in (808..1308).step_by(8) {
            let pose = b.tick(t, travel((0., 0.)), 0, 0, 0, true, false);
            expect(pose, 16, (t == 808).then_some(Cue::Meow));
        }
        expect(step(&mut b, 1600, 0., 0, 0), 8, None);
    }

    #[test]
    fn light_shake_upgrades_to_fall_and_recovers() {
        let mut b = Behavior::new();
        for (i, x) in [0., 32., 0., 32.].into_iter().enumerate() {
            assert_eq!(step(&mut b, i as i64 * 60, x, 0, 0).cue, None);
        }
        expect(step(&mut b, 240, 0., 0, 0), 15, Some(Cue::Purr));
        for (t, x) in [(280, 90.), (320, 0.), (360, 90.)] {
            expect(step(&mut b, t, x, 0, 0), 15, None);
        }
        expect(step(&mut b, 400, 0., 0, 0), 14, None);
        expect(step(&mut b, 808, 0., 0, 0), 14, Some(Cue::Fall));
        expect(step(&mut b, 824, 0., 0, 0), 14, None);
        expect(step(&mut b, 1200, 0., 0, 0), 14, Some(Cue::Drop));
        expect(step(&mut b, 1600, 0., 0, 0), 14, None);
        expect(step(&mut b, 2640, 0., 0, 0), 14, None);
        assert_ne!(step(&mut b, 2800, 0., 0, 0).state, 14);
    }

    #[test]
    fn shake_filters_jitter_slow_turns_and_drags_and_supports_vertical() {
        for (distance, dt, held) in [(10., 16, 0), (90., 350, 0), (90., 16, 1), (90., 16, 0)] {
            let mut b = Behavior::new();
            let mut p = step(&mut b, 0, 0., held, held);
            for i in 1..=4 {
                p = b.tick(i * dt, travel((0., (i % 2) as f32 * distance)), held, 0, 0, false, false);
            }
            assert_eq!(p.state == 14, dt == 16 && held == 0 && distance > 10.);
            assert_ne!(p.state, 15);
        }
    }

    #[test]
    fn dragging_and_held_paws_resume_after_shortcuts() {
        let mut b = Behavior::new();
        step(&mut b, 0, 0., 1, 1);
        let drag = step(&mut b, 64, 20., 1, 0);
        assert_eq!(drag.phase, 0.);
        expect(drag, 7, Some(Cue::Rub));
        expect(b.tick(80, travel((20., 0.)), 1, 0, 1, false, false), 17, Some(Cue::Roll));
        expect(step(&mut b, 480, 20., 1, 0), 17, None);
        expect(step(&mut b, 880, 20., 1, 0), 7, None);
        expect(step(&mut b, 900, 20., 3, 2), 4, Some(Cue::Pats));
        expect(step(&mut b, 916, 20., 2, 0), 4, Some(Cue::Drop));
        expect(step(&mut b, 1300, 20., 2, 0), 3, None);
    }

    #[test]
    fn shake_tracks_incremental_motion_and_cancels_pending_sounds() {
        let mut b = Behavior::new();
        step(&mut b, 0, 0., 0, 0);
        let mut x = 0.;
        for i in 0..32 {
            x += if (i / 8) % 2 == 0 { 10. } else { -10. };
            step(&mut b, (i + 1) * 10, x, 0, 0);
        }
        expect(step(&mut b, 336, 0., 0, 0), 14, None);
        expect(step(&mut b, 350, 0., 0, 2), 3, Some(Cue::Pat));
        expect(step(&mut b, 750, 0., 0, 0), 8, None);
        expect(step(&mut b, 1150, 0., 0, 0), 8, None);
    }

    #[test]
    fn volume_between_clicks_breaks_a_double_tap() {
        let mut b = Behavior::new();
        step(&mut b, 0, 0., 0, 1);
        b.tick(80, travel((0., 0.)), 0, 0, 0, true, false);
        expect(step(&mut b, 160, 0., 0, 1), 2, Some(Cue::Pat));
    }

    #[test]
    fn repeated_clicks_and_large_clock_values_are_bounded() {
        let mut b = Behavior::new();
        let mut sounds = 0;
        let mut reached_midpoint = false;
        for i in 0..125 {
            let p = step(&mut b, (1i64 << 45) + i * 8, 0., 0, 1);
            assert_eq!(p.state, 2);
            assert!((0.0..1.0).contains(&p.phase));
            reached_midpoint |= p.phase >= 0.5;
            sounds += p.cue.is_some() as usize;
        }
        assert!(reached_midpoint);
        assert!((1..=11).contains(&sounds));
        expect(step(&mut b, i64::MAX, 0., 0, 0), 11, None);
    }

    #[test]
    fn flick_from_sleep_does_not_slide_a_sleeping_pose_across_the_screen() {
        let mut b=Behavior::new();
        let mut info=travel((0.,0.));
        b.tick(0,info,0,0,0,false,false);
        assert_eq!(b.tick(17000,info,0,0,0,false,false).state,11);
        info.cursor=(1800.,0.);
        info.wake=true;
        info.bound=Some(0.);
        let wake=b.tick(17016,info,0,0,0,false,false);
        assert_eq!(wake.state,12);
        assert_eq!(wake.cue,Some(Cue::Mew));
        assert_eq!(b.tick(17160,info,0,0,0,false,false).state,12);
        info.wake=false;
        info.center=(690.,0.);
        info.bound=None;
        assert_eq!(b.tick(17440,info,0,0,0,false,false).state,1);
    }
}
