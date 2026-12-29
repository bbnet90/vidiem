//! Records the microphone while the project plays.
use crate::{app::*, tr::*};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use std::sync::Arc;
use vidiem_core::model::*;

pub struct Recorder { _stream: cpal::Stream, data: Arc<Mutex<Vec<f32>>>, rate: u32, at: f64 }
impl Recorder {
    fn new(at: f64) -> anyhow::Result<Self> {
        let d = cpal::default_host().default_input_device().ok_or_else(|| anyhow::anyhow!(t("No microphone was found")))?;
        let c = d.default_input_config()?;
        let (rate, many) = (c.sample_rate(), c.channels() as usize);
        let data = Arc::new(Mutex::new(Vec::with_capacity(rate as usize * 60)));
        let to = data.clone();
        let config = cpal::StreamConfig { channels: c.channels(), sample_rate: rate, buffer_size: cpal::BufferSize::Default };
        let s = d.build_input_stream::<f32, _, _>(config, move |x: &[f32], _| to.lock().extend(x.chunks(many).map(|c| c.iter().sum::<f32>() / many as f32)), |_| (), None)?;
        s.play()?;
        Ok(Self { _stream: s, data, rate, at })
    }
}
impl App {
    pub fn toggle_record(&mut self) {
        match self.record.take() {
            None => { let at = self.time(); match Recorder::new(at) { Ok(r) => { self.record = Some(r); if self.p.duration() > at + 0.1 { self.play(1.0); } } Err(e) => self.toast(e.to_string(), true) } }
            Some(r) => {
                let at = self.time();
                self.player.stop();
                self.seek(at);
                let v = std::mem::take(&mut *r.data.lock());
                if v.len() < r.rate as usize / 5 { self.toast(t("Nothing was recorded"), true); return; }
                let file = crate::files::media().join(format!("{} {}.wav", t("Voice"), now_ms() as u64 / 1000));
                match std::fs::write(&file, vidiem_core::captions::wav_file(&v, r.rate as f64)) { Ok(()) => self.import(vec![file], Some((r.at, None))), Err(e) => self.toast(e.to_string(), true) }
            }
        }
    }
}
