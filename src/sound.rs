//! 单声道离线合成。渲染线程只写一个可覆盖的请求，合成和平台的声音输出（platform::PcmSink：Windows PlaySoundW，
//! mac/Linux cpal）都在同一后台线程；没有音频设备时猫照常运行、无声。
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Meow,
    Mew,
    Pat,
    Pats,
    Rub,
    Drop,
    Fall,
    Roll,
    Purr,
}

const CUES: [Cue; 9] = [
    Cue::Meow, Cue::Mew, Cue::Pat, Cue::Pats, Cue::Rub,
    Cue::Drop, Cue::Fall, Cue::Roll, Cue::Purr,
];
const RATE: usize = 22050;

// 高字节为非零音量，低字节为 Cue；高字节 0 留给控制消息。
const IDLE: u16 = 0;
const STOP: u16 = 1;
const EXIT: u16 = 2;

pub struct Audio {
    pending: Arc<AtomicU16>,
    worker: Option<JoinHandle<()>>,
    last: Option<(Cue, Instant)>,
}

impl Audio {
    pub fn new() -> Self {
        let pending = Arc::new(AtomicU16::new(IDLE));
        let inbox = pending.clone();
        let worker = thread::Builder::new()
            .name("meow-audio".into())
            .spawn(move || run(&inbox))
            .ok();
        Self {
            pending,
            worker,
            last: None,
        }
    }

    fn send(&self, command: u16) {
        self.pending.store(command, Ordering::Release);
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
    }

    pub fn play(&mut self, cue: Cue, volume: u8) {
        if volume == 0 {
            self.stop();
            return;
        }
        // 连续相同输入不要反复把叫声或呼噜切回起音。换动作或静音不受限。
        let gap = match cue {
            Cue::Purr => 1200,
            Cue::Meow | Cue::Mew => 240,
            _ => 65,
        };
        let now = Instant::now();
        if let Some((prev, at)) = self.last {
            if prev == cue && now.duration_since(at) < Duration::from_millis(gap) {
                return;
            }
        }
        self.last = Some((cue, now));
        self.send((u16::from(volume.min(100)) << 8) | cue as u16);
    }

    pub fn stop(&mut self) {
        self.last = None;
        self.send(STOP);
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        // 不在渲染线程 join；工作线程退出时同步停止播放再释放缓冲区。
        self.send(EXIT);
    }
}

fn run(inbox: &AtomicU16) {
    let mut sink = crate::platform::pcm_sink();
    let mut takes = [0u32; CUES.len()];
    loop {
        match inbox.swap(IDLE, Ordering::AcqRel) {
            IDLE => thread::park(),
            EXIT => break,
            STOP => {
                if let Some(sink) = sink.as_mut() { sink.stop(); }
            }
            request => {
                let cue = CUES[(request & 0xff) as usize];
                let take = &mut takes[cue as usize];
                let pcm = synth(cue, (request >> 8) as u8, *take);
                if inbox.load(Ordering::Acquire) == IDLE {
                    if let Some(sink) = sink.as_mut() { sink.play(&pcm, RATE as u32); }
                    *take = take.wrapping_add(1);
                }
            }
        }
    }
}

// 三次插值包络，起落两端斜率为 0。
fn rise(x: f32) -> f32 {
    let t = x.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// m → ia → ow：闭口鼻音、张嘴共振、收圆。让共振峰随口型走，而非固定谐波增益。
fn voice(u: f32, t: f32, kitten: bool, take: usize, phase: &mut f32, air: f32) -> f32 {
    let open = rise((u - 0.06) / 0.30) * rise((0.92 - u) / 0.38);
    let (top, turn, span) = [
        (0.32, 0.46, 215.0),
        (0.40, 0.46, 250.0),
        (0.28, 0.39, 155.0),
        (0.49, 0.54, 205.0),
    ][take];
    let down = rise((u - turn) / 0.53);
    let mut hz = 320.0 + span * rise(u / top) - 235.0 * down;
    hz += 8.0 * (TAU * 7.1 * t).sin() + 4.0 * (TAU * 13.4 * t).sin() + 12.0 * air;
    if kitten {
        hz = hz * 1.32 + 58.0 + 68.0 * down;
    }
    *phase = (*phase + TAU * hz / RATE as f32) % TAU;
    let f1 = (650.0 + 520.0 * open) * if kitten { 1.22 } else { 1.0 };
    let f2 = 2450.0 - 790.0 * rise((u - 0.18) / 0.65);
    let mut tone = 0.45 * phase.sin();
    for h in 2..=7 {
        let f = hz * h as f32;
        let peak = |center: f32| 1.0 / (1.0 + ((f - center) / 240.0).powi(2));
        let strength = 0.10 + open * (0.82 * peak(f1) + 0.48 * peak(f2));
        tone += strength * (*phase * h as f32).sin() / h as f32;
    }
    let breath = (0.08 + 0.14 * (1.0 - open)) * air;
    let loudness = (0.54 + 0.46 * open) * rise(u / 0.11) * rise((1.0 - u) / 0.38);
    (tone + breath) * loudness
}

// 从落爪瞬间开始计时；软垫低频下滑，表面细碎摩擦衰减更快。
fn pat(t: f32, hz: f32, air: f32) -> f32 {
    if !(0.0..0.09).contains(&t) {
        return 0.0;
    }
    let tap = (TAU * hz * t * (1.0 - 3.5 * t)).sin();
    let env = rise(t / 0.003) * rise(1.0 - t / 0.09);
    env * (0.52 * tap + 1.4 * air * (-55.0 * t).exp())
}

fn synth(cue: Cue, volume: u8, take: u32) -> Vec<i16> {
    let v = (take % 4) as usize;
    let ms = match cue {
        Cue::Meow => [540, 610, 460, 575][v],
        Cue::Mew => [280, 320, 255, 305][v],
        Cue::Pat => 90,
        Cue::Pats => 310,
        Cue::Rub => 290,
        Cue::Drop => 220,
        Cue::Fall => 410,
        Cue::Roll => 500,
        Cue::Purr => 1500,
    };
    let count = RATE * ms / 1000;
    let mut pcm = Vec::with_capacity(count);
    let mut noise = take ^ 0x63ba_9f42;
    let (mut air, mut low, mut phase) = (0.0f32, 0.0f32, 0.0f32);
    let gain = 24000.0 * (volume.min(100) as f32 / 100.0);
    for i in 0..count {
        let t = i as f32 / RATE as f32;
        let u = i as f32 / (count - 1) as f32;
        noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
        let white = noise as i32 as f32 / 2147483648.0;
        air += 0.25 * (white - air);
        low += 0.064 * (air - low);
        let x = match cue {
            Cue::Meow | Cue::Mew => voice(u, t, cue == Cue::Mew, v, &mut phase, air),
            Cue::Pat => pat(t, 198.0, air),
            Cue::Pats => {
                pat(t, 216.0, air) + 0.85 * pat(t - 0.104, 180.0, air)
                    + 0.73 * pat(t - 0.220, 204.0, air)
            }
            Cue::Rub => {
                let brush = (TAU * u).sin().abs();
                (0.26 + 0.9 * brush) * (0.45 * air + 1.14 * low)
            }
            Cue::Drop => {
                pat(t, 123.0, air) + 0.5 * pat(t - 0.029, 158.0, air)
                    + 0.32 * pat(t - 0.122, 112.0, air)
            }
            Cue::Fall => {
                let sweep = (TAU * t * (485.0 - 184.0 * u)).sin();
                (0.17 * sweep + 1.45 * low + 0.22 * air) * rise((1.0 - u) / 0.45)
            }
            Cue::Roll => {
                let tumble = (TAU * (3.0 * u + u * u)).cos();
                (1.3 + 0.65 * tumble) * low + 0.44 * pat(t, 154.0, air)
                    + 0.39 * pat(t - 0.208, 128.0, air) + 0.3 * pat(t - 0.403, 110.0, air)
            }
            Cue::Purr => {
                // 呼吸起伏调制约 25 Hz 喉振；谐波让小扬声器也能听到。
                let breath = (TAU * 0.81 * t).sin();
                phase += TAU * (25.0 + 1.6 * breath + 2.0 * low) / RATE as f32;
                let pulse = (0.5 + 0.5 * phase.cos()).powi(3);
                let hum = 0.19 * (phase * 3.0).sin() + 0.14 * (phase * 5.0).sin();
                let env = (0.58 + 0.42 * breath.abs()) * rise(u / 0.08) * rise((1.0 - u) / 0.17);
                env * (hum + (0.27 + 1.7 * pulse) * low + 0.49 * pulse * air)
            }
        };
        // 统一短淡入淡出与软限幅，音量放在限幅之后以保留比例。
        let edge = rise(t / 0.006) * rise((1.0 - u) / 0.075);
        pcm.push((x.tanh() * edge * gain).round() as i16);
    }
    pcm
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(samples: &[i16]) -> f32 {
        let power: f32 = samples.iter().map(|&x| (x as f32).powi(2)).sum();
        (power / samples.len() as f32).sqrt()
    }

    #[test]
    fn cues_are_audible_bounded_and_fade_to_silence() {
        let durations = [440..=630, 250..=330, 90..=90, 310..=310, 290..=290,
                         220..=220, 410..=410, 500..=500, 1500..=1500];
        for (cue, ms) in CUES.into_iter().zip(durations) {
            for take in 0..4 {
                let pcm = synth(cue, 100, take);
                let length = (pcm.len() * 1000 + RATE / 2) / RATE;
                let peak = pcm.iter().map(|x| x.unsigned_abs()).max().unwrap();
                let level = rms(&pcm);
                println!("{cue:?} #{take}: {length} ms, peak {peak}, rms {level:.0}");
                assert!(ms.contains(&length));
                assert_eq!((pcm[0], pcm[pcm.len() - 1]), (0, 0));
                assert!((500.0..11500.0).contains(&level));
                assert!(peak <= 24000);
            }
        }
    }

    #[test]
    fn volume_is_linear_clamped_and_zero_is_silent() {
        for cue in CUES {
            let full = synth(cue, 100, 0);
            let half = synth(cue, 50, 0);
            assert!(synth(cue, 0, 0).iter().all(|&x| x == 0));
            assert_eq!(synth(cue, 255, 0), full);
            assert!((rms(&half) / rms(&full) - 0.5).abs() < 0.002);
        }
    }

    #[test]
    fn calls_vary_and_the_kitten_is_higher() {
        let meow = synth(Cue::Meow, 100, 0);
        let mew = synth(Cue::Mew, 100, 0);
        for take in 1..4 {
            let other = synth(Cue::Meow, 100, take);
            assert_ne!(meow.len(), other.len());
            assert!(meow[RATE / 10..RATE / 8] != other[RATE / 10..RATE / 8]);
        }
        // 在叫声的基频范围内取短时频谱最大值，避免把谐波过零点当基频。
        fn pitch(pcm: &[i16], percent: usize) -> usize {
            let start = pcm.len() * percent / 100;
            let frame = &pcm[start..start + 400];
            (240..960).step_by(5).max_by_key(|&hz| {
                let mut re = 0.0;
                let mut im = 0.0;
                for (i, &x) in frame.iter().enumerate() {
                    let phase = TAU * hz as f32 * i as f32 / RATE as f32;
                    re += x as f32 * phase.cos();
                    im += x as f32 * phase.sin();
                }
                (re * re + im * im) as u64
            }).unwrap()
        }
        let (a, b, c) = (pitch(&meow, 7), pitch(&meow, 38), pitch(&meow, 82));
        let kitten = pitch(&mew, 38);
        println!("meow: {a} -> {b} -> {c} Hz; mew: {kitten} Hz");
        assert!(a + 75 < b && c + 75 < b && kitten > b + 100);
    }

    #[test]
    fn burst_keeps_only_the_last_request_and_stop_wins() {
        let pending = Arc::new(AtomicU16::new(IDLE));
        let mut audio = Audio { pending: pending.clone(), worker: None, last: None };
        for cue in CUES.into_iter().cycle().take(9000) {
            audio.play(cue, 42);
            let req = pending.load(Ordering::Relaxed);
            assert_eq!(CUES[(req & 0xff) as usize], cue);
            assert_eq!(req >> 8, 42);
        }
        pending.store(IDLE, Ordering::Relaxed);
        audio.play(Cue::Purr, 42);
        assert_eq!(pending.load(Ordering::Relaxed), IDLE);
        audio.play(Cue::Pat, 0);
        assert_eq!(pending.load(Ordering::Relaxed), STOP);
        audio.play(Cue::Purr, 255);
        assert_eq!(pending.load(Ordering::Relaxed) >> 8, 100);
        audio.stop();
        assert_eq!(pending.load(Ordering::Relaxed), STOP);
        drop(audio);
        assert_eq!(pending.load(Ordering::Relaxed), EXIT);
    }

}
