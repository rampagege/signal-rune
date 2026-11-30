//! Voice notes: decode once for a waveform and duration (symphonia), and play through
//! `rune::Player` (AVFoundation) from a temporary file of the decrypted audio.

use std::path::PathBuf;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

pub const BARS: usize = 40;

#[derive(Clone, Debug)]
pub struct VoiceInfo {
    /// Loudness per bar, 0..=1.
    pub bars: Vec<f32>,
    pub duration: f32,
}

/// The container, from the bytes (voice notes say `audio/aac` for both ADTS and MP4).
pub fn extension(bytes: &[u8], mime: &str) -> &'static str {
    match bytes {
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => "m4a",
        [0xFF, b, ..] if b & 0xF6 == 0xF0 => "aac",
        [b'I', b'D', b'3', ..] => "mp3",
        [b'O', b'g', b'g', b'S', ..] => "ogg",
        [b'R', b'I', b'F', b'F', ..] => "wav",
        _ if mime.contains("mpeg") => "mp3",
        _ => "m4a",
    }
}

fn dir() -> PathBuf {
    std::env::temp_dir().join("sr-voice")
}

/// Decrypted audio lives in the temp dir only while sr runs; clear what a previous run left.
pub fn clear_temp() {
    let _ = std::fs::remove_dir_all(dir());
}

/// Write the decrypted audio where AVPlayer can open it.
pub fn temp_file(key: &str, bytes: &[u8], mime: &str) -> Option<PathBuf> {
    let name: String = key.chars().filter(|c| c.is_ascii_alphanumeric()).take(24).collect();
    let path = dir().join(format!("{name}.{}", extension(bytes, mime)));
    if !path.exists() {
        std::fs::create_dir_all(dir()).ok()?;
        std::fs::write(&path, bytes).ok()?;
    }
    Some(path)
}

/// A call's sounds, made here (they are not Signal's): the ring of a call coming in (two
/// soft two-note chimes), or the ringback while theirs rings (a second of tone); three
/// seconds each, to loop. A WAV in the temp dir.
pub fn call_tone(incoming: bool) -> Option<PathBuf> {
    const RATE: u32 = 44_100;
    use std::f32::consts::TAU;
    let note = |t: f32, from: f32, hz: f32| {
        let at = t - from;
        if (0.0..0.34).contains(&at) { (TAU * hz * at).sin() * (-at * 7.0).exp() * (at * 200.0).min(1.0) } else { 0.0 }
    };
    let samples = (0..RATE * 3).map(|i| {
        let t = i as f32 / RATE as f32;
        if incoming {
            note(t, 0.0, 659.3) + note(t, 0.36, 830.6) + note(t, 1.0, 659.3) + note(t, 1.36, 830.6)
        } else if t < 1.0 {
            // Fades in and out over 20 ms, so it doesn't click.
            0.5 * ((TAU * 440.0 * t).sin() + (TAU * 480.0 * t).sin()) * (t * 50.0).min(1.0) * ((1.0 - t) * 50.0).min(1.0) * 0.6
        } else {
            0.0
        }
    });
    let pcm: Vec<u8> = samples.map(|s| ((s * 0.3).clamp(-1.0, 1.0) * i16::MAX as f32) as i16).flat_map(i16::to_le_bytes).collect();
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    // PCM, mono, 16 bits.
    for field in [16u32.to_le_bytes().to_vec(), 1u16.to_le_bytes().to_vec(), 1u16.to_le_bytes().to_vec(), RATE.to_le_bytes().to_vec(), (RATE * 2).to_le_bytes().to_vec(), 2u16.to_le_bytes().to_vec(), 16u16.to_le_bytes().to_vec()] {
        wav.extend_from_slice(&field);
    }
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    wav.extend_from_slice(&pcm);
    temp_file(if incoming { "calltonein" } else { "calltoneout" }, &wav, "audio/wav")
}

/// Write decrypted video (or other media) where AVFoundation can open it, as `ext`.
pub fn media_file(key: &str, bytes: &[u8], ext: &str) -> Option<PathBuf> {
    let name: String = key.chars().filter(|c| c.is_ascii_alphanumeric()).take(24).collect();
    let path = dir().join(format!("{name}.{ext}"));
    if !path.exists() {
        std::fs::create_dir_all(dir()).ok()?;
        std::fs::write(&path, bytes).ok()?;
    }
    Some(path)
}

/// Waveform and duration; `None` if the audio can't be decoded here.
pub fn analyze(bytes: &[u8], mime: &str) -> Option<VoiceInfo> {
    if extension(bytes, mime) == "aac" {
        return analyze_adts(bytes);
    }
    let mss = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes.to_vec())), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(extension(bytes, mime));
    let probed = symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default()).ok()?;
    let mut format = probed.format;
    let track = format.default_track()?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).ok()?;
    // ADTS streams only state their rate in the frames: take it from the first decoded one.
    let mut rate = track.codec_params.sample_rate.unwrap_or(0) as usize;
    // Loudness per 10 ms.
    let (mut levels, mut acc, mut n, mut frames) = (Vec::new(), 0f32, 0usize, 0usize);
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != track_id {
            continue;
        }
        let Ok(decoded) = decoder.decode(&packet) else { continue };
        let spec = *decoded.spec();
        if rate == 0 {
            rate = spec.rate as usize;
        }
        let window = (rate / 100).max(1);
        let channels = spec.channels.count().max(1);
        let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buf.copy_interleaved_ref(decoded);
        for frame in buf.samples().chunks(channels) {
            let v = frame.iter().map(|x| x * x).sum::<f32>() / channels as f32;
            acc += v;
            n += 1;
            frames += 1;
            if n == window {
                levels.push((acc / n as f32).sqrt());
                acc = 0.0;
                n = 0;
            }
        }
    }
    shape(&levels, frames, rate)
}

/// Raw AAC in ADTS frames (Android voice notes). symphonia 0.5's ADTS reader stops at
/// "end of stream" on these, so read the frame headers here and feed the AAC decoder.
fn analyze_adts(bytes: &[u8]) -> Option<VoiceInfo> {
    use symphonia::core::audio::Channels;
    use symphonia::core::codecs::{CODEC_TYPE_AAC, CodecParameters};
    use symphonia::core::formats::Packet;
    const RATES: [u32; 13] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350];
    let mut frames_raw = Vec::new();
    let mut i = 0;
    let mut config = None;
    while i + 7 <= bytes.len() {
        let h = &bytes[i..i + 7];
        if h[0] != 0xFF || h[1] & 0xF0 != 0xF0 {
            break;
        }
        let protection_absent = h[1] & 1 == 1;
        let profile = h[2] >> 6;
        let freq = (h[2] >> 2) & 0x0F;
        let chans = ((h[2] & 1) << 2) | (h[3] >> 6);
        let len = (((h[3] & 3) as usize) << 11) | ((h[4] as usize) << 3) | (h[5] as usize >> 5);
        let header = if protection_absent { 7 } else { 9 };
        if len <= header || i + len > bytes.len() {
            break;
        }
        config.get_or_insert((profile, freq, chans));
        frames_raw.push(&bytes[i + header..i + len]);
        i += len;
    }
    let (profile, freq, chans) = config?;
    let rate = *RATES.get(freq as usize)?;
    // AudioSpecificConfig: object type (profile + 1), frequency index, channel configuration.
    let aot = profile + 1;
    let asc = vec![(aot << 3) | (freq >> 1), ((freq & 1) << 7) | (chans << 3)];
    let channels = if chans >= 2 { Channels::FRONT_LEFT | Channels::FRONT_RIGHT } else { Channels::FRONT_LEFT };
    let mut params = CodecParameters::new();
    params.for_codec(CODEC_TYPE_AAC).with_sample_rate(rate).with_channels(channels).with_extra_data(asc.into_boxed_slice());
    let mut decoder = symphonia::default::get_codecs().make(&params, &DecoderOptions::default()).ok()?;
    let window = (rate as usize / 100).max(1);
    let (mut levels, mut acc, mut n, mut frames) = (Vec::new(), 0f32, 0usize, 0usize);
    for (k, raw) in frames_raw.into_iter().enumerate() {
        let packet = Packet::new_from_slice(0, k as u64 * 1024, 1024, raw);
        let Ok(decoded) = decoder.decode(&packet) else { continue };
        let spec = *decoded.spec();
        let ch = spec.channels.count().max(1);
        let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buf.copy_interleaved_ref(decoded);
        for frame in buf.samples().chunks(ch) {
            acc += frame.iter().map(|x| x * x).sum::<f32>() / ch as f32;
            n += 1;
            frames += 1;
            if n == window {
                levels.push((acc / n as f32).sqrt());
                acc = 0.0;
                n = 0;
            }
        }
    }
    shape(&levels, frames, rate as usize)
}

/// 10 ms loudness levels into `BARS` bars, normalised for drawing.
fn shape(levels: &[f32], frames: usize, rate: usize) -> Option<VoiceInfo> {
    if levels.is_empty() || rate == 0 {
        return None;
    }
    let per = levels.len() as f32 / BARS as f32;
    let mut bars: Vec<f32> = (0..BARS)
        .map(|i| {
            let (a, b) = ((i as f32 * per) as usize, (((i + 1) as f32 * per) as usize).max((i as f32 * per) as usize + 1).min(levels.len()));
            levels[a.min(levels.len() - 1)..b].iter().copied().fold(0.0, f32::max)
        })
        .collect();
    let peak = bars.iter().copied().fold(0.0, f32::max).max(1e-6);
    for b in &mut bars {
        *b = (*b / peak).sqrt();
    }
    Some(VoiceInfo { bars, duration: frames as f32 / rate as f32 })
}

pub fn clock(seconds: f32) -> String {
    let s = seconds.max(0.0).round() as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_wav_duration_and_shape() {
        // One second of 44.1 kHz mono: silence, then a loud half.
        let rate = 44_100u32;
        let mut pcm = Vec::new();
        for i in 0..rate {
            let v: i16 = if i < rate / 2 { 0 } else { ((i as f32 * 0.3).sin() * 20000.0) as i16 };
            pcm.extend_from_slice(&v.to_le_bytes());
        }
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        wav.extend_from_slice(&pcm);
        let info = analyze(&wav, "audio/wav").expect("decodes");
        assert!((info.duration - 1.0).abs() < 0.02, "duration {}", info.duration);
        assert_eq!(info.bars.len(), BARS);
        assert!(info.bars[2] < 0.1 && info.bars[BARS - 3] > 0.8, "quiet then loud: {:?}", info.bars);
        assert_eq!(extension(&wav, "audio/aac"), "wav");
        assert_eq!(clock(65.4), "1:05");

        // AAC, as phones send voice notes: M4A (iOS) and ADTS (Android), via macOS afconvert.
        let dir = std::env::temp_dir().join(format!("sr-voice-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("in.wav"), &wav).unwrap();
        for (fmt, ext) in [("m4af", "m4a"), ("adts", "aac")] {
            let out = dir.join(format!("out.{ext}"));
            let ok = std::process::Command::new("afconvert")
                .args(["-f", fmt, "-d", "aac", "-b", "32000"])
                .arg(dir.join("in.wav"))
                .arg(&out)
                .status()
                .is_ok_and(|s| s.success());
            if !ok {
                eprintln!("afconvert unavailable, skipping {ext}");
                continue;
            }
            let bytes = std::fs::read(&out).unwrap();
            assert_eq!(extension(&bytes, "audio/aac"), ext);
            let info = analyze(&bytes, "audio/aac").unwrap_or_else(|| panic!("decodes {ext}"));
            assert!((info.duration - 1.0).abs() < 0.15, "{ext} duration {}", info.duration);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
