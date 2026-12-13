//! Audio API: load WAV, synth tones, mix with per-voice + master
//! volume. Output honesty: this build has no sound-device backend
//! compiled in (no ALSA dev libs in the build sandbox), so the
//! default device is a NULL device — samples are mixed and timed
//! correctly but make no sound. `Audio::device_name()` says so.
//! The mixer/decoder API is the real contract; a cpal/rodio
//! backend slots in behind it on hardware builds.
//! OGG/Vorbis decoding is not bundled yet (`Unsupported` error).

use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct Sound {
    pub sample_rate: u32,
    pub channels: u16,
    /// Interleaved f32 samples, -1..1.
    pub samples: Vec<f32>,
}

impl Sound {
    pub fn duration_secs(&self) -> f32 {
        self.samples.len() as f32 / (self.sample_rate as f32 * self.channels.max(1) as f32)
    }
    /// Sine tone synth — beeps, UI blips, placeholder SFX.
    pub fn tone(freq_hz: f32, secs: f32, sample_rate: u32) -> Self {
        let n = (secs * sample_rate as f32) as usize;
        let samples = (0..n)
            .map(|i| {
                let t = i as f32 / sample_rate as f32;
                let env = 1.0 - (i as f32 / n as f32); // decay
                (t * freq_hz * std::f32::consts::TAU).sin() * 0.5 * env
            })
            .collect();
        Self { sample_rate, channels: 1, samples }
    }
    /// Decode a WAV file (PCM 8/16/24/32-bit int or float32).
    pub fn from_wav_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err("not a WAV file".into());
        }
        let (mut fmt, mut data) = (None, None);
        let mut pos = 12;
        while pos + 8 <= bytes.len() {
            let id = &bytes[pos..pos + 4];
            let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
            let body = &bytes[pos + 8..(pos + 8 + size).min(bytes.len())];
            match id {
                b"fmt " => fmt = Some(body.to_vec()),
                b"data" => data = Some(body.to_vec()),
                _ => {}
            }
            pos += 8 + size + (size % 2);
        }
        let fmt = fmt.ok_or("WAV missing fmt chunk")?;
        let data = data.ok_or("WAV missing data chunk")?;
        if fmt.len() < 16 {
            return Err("WAV fmt chunk too small".into());
        }
        let audio_format = u16::from_le_bytes(fmt[0..2].try_into().unwrap());
        let channels = u16::from_le_bytes(fmt[2..4].try_into().unwrap());
        let sample_rate = u32::from_le_bytes(fmt[4..8].try_into().unwrap());
        let bits = u16::from_le_bytes(fmt[14..16].try_into().unwrap());
        let samples: Vec<f32> = match (audio_format, bits) {
            (1, 8) => data.iter().map(|b| (*b as f32 - 128.0) / 128.0).collect(),
            (1, 16) => data
                .chunks_exact(2)
                .map(|c| i16::from_le_bytes(c.try_into().unwrap()) as f32 / 32768.0)
                .collect(),
            (1, 24) => data
                .chunks_exact(3)
                .map(|c| {
                    let v = i32::from_le_bytes([c[0], c[1], c[2], if c[2] & 0x80 != 0 { 0xff } else { 0 }]);
                    v as f32 / 8_388_608.0
                })
                .collect(),
            (1, 32) => data
                .chunks_exact(4)
                .map(|c| i32::from_le_bytes(c.try_into().unwrap()) as f32 / 2_147_483_648.0)
                .collect(),
            (3, 32) => data
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
                .collect(),
            _ => return Err(format!("unsupported WAV format {audio_format}/{bits}bit")),
        };
        Ok(Self { sample_rate, channels, samples })
    }
    pub fn from_file(path: &std::path::Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        if path.extension().map(|e| e == "ogg").unwrap_or(false) {
            return Err("OGG decoding not bundled in this SDK build yet".into());
        }
        Self::from_wav_bytes(&bytes)
    }
}

struct Voice {
    sound: Sound,
    pos: usize,
    volume: f32,
    looping: bool,
}

/// Simple software mixer. `render()` produces interleaved stereo
/// f32 at 48 kHz — feed it to a device backend, or (null device)
/// discard it. Mixing itself is real and unit-tested.
pub struct Mixer {
    voices: HashMap<u64, Voice>,
    next_id: u64,
    pub master_volume: f32,
}

impl Default for Mixer {
    fn default() -> Self {
        Self { voices: HashMap::new(), next_id: 1, master_volume: 1.0 }
    }
}

impl Mixer {
    pub fn play(&mut self, sound: Sound, volume: f32, looping: bool) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.voices.insert(id, Voice { sound, pos: 0, volume, looping });
        id
    }
    pub fn stop(&mut self, id: u64) {
        self.voices.remove(&id);
    }
    pub fn active_voices(&self) -> usize {
        self.voices.len()
    }
    pub fn render(&mut self, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0f32; frames * 2];
        let mut finished = vec![];
        for (id, voice) in self.voices.iter_mut() {
            let ch = voice.sound.channels.max(1) as usize;
            for frame in 0..frames {
                if voice.pos >= voice.sound.samples.len() {
                    if voice.looping && !voice.sound.samples.is_empty() {
                        voice.pos = 0;
                    } else {
                        finished.push(*id);
                        break;
                    }
                }
                let l = voice.sound.samples[voice.pos];
                let r = if ch > 1 {
                    voice.sound.samples.get(voice.pos + 1).copied().unwrap_or(l)
                } else {
                    l
                };
                out[frame * 2] += l * voice.volume * self.master_volume;
                out[frame * 2 + 1] += r * voice.volume * self.master_volume;
                voice.pos += ch;
            }
        }
        for id in finished {
            self.voices.remove(&id);
        }
        for s in out.iter_mut() {
            *s = s.clamp(-1.0, 1.0);
        }
        out
    }
}

/// The game-facing audio handle.
pub struct Audio {
    pub mixer: Mixer,
}

impl Default for Audio {
    fn default() -> Self {
        Self { mixer: Mixer::default() }
    }
}

impl Audio {
    pub fn new() -> Self {
        Self::default()
    }
    /// Honest device name — "null" means no sound comes out.
    pub fn device_name(&self) -> &'static str {
        "null (no sound device backend in this build)"
    }
    pub fn set_master_volume(&mut self, v: f32) {
        self.mixer.master_volume = v.clamp(0.0, 1.0);
    }
    pub fn play_tone(&mut self, freq_hz: f32, secs: f32) -> u64 {
        self.mixer.play(Sound::tone(freq_hz, secs, 48_000), 1.0, false)
    }
    pub fn play_file(&mut self, path: &std::path::Path, volume: f32) -> Result<u64, String> {
        Ok(self.mixer.play(Sound::from_file(path)?, volume, false))
    }
    /// Advance the null device by `frames` (mix + discard).
    pub fn pump_null(&mut self, frames: usize) -> Vec<f32> {
        self.mixer.render(frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wav16(samples: &[i16]) -> Vec<u8> {
        let mut b = vec![];
        let data_len = (samples.len() * 2) as u32;
        b.extend(b"RIFF");
        b.extend((36 + data_len).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes()); // PCM
        b.extend(1u16.to_le_bytes()); // mono
        b.extend(48000u32.to_le_bytes());
        b.extend(96000u32.to_le_bytes());
        b.extend(2u16.to_le_bytes());
        b.extend(16u16.to_le_bytes());
        b.extend(b"data");
        b.extend(data_len.to_le_bytes());
        for s in samples {
            b.extend(s.to_le_bytes());
        }
        b
    }
    #[test]
    fn wav_decode_and_mix() {
        let s = Sound::from_wav_bytes(&wav16(&[0, 16384, -16384])).unwrap();
        assert_eq!(s.channels, 1);
        assert!((s.samples[1] - 0.5).abs() < 0.01);
        let mut m = Mixer::default();
        m.play(s, 1.0, false);
        let out = m.render(3);
        assert_eq!(out.len(), 6);
        assert!((out[2] - 0.5).abs() < 0.01);
    }
    #[test]
    fn tone_and_volume() {
        let mut a = Audio::new();
        assert!(a.device_name().contains("null"));
        a.set_master_volume(0.5);
        a.play_tone(440.0, 0.1);
        let out = a.pump_null(4800);
        assert!(out.iter().any(|s| s.abs() > 0.01));
        assert!(out.iter().all(|s| s.abs() <= 0.26));
    }
}
