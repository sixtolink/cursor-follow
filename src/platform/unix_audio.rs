//! mac/Linux 共用的 PcmSink（§4.7）：cpal 默认输出设备，22050 Hz 单声道 → 设备采样率线性插值（相位累加），
//! 空闲时回调输出静音。没有设备 → None，猫照常运行、无声。流建好就 play()。
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, StreamConfig};

use super::PcmSink;

const RATE: f32 = 22050.0;

struct Queue { data: Vec<f32>, pos: f32 }
type Shared = Arc<Mutex<Queue>>;

struct CpalSink { _stream: cpal::Stream, queue: Shared }

impl PcmSink for CpalSink {
    fn play(&mut self, pcm: &[i16], _rate: u32) -> bool {
        let mut queue = self.queue.lock().unwrap_or_else(|p| p.into_inner());
        queue.data.clear();
        queue.data.extend(pcm.iter().map(|&s| f32::from(s) / 32768.0));
        queue.pos = 0.0;
        true
    }

    /// cpal 无同步停播语义；队列清空后下一次回调即静音，与 PlaySoundW(NULL) 效果等价。
    fn stop(&mut self) -> bool {
        let mut queue = self.queue.lock().unwrap_or_else(|p| p.into_inner());
        queue.data.clear();
        queue.pos = 0.0;
        true
    }
}

/// 下一个源样本：按 step = 22050 / 设备采样率 在源样本上推进，取线性插值；源耗尽后输出静音。
fn next_sample(queue: &mut Queue, step: f32) -> f32 {
    if queue.data.is_empty() { return 0.0; }
    let i = queue.pos as usize;
    let value = if i + 1 < queue.data.len() {
        let frac = queue.pos - i as f32;
        queue.data[i] * (1.0 - frac) + queue.data[i + 1] * frac
    } else { queue.data[i] };
    queue.pos += step;
    if queue.pos >= queue.data.len() as f32 { queue.data.clear(); queue.pos = 0.0; }
    value
}

/// cpal 的回调缓冲按帧交织（立体声是 L,R,L,R…）：一帧只推进一次源位置，各声道写同一个样本，否则立体声设备上叫声会变两倍速。
fn fill<T: SizedSample + FromSample<f32>>(shared: &Shared, out: &mut [T], step: f32, channels: usize) {
    let mut queue = shared.lock().unwrap_or_else(|p| p.into_inner());
    for frame in out.chunks_mut(channels.max(1)) {
        let value = next_sample(&mut queue, step);
        for slot in frame.iter_mut() { *slot = <T as Sample>::from_sample(value); }
    }
}

/// 在合成线程调用。
pub fn sink() -> Option<Box<dyn PcmSink>> {
    let host = cpal::default_host();
    let device = host.default_output_device()?;
    let supported = device.default_output_config().ok()?;
    let config: StreamConfig = supported.config();
    let step = RATE / config.sample_rate as f32;
    let channels = config.channels.max(1) as usize;
    let queue: Shared = Arc::new(Mutex::new(Queue { data: Vec::new(), pos: 0.0 }));
    let on_error = |e: cpal::Error| eprintln!("meow audio: {e}");
    let q = queue.clone();
    let stream = match supported.sample_format() {
        SampleFormat::F32 => device.build_output_stream::<f32, _, _>(config, move |out: &mut [f32], _| fill(&q, out, step, channels), on_error, None),
        SampleFormat::I16 => { let q = queue.clone(); device.build_output_stream::<i16, _, _>(config, move |out: &mut [i16], _| fill(&q, out, step, channels), on_error, None) }
        SampleFormat::U16 => { let q = queue.clone(); device.build_output_stream::<u16, _, _>(config, move |out: &mut [u16], _| fill(&q, out, step, channels), on_error, None) }
        SampleFormat::F64 => { let q = queue.clone(); device.build_output_stream::<f64, _, _>(config, move |out: &mut [f64], _| fill(&q, out, step, channels), on_error, None) }
        _ => return None,
    }
    .ok()?;
    stream.play().ok()?;
    Some(Box::new(CpalSink { _stream: stream, queue }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampler_walks_the_source_once_then_goes_silent() {
        let shared: Shared = Arc::new(Mutex::new(Queue { data: vec![0.25, 0.5, 0.75], pos: 0.0 }));
        let mut out = [0f32; 6];
        // 设备采样率 11025：step = 2，6 个输出样本覆盖 12 个源样本，源只有 3 个。
        fill(&shared, &mut out, 2.0, 1);
        assert!((out[0] - 0.25).abs() < 1e-6 && (out[1] - 0.75).abs() < 1e-6);
        assert!(out[2..].iter().all(|&v| v == 0.0));
    }

    #[test]
    fn stereo_frames_share_one_source_step() {
        let shared: Shared = Arc::new(Mutex::new(Queue { data: vec![0.25, 0.5], pos: 0.0 }));
        let mut out = [0f32; 6];
        // 双声道、step = 1：L,R 同值，源只被消费两次而不是四次，第三帧静音。
        fill(&shared, &mut out, 1.0, 2);
        assert_eq!(out, [0.25, 0.25, 0.5, 0.5, 0.0, 0.0]);
    }

    #[test]
    fn i16_output_round_trips_through_from_sample() {
        let shared: Shared = Arc::new(Mutex::new(Queue { data: vec![0.5], pos: 0.0 }));
        let mut out = [0i16; 2];
        fill(&shared, &mut out, 1.0, 1);
        assert!((16000..=16400).contains(&out[0]), "{}", out[0]);
        assert_eq!(out[1], 0);
    }
}
