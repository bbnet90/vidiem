//! Records the microphone while the project plays.
use crate::{app::*, tr::*};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use std::sync::Arc;
use vidiem_core::model::*;

fn listen<T: cpal::SizedSample>(d: &cpal::Device, c: cpal::StreamConfig, to: Arc<Mutex<Vec<f32>>>) -> Result<cpal::Stream, cpal::Error> where f32: cpal::FromSample<T> {
    let many = c.channels.max(1) as usize;
    d.build_input_stream::<T, _, _>(c, move |x: &[T], _| to.lock().extend(x.chunks(many).map(|c| c.iter().map(|v| <f32 as cpal::FromSample<T>>::from_sample_(*v)).sum::<f32>() / many as f32)), |_| (), None)
}
pub struct Recorder { _stream: cpal::Stream, data: Arc<Mutex<Vec<f32>>>, rate: u32, at: f64 }
impl Recorder {
    fn new(at: f64) -> anyhow::Result<Self> {
        let d = cpal::default_host().default_input_device().ok_or_else(|| anyhow::anyhow!(t("No microphone was found")))?;
        let c = d.default_input_config()?;
        let (rate, many) = (c.sample_rate(), c.channels() as usize);
        anyhow::ensure!(rate > 0 && many > 0, t("No microphone was found"));
        let data = Arc::new(Mutex::new(Vec::with_capacity(rate as usize * 60)));
        let to = data.clone();
        let config = cpal::StreamConfig { channels: c.channels(), sample_rate: rate, buffer_size: cpal::BufferSize::Default };
        use cpal::SampleFormat::*;
        let s = match c.sample_format() { I16 => listen::<i16>(&d, config, to), I32 => listen::<i32>(&d, config, to), U16 => listen::<u16>(&d, config, to), U8 => listen::<u8>(&d, config, to), _ => listen::<f32>(&d, config, to) }?;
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
                let (rate, at) = (r.rate, r.at);
                // Long recordings take a while to write
                self.post.run(move |post| {
                let file = crate::files::media().join(format!("{} {}.wav", t("Voice"), now_ms() as u64 / 1000));
                match std::fs::write(&file, vidiem_core::captions::wav_file(&v, rate as f64)) { Ok(()) => read_files(post, vec![file], Some((at, None))), Err(e) => post.say(Say::Bad(e.to_string())) }
                });
            }
        }
    }
}
