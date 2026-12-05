//! `encodeWav`: mono 16-bit PCM RIFF/WAV, plus a stereo variant for mix exports.

use crate::params::Error;
use crate::render::Rendered;

/// Encode [`Rendered`] audio as a mono, little-endian, 16-bit PCM WAV.
/// Clips values outside [-1, 1] and rejects non-finite samples, like the JS version.
pub fn encode_wav(audio: &Rendered) -> Result<Vec<u8>, Error> {
    encode_interleaved(&audio.samples, 1, audio.sample_rate)
}

/// Encode interleaved samples with `channels` channels as 16-bit PCM.
pub fn encode_interleaved(
    samples: &[f32],
    channels: u16,
    sample_rate: u32,
) -> Result<Vec<u8>, Error> {
    if samples.is_empty() {
        return Err(Error::Type(
            "samples must be a nonempty Float32Array".into(),
        ));
    }
    if !(8000..=96000).contains(&sample_rate) {
        return Err(Error::Range {
            name: "sampleRate".into(),
            min: 8000.0,
            max: 96000.0,
        });
    }
    if samples.len() as u64 > (0xffff_ffffu64 - 36) / 2 {
        return Err(Error::Type("WAV is too large".into()));
    }
    let data_len = samples.len() as u32 * 2;
    let block_align = channels * 2;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * block_align as u32).to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for &sample in samples {
        if !sample.is_finite() {
            return Err(Error::Type("samples must be finite".into()));
        }
        let s = sample.clamp(-1.0, 1.0) as f64;
        // JS Math.round: halves round toward +∞.
        let v = (s * if s < 0.0 { 32768.0 } else { 32767.0 } + 0.5).floor() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    Ok(out)
}
