use napi::bindgen_prelude::*;
use napi_derive::napi;

#[napi(string_enum)]
#[derive(Debug, PartialEq, Eq)]
pub enum WavFormat {
    Pcm16,
    Float32,
}

pub fn encode_wav_bytes(
    interleaved: &[f32],
    sample_rate: u32,
    channels: u16,
    format: WavFormat,
) -> Result<Vec<u8>> {
    if channels == 0 {
        return Err(Error::from_reason("channels must be at least 1"));
    }
    if sample_rate == 0 {
        return Err(Error::from_reason("sampleRate must be greater than 0"));
    }
    if !interleaved.len().is_multiple_of(channels as usize) {
        return Err(Error::from_reason(format!(
            "interleaved sample count ({}) must be a multiple of channels ({})",
            interleaved.len(),
            channels
        )));
    }

    let (audio_format, bits_per_sample): (u16, u16) = match format {
        WavFormat::Pcm16 => (1, 16),
        WavFormat::Float32 => (3, 32),
    };

    let bytes_per_sample = bits_per_sample / 8;
    let block_align = channels
        .checked_mul(bytes_per_sample)
        .ok_or_else(|| Error::from_reason("WAV block align overflow"))?;
    let byte_rate = sample_rate
        .checked_mul(block_align as u32)
        .ok_or_else(|| Error::from_reason("WAV byte rate overflow"))?;

    let data_bytes = interleaved
        .len()
        .checked_mul(bytes_per_sample as usize)
        .ok_or_else(|| Error::from_reason("WAV buffer size overflow"))?;
    let data_size = u32::try_from(data_bytes)
        .map_err(|_| Error::from_reason("WAV data exceeds 4 GiB RIFF limit"))?;
    let riff_chunk_size = 36u32
        .checked_add(data_size)
        .ok_or_else(|| Error::from_reason("WAV file exceeds 4 GiB RIFF limit"))?;
    let total_bytes = 44usize
        .checked_add(data_bytes)
        .ok_or_else(|| Error::from_reason("WAV buffer size overflow"))?;

    let mut out = Vec::new();
    out.try_reserve_exact(total_bytes)
        .map_err(|_| Error::from_reason("WAV output buffer allocation failed"))?;

    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_chunk_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&audio_format.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_size.to_le_bytes());

    match format {
        WavFormat::Pcm16 => {
            for &s in interleaved {
                let clamped = if s.is_finite() {
                    s.clamp(-1.0, 1.0)
                } else {
                    0.0
                };
                let sample = (clamped * 32767.0).round() as i16;
                out.extend_from_slice(&sample.to_le_bytes());
            }
        }
        WavFormat::Float32 => {
            for &s in interleaved {
                let clean = if s.is_finite() { s } else { 0.0 };
                out.extend_from_slice(&clean.to_le_bytes());
            }
        }
    }

    Ok(out)
}
