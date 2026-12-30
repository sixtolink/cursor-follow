//! meow_core · 喵随 WebAssembly 核心。
//!
//! 用 `#[path]` 把桌面版的六个纯逻辑模块原样编进来（behavior / follow / rig / cat / face / canvas，不复制、不改原文件），
//! 这里只补它们在 crate 根上需要的东西（`sound::Cue`，无播放）和网页画板专用的 `MeowCore`：
//! 按 main.rs `App::tick` 里与平台无关的每帧顺序（tracking → behavior → rig → cat/canvas，DPI 固定 1）推进，
//! 再把猫帧按桌面版窗口放置语义（含屏幕上边界钳制）合成到整块画板，交给页面贴到 canvas。
//! 没有：窗口、钩子、托盘、音频、音量键、ini、尾坠按键挂件。
//!
//! 对页面只导出 `MeowCore`（签名冻结，见生成的 meow_core.d.ts）。

// 根目录 src/ 相对本文件（web/meow_core/src/）是 ../../../src/。
#[path = "../../../src/behavior.rs"]
pub mod behavior;
#[path = "../../../src/canvas.rs"]
pub mod canvas;
#[path = "../../../src/cat.rs"]
pub mod cat;
#[path = "../../../src/face.rs"]
pub mod face;
#[path = "../../../src/follow.rs"]
pub mod follow;
#[path = "../../../src/rig.rs"]
pub mod rig;

/// 桌面版 `src/sound.rs` 的音效编号。behavior 只拿它去重和返回，网页不播放；
/// 变体顺序必须与原文件一致（behavior 按 `cue as usize` 索引 last_sound）。
pub mod sound {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Cue { Meow, Mew, Pat, Pats, Rub, Drop, Fall, Roll, Purr }
}

use wasm_bindgen::prelude::*;

/// 猫的 128×128 逻辑坐标（与 canvas / rig 的投影一致；桌面版同一个常量是 overlay::SPR）。
const SPR: f32 = 128.;
/// 页面传离谱尺寸时保护超采样缓冲与画板缓冲。
const MAX_SIZE: i32 = 512;
const MAX_SCREEN: i32 = 8192;

/// 一只猫加一块画板。页面按帧调 `tick`，拿回整块画板的直通 RGBA。
#[wasm_bindgen]
pub struct MeowCore {
    size: i32,
    speed: i32,
    kind: i32,
    /// 上一次 tick 的画板尺寸；frame_len / frame_width / frame_height 报的是它，首次 tick 前为 0。
    screen: (i32, i32),
    board: Vec<u8>,
    /// 最后一次在画板内的指针位置；指针离开画板时沿用。
    pointer: Option<(i32, i32)>,
    /// 第一次 tick 的 t_ms，内部时间从 0 起算（与桌面版 Instant::now() 起点一致）。
    t0: Option<i64>,
    last_t: i64,
    cat_state: behavior::Behavior,
    follow: follow::Follow,
    rig: rig::Rig,
    canvas: canvas::Canvas,
}

fn clamp_size(size_px: i32) -> i32 {
    if size_px <= 0 { 96 } else { size_px.min(MAX_SIZE) }
}

fn clamp_speed(speed: i32) -> i32 {
    speed.clamp(0, 2)
}

/// 把 size×size 的直通 RGBA 猫帧放进画板 (dx, dy)（精灵左上角），越界部分裁掉。
/// 画板此前已清为全透明，源-over 到透明底就是原样拷贝，所以不做混合运算。
fn place(board: &mut [u8], w: i32, h: i32, frame: &[u8], size: i32, dx: i32, dy: i32) {
    let (w, h, size) = (w as usize, h as usize, size as usize);
    if frame.len() < size * size * 4 { return; }
    let x0 = dx.max(0) as usize;
    let y0 = dy.max(0) as usize;
    let x1 = (dx + size as i32).clamp(0, w as i32) as usize;
    let y1 = (dy + size as i32).clamp(0, h as i32) as usize;
    if x1 <= x0 || y1 <= y0 { return; }
    let cols = (x1 - x0) * 4;
    let sx = x0 as i32 - dx;
    for row in y0..y1 {
        let src = ((row as i32 - dy) as usize * size + sx as usize) * 4;
        board[row * w * 4 + x0 * 4..row * w * 4 + x0 * 4 + cols].copy_from_slice(&frame[src..src + cols]);
    }
}

#[wasm_bindgen]
impl MeowCore {
    /// `size_px`：猫画布边长 px（DPI 固定 1），桌面档位 64 迷你 / 96 小 / 128 中 / 176 大 / 224 特大；
    /// ≤ 0 取默认 96，上限 512。默认毛色 0（橘白虎斑）。
    /// `speed`：托盘速度档位，与 main.rs 的 SPEED 一致：0 慢 / 1 中（默认）/ 2 快，越界钳到 0..=2。
    #[wasm_bindgen(constructor)]
    pub fn new(size_px: i32, speed: i32) -> MeowCore {
        let size = clamp_size(size_px);
        Self {
            size,
            speed: clamp_speed(speed),
            kind: 0,
            screen: (0, 0),
            board: Vec::new(),
            pointer: None,
            t0: None,
            last_t: 0,
            cat_state: behavior::Behavior::new(),
            follow: follow::Follow::default(),
            rig: rig::Rig::default(),
            canvas: canvas::Canvas::new(size as usize),
        }
    }

    /// 换猫画布边长（规则同构造函数）；猫的跟随与动作状态保留，只重建画布。
    #[wasm_bindgen]
    pub fn set_size(&mut self, size_px: i32) {
        let size = clamp_size(size_px);
        if size != self.size {
            self.size = size;
            self.canvas = canvas::Canvas::new(size as usize);
        }
    }

    /// 换托盘速度档位：0 慢 / 1 中 / 2 快，越界钳到 0..=2。
    #[wasm_bindgen]
    pub fn set_speed(&mut self, speed: i32) {
        self.speed = clamp_speed(speed);
    }

    /// 页面核对 SHA-256 后传入分包。已经载入的品种供同一模块的所有实例复用。
    #[wasm_bindgen]
    pub fn load_coat(&self, i: i32, data: &[u8]) -> bool {
        u8::try_from(i).ok().and_then(|id| cat::parse(id, data)).is_some_and(cat::register)
    }

    /// 换毛色。越界时取最近的有效编号，分包未就绪时保留当前猫。
    #[wasm_bindgen]
    pub fn set_coat(&mut self, i: i32) {
        let id = i.clamp(0, cat::COATS.len() as i32 - 1);
        if cat::loaded(id).is_some() { self.kind = id; }
    }

    /// 推进一帧，返回整块画板的直通 RGBA8888（行主序、自上而下，长度 = frame_len()）。
    ///
    /// - `t_ms`：单调毫秒（如 performance.now()），核心自己算 dt；第一次 tick 记为 0。
    /// - `(px, py)`：指针在画板内的像素坐标。指针离开画板传 (-1, -1)（任一为负即视为离开）：
    ///   沿用最后一次在画板内的位置（还没进过画板则取画板中心），猫原地不动、照常休息入睡。
    /// - `screen_w × screen_h`：画板像素尺寸，可每帧变化（变化时重建画板缓冲，frame_len 随之变）。
    /// - `buttons`：按住掩码 L=1 / R=2 / M=4；`pressed`：自上一 tick 以来按下的边沿掩码（同位序）。
    ///   双击（60–300ms 内原地两次按同一键）由核心自己识别为扑抓 / 竖耳 / 跳跃，页面只报边沿。
    /// - `wheel`：浏览器滚轮增量的符号，向上为负（前空翻），向下为正（后空翻）。
    /// - `meow`：本 tick 触发喵叫传 1（代替音量键）；`busy`：指针处于忙碌状态传 1。
    ///
    /// 每 tick 先把画板清为全透明，再按桌面版窗口放置语义合成猫：精灵左上角 = 跟随位置，
    /// 跳扑的离地高度只向上抬、不越过画板上边；画板比猫小时越界部分裁掉。
    #[wasm_bindgen]
    pub fn tick(
        &mut self,
        t_ms: f64,
        px: i32,
        py: i32,
        screen_w: i32,
        screen_h: i32,
        buttons: i32,
        pressed: i32,
        wheel: i32,
        meow: i32,
        busy: i32,
    ) -> Vec<u8> {
        let w = screen_w.clamp(1, MAX_SCREEN);
        let h = screen_h.clamp(1, MAX_SCREEN);
        if (w, h) != self.screen {
            self.screen = (w, h);
            self.board = vec![0; (w * h * 4) as usize];
        }
        // 时间：从第一次 tick 起算且不倒退；非有限值当作时间没走。
        if t_ms.is_finite() {
            let now = t_ms.max(0.) as i64;
            let t = (now - *self.t0.get_or_insert(now)).max(self.last_t);
            self.last_t = t;
        }
        let t = self.last_t;
        // 指针离开画板：沿用最后的位置（或画板中心）。
        let point = if px < 0 || py < 0 {
            self.pointer.unwrap_or((w / 2, h / 2))
        } else {
            self.pointer = Some((px, py));
            (px, py)
        };
        let size = self.size;
        let (x, y) = self.follow.update(point, (0, 0, w, h), size, self.speed, t);
        let (cx, cy) = self.follow.center();
        let tracking = behavior::Tracking {
            cursor: (point.0 as f32, point.1 as f32),
            center: (cx, cy),
            looking: self.follow.looking,
            wake: self.follow.wake,
            circling: self.follow.circling(),
            bound: self.follow.bound_phase(t),
        };
        let (buttons, pressed) = ((buttons & 31) as u32, (pressed & 31) as u32);
        let pose = self.cat_state.tick(t, tracking, buttons, pressed, -wheel.signum(), meow != 0, busy != 0);
        self.follow.set_pose(pose.state);
        let yaw = self.follow.pose_yaw(pose.state);
        let mut s = self.rig.sample_action(t, pose.state, pose.phase, yaw, pose.speed, pose.seated_look, pose.roll_dir);
        if matches!(pose.state, 0 | 8) {
            if let Some(phase) = self.follow.delight(t) { s.greet(phase); }
        }
        // 额外离地高度不参与跟随反馈（同桌面版）：只作用于合成位置，且不越过画板上边。
        let rise = (s.rise * size as f32 / SPR).round() as i32;
        let room = y.max(0);
        let dy = y - rise.min(room);
        let frame = cat::draw(&mut self.canvas, &s, pose.state, pose.phase, cat::coat(self.kind));
        self.board.fill(0);
        place(&mut self.board, w, h, frame, size, x, dy);
        self.board.clone()
    }

    /// 上一次 tick 返回帧的字节数 = frame_width() * frame_height() * 4；首次 tick 前为 0。
    #[wasm_bindgen]
    pub fn frame_len(&self) -> u32 {
        self.board.len() as u32
    }

    /// 上一次 tick 的画板宽度 px；首次 tick 前为 0。
    #[wasm_bindgen]
    pub fn frame_width(&self) -> i32 {
        self.screen.0
    }

    /// 上一次 tick 的画板高度 px；首次 tick 前为 0。
    #[wasm_bindgen]
    pub fn frame_height(&self) -> i32 {
        self.screen.1
    }

    /// 当前版本可选的毛色数。
    #[wasm_bindgen]
    pub fn coat_count(&self) -> u32 {
        cat::COATS.len() as u32
    }

    /// 第 i 种毛色的中文名（越界回落到 0 橘白虎斑，与 cat::coat 一致）。
    #[wasm_bindgen]
    pub fn coat_name(&self, i: i32) -> String {
        cat::COATS.get(i as usize).unwrap_or(&cat::COATS[0]).name.to_string()
    }

    /// 未加载的分包只返回色点 [fur]，就绪后为 [fur, light, shade, stripe, bib, ink, iris, inner]。
    #[wasm_bindgen]
    pub fn coat_colors(&self, i: i32) -> Vec<u32> {
        let id = if (0..cat::COATS.len() as i32).contains(&i) { i } else { 0 };
        let Some(k) = cat::loaded(id) else { return vec![cat::COATS[id as usize].swatch]; };
        vec![k.fur, k.light, k.shade, k.stripe, k.bib, k.ink, k.iris, k.inner]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opaque(frame: &[u8]) -> usize { frame.chunks_exact(4).filter(|p| p[3] > 0).count() }

    #[test]
    fn tick_returns_a_transparent_board_with_the_cat_placed() {
        let mut core = MeowCore::new(96, 1);
        assert_eq!(core.frame_len(), 0);
        let frame = core.tick(5000., 400, 300, 800, 600, 0, 0, 0, 0, 0);
        assert_eq!(frame.len(), 800 * 600 * 4);
        assert_eq!(core.frame_len(), 800 * 600 * 4);
        assert_eq!((core.frame_width(), core.frame_height()), (800, 600));
        assert!(opaque(&frame) > 700);
        // 猫之外全透明，猫之内没有预乘。
        let mut rows = (usize::MAX, 0);
        for (i, p) in frame.chunks_exact(4).enumerate() {
            if p[3] == 0 { assert_eq!(p, [0, 0, 0, 0]); }
            else { let y = i / 800; rows = (rows.0.min(y), rows.1.max(y)); }
        }
        assert!(rows.0 > 200 && rows.1 < 400);
        assert_eq!(frame[3], 0);
    }

    #[test]
    fn board_resize_and_pointer_leaving_keep_the_cat_home() {
        let mut core = MeowCore::new(64, 2);
        let a = core.tick(0., 100, 100, 300, 200, 0, 0, 0, 0, 0);
        let before = opaque(&a);
        assert!(before > 200);
        let b = core.tick(16., -1, -1, 200, 150, 0, 0, 0, 0, 0);
        assert_eq!(b.len(), 200 * 150 * 4);
        assert!(opaque(&b) > 0);
        // 画板缩到比猫还小：猫先在画板外，按桌面版切屏语义自己走回来，不 panic；回来后越界部分裁掉。
        let mut c = core.tick(32., 5, 5, 32, 32, 0, 1, 0, 1, 1);
        assert_eq!(c.len(), 32 * 32 * 4);
        for i in 1..=120 {
            c = core.tick(32. + i as f64 * 16., 5, 5, 32, 32, 0, 0, 0, 0, 0);
            if opaque(&c) > 0 { break; }
        }
        assert!(opaque(&c) > 0);
    }

    #[test]
    fn inputs_clamp_and_coat_tables_match_the_desktop() {
        let mut core = MeowCore::new(-5, 99);
        let names = ["橘白虎斑","玄猫","英短蓝猫","暹罗","三花","银渐层","布偶","狸花猫","缅因猫","金渐层","德文卷毛猫","阿比西尼亚猫","曼基康","奶牛猫"];
        assert_eq!(core.kind, 0);
        assert!(!core.load_coat(257,cat::PACKS[1]));
        assert!(!core.load_coat(2,cat::PACKS[1]));
        assert_eq!(core.coat_count() as usize, names.len());
        for (i, name) in names.iter().enumerate() {
            assert_eq!(core.coat_name(i as i32), *name);
            if i > 0 { assert!(core.load_coat(i as i32, cat::PACKS[i])); }
            core.set_coat(i as i32);
            assert_eq!(core.kind, i as i32);
            // 同一画板换猫，下一帧就应使用对应毛色的描边。
            let frame = core.tick(i as f64 * 16., 128, 128, 256, 256, 0, 0, 0, 0, 0);
            let ink = cat::coat(i as i32).ink.to_be_bytes();
            assert!(frame.chunks_exact(4).any(|p| p[3] > 0 && p[..3] == ink[1..]), "{name}");
        }
        core.set_coat(99);
        assert_eq!(core.kind, names.len() as i32 - 1);
        core.set_coat(-1);
        assert_eq!(core.kind, 0);
        assert_eq!(core.coat_name(42), cat::COATS[0].name);
        assert_eq!(core.coat_colors(1), vec![0x393444, 0x57505e, 0x2b2839, 0x242231, 0x494450, 0x1d1927, 0xeaa733, 0xcd8194]);
        core.set_speed(-1);
        core.set_coat(6);
        core.set_size(4096);
        let frame = core.tick(f64::NAN, 0, 0, 50, 50, 255, 255, 5, 1, 1);
        assert_eq!(frame.len(), 50 * 50 * 4);
        let again = core.tick(-1., 0, 0, 50, 50, 0, 0, 0, 0, 0);
        assert_eq!(again.len(), frame.len());
    }
}
