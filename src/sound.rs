//! 真猫录音内嵌到程序。渲染线程只提交最新请求，后台线程负责音量与播放。
//! 录音来源、授权和剪辑见 sounds/README.md。无音频设备时猫照常运行。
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
                let pcm = render(cue, (request >> 8) as u8, *take);
                if inbox.load(Ordering::Acquire) == IDLE {
                    if let Some(sink) = sink.as_mut() { sink.play(&pcm, RATE as u32); }
                    *take = take.wrapping_add(1);
                }
            }
        }
    }
}

// 原始 PCM 是 22050 Hz、单声道、有符号小端 16 位。长短叫各轮换两段录音。
fn render(cue: Cue, volume: u8, take: u32) -> Vec<i16> {
    let raw: &[u8] = match cue {
        Cue::Meow if take % 2 == 0 => include_bytes!("../sounds/meow-a.pcm"),
        Cue::Meow => include_bytes!("../sounds/meow-b.pcm"),
        Cue::Mew if take % 2 == 0 => include_bytes!("../sounds/mew-a.pcm"),
        Cue::Mew => include_bytes!("../sounds/mew-b.pcm"),
        Cue::Pat => include_bytes!("../sounds/pat.pcm"),
        Cue::Pats => include_bytes!("../sounds/pats.pcm"),
        Cue::Rub => include_bytes!("../sounds/rub.pcm"),
        Cue::Drop => include_bytes!("../sounds/drop.pcm"),
        Cue::Fall => include_bytes!("../sounds/fall.pcm"),
        Cue::Roll => include_bytes!("../sounds/roll.pcm"),
        Cue::Purr => include_bytes!("../sounds/purr.pcm"),
    };
    let gain = i32::from(volume.min(100));
    raw.chunks_exact(2).map(|b| {
        (i32::from(i16::from_le_bytes([b[0], b[1]])) * gain / 100) as i16
    }).collect()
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
        let durations = [700..=1050, 450..=630, 200..=230, 440..=460, 310..=330,
                         490..=510, 380..=400, 790..=810, 1890..=1910];
        for (cue, ms) in CUES.into_iter().zip(durations) {
            for take in 0..4 {
                let pcm = render(cue, 100, take);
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
            let full = render(cue, 100, 0);
            let half = render(cue, 50, 0);
            assert!(render(cue, 0, 0).iter().all(|&x| x == 0));
            assert_eq!(render(cue, 255, 0), full);
            assert!((rms(&half) / rms(&full) - 0.5).abs() < 0.002);
        }
    }

    #[test]
    fn calls_alternate_recordings() {
        for cue in [Cue::Meow, Cue::Mew] {
            let first = render(cue, 100, 0);
            let second = render(cue, 100, 1);
            assert_ne!(&first[..2000], &second[..2000]);
            assert_eq!(first, render(cue, 100, 2));
        }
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
