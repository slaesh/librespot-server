use librespot_playback::audio_backend::{Sink, SinkResult};
use librespot_playback::convert::Converter;
use librespot_playback::decoder::AudioPacket;
use std::f64::consts::PI;
use std::fs::File;
use std::io::Write;
use std::time::{Duration, Instant};

const SAMPLE_RATE: u32 = 44_100;
const CHANNELS: usize = 2;

fn ms_to_frames(ms: u32) -> usize {
    (SAMPLE_RATE as usize * ms as usize) / 1000
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FifoSinkConfig {
    /// Master opt-in switch for raised-cosine fade-in/out, write-gap fade-in, and stop silence tail.
    pub smoothing_enabled: bool,
    /// Duration of raised-cosine fade-in and fade-out in milliseconds.
    pub fade_ms: u32,
    /// Duration of trailing silence written on `stop()` to flush Snapserver chunks.
    pub stop_tail_ms: u32,
    /// Inter-write pause threshold in milliseconds that triggers an automatic fade-in.
    pub write_gap_ms: u64,
}

impl Default for FifoSinkConfig {
    fn default() -> Self {
        Self {
            smoothing_enabled: false,
            fade_ms: 8,
            stop_tail_ms: 40,
            write_gap_ms: 100,
        }
    }
}

pub struct FifoSink {
    file: Option<File>,
    path: String,
    config: FifoSinkConfig,
    last_frame: (i16, i16),
    is_playing: bool,
    fade_in_pos: usize,
    fade_in_total: usize,
    last_write_end: Option<Instant>,
    scratch_buf: Vec<u8>,
}

impl FifoSink {
    #[allow(dead_code)]
    pub fn new(path: String) -> Self {
        Self::with_config(path, FifoSinkConfig::default())
    }

    pub fn with_config(path: String, config: FifoSinkConfig) -> Self {
        // Try opening on startup so we don't delay the first playback unnecessarily
        let file = match std::fs::OpenOptions::new().write(true).open(&path) {
            Ok(f) => Some(f),
            Err(e) => {
                tracing::warn!(
                    "Could not open audio pipe {} on startup: {}. Will retry on playback.",
                    path,
                    e
                );
                None
            }
        };
        Self {
            file,
            path,
            config,
            last_frame: (0, 0),
            is_playing: false,
            fade_in_pos: 0,
            fade_in_total: 0,
            last_write_end: None,
            scratch_buf: Vec::new(),
        }
    }

    fn queue_fade_in(&mut self) {
        if self.config.smoothing_enabled && self.config.fade_ms > 0 {
            self.fade_in_pos = 0;
            self.fade_in_total = ms_to_frames(self.config.fade_ms);
        } else {
            self.fade_in_pos = 0;
            self.fade_in_total = 0;
        }
    }

    fn apply_fade_in(&mut self, samples: &mut [i16]) {
        if self.fade_in_pos >= self.fade_in_total || self.fade_in_total == 0 {
            return;
        }

        for frame in samples.as_chunks_mut::<CHANNELS>().0 {
            if self.fade_in_pos >= self.fade_in_total {
                break;
            }
            let progress = self.fade_in_pos as f64 / self.fade_in_total as f64;
            let gain = 0.5 * (1.0 - (PI * progress).cos());
            frame[0] = (frame[0] as f64 * gain).round() as i16;
            frame[1] = (frame[1] as f64 * gain).round() as i16;
            self.fade_in_pos += 1;
        }
    }

    fn write_with_retry(&mut self, data: &[u8]) -> SinkResult<bool> {
        let mut reopened = false;
        loop {
            if self.file.is_none() {
                match std::fs::OpenOptions::new().write(true).open(&self.path) {
                    Ok(f) => {
                        tracing::info!("Audio pipe {} opened successfully.", self.path);
                        self.file = Some(f);
                        reopened = true;
                    }
                    Err(e) => {
                        tracing::warn!(
                            "Could not open audio pipe {}: {}. Retrying in 500ms...",
                            self.path,
                            e
                        );
                        std::thread::sleep(std::time::Duration::from_millis(500));
                        continue;
                    }
                }
            }

            if let Some(f) = &mut self.file {
                match f.write_all(data) {
                    Ok(_) => return Ok(reopened),
                    Err(e) => {
                        tracing::warn!(
                            "Failed to write to audio pipe (broken pipe?): {}. Reopening...",
                            e
                        );
                        self.file = None;
                        reopened = true;
                    }
                }
            }
        }
    }
}

impl Sink for FifoSink {
    fn start(&mut self) -> SinkResult<()> {
        self.is_playing = true;
        self.last_write_end = None;
        self.queue_fade_in();
        Ok(())
    }

    fn stop(&mut self) -> SinkResult<()> {
        if !self.is_playing {
            return Ok(());
        }
        self.is_playing = false;
        self.last_write_end = None;

        if !self.config.smoothing_enabled {
            self.last_frame = (0, 0);
            return Ok(());
        }

        let fade_out_frames = ms_to_frames(self.config.fade_ms);
        let tail_frames = ms_to_frames(self.config.stop_tail_ms);

        self.scratch_buf.clear();
        if fade_out_frames > 0 && self.last_frame != (0, 0) {
            self.scratch_buf
                .reserve((fade_out_frames + tail_frames) * CHANNELS * 2);
            for i in 0..fade_out_frames {
                let progress = (i + 1) as f64 / fade_out_frames as f64;
                let gain = 0.5 * (1.0 + (PI * progress).cos());
                let l = (self.last_frame.0 as f64 * gain).round() as i16;
                let r = (self.last_frame.1 as f64 * gain).round() as i16;
                self.scratch_buf.extend_from_slice(&l.to_le_bytes());
                self.scratch_buf.extend_from_slice(&r.to_le_bytes());
            }
        }

        if tail_frames > 0 {
            self.scratch_buf
                .resize(self.scratch_buf.len() + tail_frames * CHANNELS * 2, 0);
        }

        if !self.scratch_buf.is_empty() {
            if let Some(f) = &mut self.file {
                if let Err(e) = f.write_all(&self.scratch_buf) {
                    tracing::warn!(
                        "Failed to write stop fade-out/tail to audio pipe {}: {}",
                        self.path,
                        e
                    );
                    self.file = None;
                }
            }
        }

        self.last_frame = (0, 0);
        Ok(())
    }

    fn write(&mut self, packet: AudioPacket, converter: &mut Converter) -> SinkResult<()> {
        match packet {
            AudioPacket::Samples(samples) => {
                let mut samples_s16 = converter.f64_to_s16(&samples);

                if self.config.smoothing_enabled {
                    let gap_detected = self.last_write_end.is_some_and(|t| {
                        t.elapsed() >= Duration::from_millis(self.config.write_gap_ms)
                    });

                    if !self.is_playing || gap_detected {
                        self.is_playing = true;
                        self.queue_fade_in();
                    }

                    self.apply_fade_in(&mut samples_s16);

                    if samples_s16.len() >= CHANNELS {
                        let n = samples_s16.len();
                        self.last_frame = (samples_s16[n - 2], samples_s16[n - 1]);
                    }
                }

                let mut buf = std::mem::take(&mut self.scratch_buf);
                buf.clear();
                buf.reserve(samples_s16.len() * 2);
                for &sample in &samples_s16 {
                    buf.extend_from_slice(&sample.to_le_bytes());
                }

                let reopened = self.write_with_retry(&buf)?;
                self.scratch_buf = buf;

                if reopened && self.config.smoothing_enabled {
                    self.last_frame = (0, 0);
                    self.queue_fade_in();
                }

                if self.config.smoothing_enabled {
                    self.last_write_end = Some(Instant::now());
                }
            }
            AudioPacket::Raw(data) => {
                self.write_with_retry(&data)?;
                if self.config.smoothing_enabled {
                    self.last_write_end = Some(Instant::now());
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use tempfile::NamedTempFile;

    fn read_s16le(path: &std::path::Path) -> Vec<i16> {
        let mut bytes = Vec::new();
        File::open(path).unwrap().read_to_end(&mut bytes).unwrap();
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| i16::from_le_bytes(*c))
            .collect()
    }

    fn make_converter() -> Converter {
        Converter::new(None)
    }

    #[test]
    fn smoothing_disabled_is_bit_identical() {
        let tmp = NamedTempFile::new().unwrap();
        let path = tmp.path().to_string_lossy().to_string();
        let mut sink = FifoSink::with_config(
            path,
            FifoSinkConfig {
                smoothing_enabled: false,
                ..Default::default()
            },
        );
        let mut converter = make_converter();

        sink.start().unwrap();
        let input: Vec<f64> = vec![0.5; 200];
        let expected = converter.f64_to_s16(&input);
        sink.write(AudioPacket::Samples(input), &mut converter)
            .unwrap();
        sink.stop().unwrap();

        let out = read_s16le(tmp.path());
        assert_eq!(out, expected);
    }

    #[test]
    fn start_applies_raised_cosine_fade_in_across_packets() {
        let tmp = NamedTempFile::new().unwrap();
        let path = tmp.path().to_string_lossy().to_string();
        let mut sink = FifoSink::with_config(
            path,
            FifoSinkConfig {
                smoothing_enabled: true,
                fade_ms: 8,
                stop_tail_ms: 0,
                write_gap_ms: 100,
            },
        );
        let mut converter = make_converter();

        sink.start().unwrap();
        // 8 ms at 44100 Hz = 352 stereo frames = 704 i16 samples.
        // Send in two chunks: 200 frames (400 samples) + 300 frames (600 samples).
        sink.write(AudioPacket::Samples(vec![0.5; 400]), &mut converter)
            .unwrap();
        sink.write(AudioPacket::Samples(vec![0.5; 600]), &mut converter)
            .unwrap();

        let out = read_s16le(tmp.path());
        assert_eq!(out.len(), 1000);
        // First frame must be 0
        assert_eq!(out[0], 0);
        assert_eq!(out[1], 0);
        // Monotonically non-decreasing during fade-in (first 352 frames = 704 samples)
        for frame in 1..352 {
            assert!(out[frame * 2] >= out[(frame - 1) * 2]);
        }
        // After fade-in completes, samples reach steady target amplitude (> 16000 for 0.5)
        assert!(out[704] > 16000);
        assert_eq!(out[704], out[998]);
    }

    #[test]
    fn stop_writes_fade_out_and_silence_tail() {
        let tmp = NamedTempFile::new().unwrap();
        let path = tmp.path().to_string_lossy().to_string();
        let mut sink = FifoSink::with_config(
            path,
            FifoSinkConfig {
                smoothing_enabled: true,
                fade_ms: 8,
                stop_tail_ms: 40,
                write_gap_ms: 100,
            },
        );
        let mut converter = make_converter();

        sink.start().unwrap();
        // Write 500 frames (1000 samples) so fade-in finishes completely
        sink.write(AudioPacket::Samples(vec![0.5; 1000]), &mut converter)
            .unwrap();
        sink.stop().unwrap();
        // Calling stop() twice must be a no-op
        sink.stop().unwrap();

        let out = read_s16le(tmp.path());
        let fade_out_samples = ms_to_frames(8) * CHANNELS;
        let tail_samples = ms_to_frames(40) * CHANNELS;
        assert_eq!(out.len(), 1000 + fade_out_samples + tail_samples);

        // Fade-out section starts near target amplitude and ends at 0
        let fade_slice = &out[1000..1000 + fade_out_samples];
        assert!(fade_slice[0] > 15000);
        assert_eq!(fade_slice[fade_slice.len() - 2], 0);
        assert_eq!(fade_slice[fade_slice.len() - 1], 0);

        // Silence tail is all zeros
        let tail_slice = &out[1000 + fade_out_samples..];
        assert!(tail_slice.iter().all(|&s| s == 0));
    }

    #[test]
    fn write_gap_triggers_fade_in() {
        let tmp = NamedTempFile::new().unwrap();
        let path = tmp.path().to_string_lossy().to_string();
        let mut sink = FifoSink::with_config(
            path,
            FifoSinkConfig {
                smoothing_enabled: true,
                fade_ms: 8,
                stop_tail_ms: 0,
                write_gap_ms: 20,
            },
        );
        let mut converter = make_converter();

        sink.start().unwrap();
        sink.write(AudioPacket::Samples(vec![0.5; 1000]), &mut converter)
            .unwrap();
        std::thread::sleep(Duration::from_millis(30));
        sink.write(AudioPacket::Samples(vec![0.5; 1000]), &mut converter)
            .unwrap();

        let out = read_s16le(tmp.path());
        assert_eq!(out.len(), 2000);
        // Second packet should start with a fade-in from 0
        assert_eq!(out[1000], 0);
        assert_eq!(out[1001], 0);
        assert!(out[1998] > 16000);
    }
}
