//! 仅由渲染线程持有：所有计时都用调用者的单调毫秒数，坐标用逻辑像素。
use crate::sound::Cue;

pub struct Pose {
    pub state: u8,
    pub phase: f32, // [0,1) 连续相位，由实时骨架求值。
    pub cue: Option<Cue>,
}

type Point = (f32, f32);

/// 手势按真实光标识别；只有重心运动驱动步态。原地转身是注意力而不是脚步。
#[derive(Clone, Copy)]
pub struct Tracking {
    pub cursor: Point,
    pub center: Point,
    pub looking: bool,
    pub circling: bool,
    pub bound: Option<f32>,
}
const LIE_AT: i64 = 15_000;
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
            Listen | Wake | Roll => 800,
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
    time: Option<i64>,
    last_move: Option<i64>,
    speed: f32,
    running: bool,
    stride: f32,
    sweeps: [Sweep; 4],
}

impl Motion {
    fn moving(&self, now: i64) -> bool {
        self.last_move.is_some_and(|t| now.saturating_sub(t) < 120)
    }

    fn update(&mut self, now: i64, tracking: Tracking, allow_shake: bool) -> (bool, Option<Action>) {
        let point = tracking.cursor;
        let prev = self.time.replace(now);
        let dt = now.saturating_sub(prev.unwrap_or(now)).max(1);
        let dist = distance(tracking.center, self.point);
        let moved = prev.is_some() && dist > 0.;
        self.point = tracking.center;
        if !allow_shake || prev.is_none() || dt > 200 {
            for (s, pos) in self.sweeps.iter_mut().zip([point.0, point.1, point.0, point.1]) {
                *s = Sweep { extreme: pos, direction: 0., strokes: [i64::MIN; 4] };
            }
        }

        let moving = self.moving(now);
        if moving {
            // 换挡不重置步态，按实际移动速度逐步加快，慢下来时自然收脚。
            let cycles = (self.speed/230.).clamp(0.65, 3.4);
            self.stride = (self.stride + dt as f32 * cycles * 0.001).fract();
        } else {
            self.stride = 0.;
            self.running = false;
        }
        let speed = dist * 1000. / dt as f32;
        if moved && !moving {
            self.speed = speed;
        } else {
            self.speed += (speed - self.speed) * dt as f32 / (32. + dt as f32);
        }
        if moved {
            self.last_move = Some(now);
            self.running = self.speed >= if self.running { 360. } else { 540. };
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
    buttons: u32,
    tap: Option<(u32, i64, Point)>,
    origin: Point,
    drag: Option<i64>,
    action: Option<Action>,
    started: i64,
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
            2000.. => (0, cycle(rest - 2000, 2000)),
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
        let (moved, shake) = self.motion.update(now, tracking, !input && buttons == 0 && !tracking.circling);
        let rest = now.saturating_sub(self.active_at);
        // 小幅挪动可以吸引醒着的猫转头，但不会让它起步或从睡梦中跳起。
        let waking = moved && rest >= LIE_AT;
        if moved || input || buttons != 0 || busy || shake.is_some() || (tracking.looking && rest < LIE_AT) {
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

        // 新按键可打断任何动作；强摇可打断呼噜、唤醒。连续输入不重置同一动作。
        let next = if down != 0 {
            Some(self.press(now, point, down, buttons))
        } else if volume_key {
            Some(Meow)
        } else if wheel != 0 {
            Some(Roll)
        } else if shake == Some(SpinFall) && matches!(self.action, None | Some(PurrTurn | Wake)) {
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
        // 刚醒时轻移可以伸展；持续行走或长距离甩动直接从当前睡姿过渡到追逐。
        if self.action == Some(Wake) && (tracking.bound.is_some() || self.motion.running
            || (moved && now.saturating_sub(self.started) >= 110)) {
            self.action = None;
        }
        // 摔倒后星星散去再起身，按键和新的远距离跳扑可以提前打断。
        if self.action == Some(SpinFall) {
            self.active_at = now;
            if now.saturating_sub(self.started) >= 800 && tracking.bound.is_some() {
                self.action = None;
            }
        }
        let (mut state, mut phase) = self.pose(now, busy);
        if let Some(p) = tracking.bound {
            // 伸爪、滚轮、摇晃等显式输入优先，不能每拍重置起跳时间。
            if matches!(state, 1 | 8 | 9) && buttons == 0 {
                state = 20;
                phase = p;
            }
        }
        Pose { state, phase, cue }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn travel(point: Point) -> Tracking {
        Tracking { cursor: point, center: point, looking: false, circling: false, bound: None }
    }

    #[test]
    fn looking_is_not_a_step_or_a_wake_but_keeps_gestures() {
        let mut b = Behavior::new();
        let mut aim = Tracking { cursor: (0., 0.), center: (0., 0.), looking: true, circling: false, bound: None };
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
        expect(step(&mut b, 40416, 1., 0, 0), 12, None);
        expect(step(&mut b, 40816, 1., 0, 0), 8, None);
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
            expect(pose, 17, (t == 0).then_some(Cue::Roll));
        }
        expect(b.tick(800, travel((0., 0.)), 0, 0, -1, false, false), 17, Some(Cue::Roll));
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
        info.center=(1.,0.);
        info.bound=Some(0.);
        let jump=b.tick(17016,info,0,0,0,false,false);
        assert_eq!(jump.state,20);
        assert_eq!(jump.cue,Some(Cue::Mew));
        info.center=(690.,0.);
        info.bound=None;
        assert_eq!(b.tick(17440,info,0,0,0,false,false).state,1);
    }
}
