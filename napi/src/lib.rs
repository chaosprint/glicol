mod wav;

use std::collections::HashMap;
use std::sync::Arc;

use glicol::{Engine as CoreEngine, EngineError};
use napi::bindgen_prelude::*;
use napi::Either;
use napi_derive::napi;
pub use wav::WavFormat;

pub const BLOCK_SIZE: usize = 128;

#[napi]
pub const GLICOL_BLOCK_SIZE: u32 = BLOCK_SIZE as u32;

#[napi(object)]
#[derive(Debug, Clone, Default)]
pub struct EngineOptions {
    pub sample_rate: Option<u32>,
    pub bpm: Option<f64>,
    pub seed: Option<u32>,
    pub track_amp: Option<f64>,
    pub is_live_coding: Option<bool>,
}

#[napi(object)]
pub struct ChainLike {
    pub code: String,
}

#[napi(object)]
pub struct StereoBuffer {
    pub left: Float32Array,
    pub right: Float32Array,
}

#[derive(Debug, Clone, Copy)]
struct EngineConfig {
    sample_rate: u32,
    bpm: f32,
    seed: u32,
    track_amp: f32,
    is_live_coding: bool,
}

impl EngineConfig {
    fn from_options(options: Option<EngineOptions>, default_sample_rate: u32) -> Result<Self> {
        let opts = options.unwrap_or_default();
        Ok(Self {
            sample_rate: validate_sample_rate(opts.sample_rate.unwrap_or(default_sample_rate))?,
            bpm: validate_bpm(opts.bpm.unwrap_or(120.0))?,
            seed: opts.seed.unwrap_or(42),
            track_amp: validate_track_amp(opts.track_amp.unwrap_or(1.0))?,
            is_live_coding: opts.is_live_coding.unwrap_or(true),
        })
    }

    fn build_core(&self) -> CoreEngine<BLOCK_SIZE> {
        let mut engine = CoreEngine::<BLOCK_SIZE>::new();
        engine.set_sr(self.sample_rate as usize);
        engine.set_bpm(self.bpm);
        engine.set_seed(self.seed as usize);
        engine.set_track_amp(self.track_amp);
        engine.livecoding = self.is_live_coding;
        engine
    }
}

#[derive(Default)]
struct SampleArena(Vec<Arc<[f32]>>);

impl SampleArena {
    fn alloc(&mut self, data: Vec<f32>) -> &'static [f32] {
        let arc: Arc<[f32]> = Arc::from(data);
        let ptr: *const [f32] = &*arc;
        self.0.push(arc);
        // SAFETY: `GlicolEngine.engine` is declared before `samples` so it always drops first,
        // and `reset()` replaces `engine` before calling `clear()`.
        unsafe { &*ptr }
    }

    fn clear(&mut self) {
        self.0.clear();
    }
}

fn validate_sample_rate(sr: u32) -> Result<u32> {
    if sr == 0 {
        return Err(Error::from_reason("sampleRate must be greater than 0"));
    }
    Ok(sr)
}

fn validate_bpm(bpm: f64) -> Result<f32> {
    let bpm_f32 = bpm as f32;
    if !bpm.is_finite() || !bpm_f32.is_normal() || bpm_f32 <= 0.0 || !(60.0 / bpm_f32).is_finite() {
        return Err(Error::from_reason(
            "bpm must be a positive finite f32 value",
        ));
    }
    Ok(bpm_f32)
}

fn validate_track_amp(amp: f64) -> Result<f32> {
    let amp_f32 = amp as f32;
    if !amp.is_finite() || !amp_f32.is_finite() {
        return Err(Error::from_reason("trackAmp must be a finite f32 value"));
    }
    Ok(amp_f32)
}

fn normalize_sample_name(name: &str) -> Result<String> {
    let trimmed = name.trim_start_matches('\\');
    if trimmed.is_empty() {
        return Err(Error::from_reason("sample name must not be empty"));
    }
    Ok(format!("\\{trimmed}"))
}

fn require_min_len<'a>(buf: &'a [f32], min: usize, name: &str) -> Result<&'a [f32]> {
    if buf.len() < min {
        return Err(Error::from_reason(format!(
            "{name} length ({}) must be at least {min}",
            buf.len()
        )));
    }
    Ok(&buf[..min])
}

fn interleave_stereo(left: &[f32], right: &[f32], dst: &mut [f32]) {
    for (i, (&l, &r)) in left.iter().zip(right.iter()).enumerate() {
        dst[i * 2] = l;
        dst[i * 2 + 1] = r;
    }
}

fn try_alloc_vec<T: Clone>(len: usize, val: T, label: &str) -> Result<Vec<T>> {
    let mut vec = Vec::new();
    vec.try_reserve_exact(len)
        .map_err(|_| Error::from_reason(format!("{label} allocation failed for {len} elements")))?;
    vec.resize(len, val);
    Ok(vec)
}

fn format_engine_error(err: EngineError) -> Error {
    let msg = match err {
        EngineError::ParsingError(v) => format!("Glicol parse error: {v}"),
        EngineError::NonExistSample(name) => format!("Glicol sample not found: {name}"),
        EngineError::NonExistReference(name) => format!("Glicol reference not found: {name}"),
    };
    Error::from_reason(msg)
}

#[napi(js_name = "Engine")]
pub struct GlicolEngine {
    // Field order matters: `engine` must drop before `samples`.
    engine: CoreEngine<BLOCK_SIZE>,
    samples: SampleArena,
    config: EngineConfig,
    clock_frames: u64,
}

#[napi]
impl GlicolEngine {
    #[napi(constructor)]
    pub fn new(options: Option<EngineOptions>) -> Result<Self> {
        let config = EngineConfig::from_options(options, 44100)?;
        Ok(Self {
            engine: config.build_core(),
            samples: SampleArena::default(),
            config,
            clock_frames: 0,
        })
    }

    #[napi(getter)]
    pub fn block_size(&self) -> u32 {
        BLOCK_SIZE as u32
    }

    #[napi(getter)]
    pub fn sample_rate(&self) -> u32 {
        self.config.sample_rate
    }

    #[napi(getter)]
    pub fn bpm(&self) -> f64 {
        self.config.bpm as f64
    }

    #[napi(getter)]
    pub fn seed(&self) -> u32 {
        self.config.seed
    }

    #[napi(getter)]
    pub fn track_amp(&self) -> f64 {
        self.config.track_amp as f64
    }

    #[napi(getter)]
    pub fn is_live_coding(&self) -> bool {
        self.engine.livecoding
    }

    #[napi(getter)]
    pub fn clock_frames(&self) -> i64 {
        self.clock_frames as i64
    }

    #[napi(getter)]
    pub fn current_time(&self) -> f64 {
        self.clock_frames as f64 / self.config.sample_rate as f64
    }

    #[napi(getter)]
    pub fn sample_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .engine
            .samples_dict
            .keys()
            .map(|k| k.strip_prefix('\\').unwrap_or(k).to_owned())
            .collect();
        names.sort();
        names
    }

    #[napi]
    pub fn run(&mut self, code: String) -> Result<()> {
        self.engine
            .update_with_code(&code)
            .map_err(format_engine_error)
    }

    #[napi]
    pub fn play(&mut self, chains: HashMap<String, Either<String, ChainLike>>) -> Result<()> {
        let mut keys: Vec<&String> = chains.keys().collect();
        keys.sort();

        let mut code = String::new();
        for key in keys {
            let expr = match &chains[key] {
                Either::A(s) => s.as_str(),
                Either::B(chain) => chain.code.as_str(),
            };
            code.push_str(key);
            code.push_str(": ");
            code.push_str(expr);
            code.push_str(";\n\n");
        }

        self.run(code)
    }

    #[napi]
    pub fn stop(&mut self) -> Result<()> {
        self.run(String::new())
    }

    #[napi]
    pub fn send_msg(&mut self, msg: String) -> Result<()> {
        self.validate_msg(&msg)?;
        self.engine.send_msg(&msg);
        Ok(())
    }

    #[napi]
    pub fn add_sample(
        &mut self,
        name: String,
        data: Float32Array,
        channels: Option<u32>,
        sample_rate: Option<u32>,
    ) -> Result<()> {
        let ch = channels.unwrap_or(1) as usize;
        let slice = data.as_ref();
        if ch != 1 && ch != 2 {
            return Err(Error::from_reason(
                "channels must be 1 (mono) or 2 (stereo)",
            ));
        }
        if slice.is_empty() {
            return Err(Error::from_reason("sample data must not be empty"));
        }
        if slice.len() % ch != 0 {
            return Err(Error::from_reason(format!(
                "sample data length ({}) must be divisible by channels ({ch})",
                slice.len()
            )));
        }
        self.register_sample(&name, slice.to_vec(), ch, sample_rate)
    }

    #[napi]
    pub fn add_sample_stereo(
        &mut self,
        name: String,
        left: Float32Array,
        right: Float32Array,
        sample_rate: Option<u32>,
    ) -> Result<()> {
        let l = left.as_ref();
        let r = right.as_ref();
        if l.len() != r.len() {
            return Err(Error::from_reason(format!(
                "left ({}) and right ({}) channel lengths must match",
                l.len(),
                r.len()
            )));
        }
        let mut combined = Vec::with_capacity(l.len().saturating_mul(2));
        combined.extend_from_slice(l);
        combined.extend_from_slice(r);
        self.register_sample(&name, combined, 2, sample_rate)
    }

    #[napi(js_name = "setBPM")]
    pub fn set_bpm(&mut self, bpm: f64) -> Result<()> {
        let bpm_f32 = validate_bpm(bpm)?;
        self.config.bpm = bpm_f32;
        self.engine.set_bpm(bpm_f32);
        Ok(())
    }

    #[napi]
    pub fn set_sample_rate(&mut self, sr: u32) -> Result<()> {
        let sr = validate_sample_rate(sr)?;
        self.config.sample_rate = sr;
        self.engine.set_sr(sr as usize);
        Ok(())
    }

    #[napi]
    pub fn set_seed(&mut self, seed: u32) {
        self.config.seed = seed;
        self.engine.set_seed(seed as usize);
    }

    #[napi]
    pub fn set_track_amp(&mut self, amp: f64) -> Result<()> {
        let amp_f32 = validate_track_amp(amp)?;
        self.config.track_amp = amp_f32;
        self.engine.set_track_amp(amp_f32);
        Ok(())
    }

    #[napi]
    pub fn live_coding_mode(&mut self, enabled: bool) {
        self.config.is_live_coding = enabled;
        self.engine.livecoding = enabled;
    }

    #[napi]
    pub fn reset(&mut self, options: Option<EngineOptions>) -> Result<()> {
        let config = EngineConfig::from_options(options, self.config.sample_rate)?;
        self.engine = config.build_core();
        self.samples.clear();
        self.config = config;
        self.clock_frames = 0;
        Ok(())
    }

    #[napi]
    pub fn next_block_into(
        &mut self,
        mut out_left: Float32Array,
        mut out_right: Float32Array,
        input_left: Option<Float32Array>,
        input_right: Option<Float32Array>,
    ) -> Result<u32> {
        require_min_len(out_left.as_ref(), BLOCK_SIZE, "outLeft")?;
        require_min_len(out_right.as_ref(), BLOCK_SIZE, "outRight")?;

        let (l, r) = self.step_block(input_left.as_deref(), input_right.as_deref())?;
        out_left.as_mut()[..BLOCK_SIZE].copy_from_slice(l);
        out_right.as_mut()[..BLOCK_SIZE].copy_from_slice(r);
        Ok(BLOCK_SIZE as u32)
    }

    #[napi]
    pub fn next_block_interleaved_into(
        &mut self,
        mut out: Float32Array,
        input_left: Option<Float32Array>,
        input_right: Option<Float32Array>,
    ) -> Result<u32> {
        require_min_len(out.as_ref(), BLOCK_SIZE * 2, "out")?;

        let (l, r) = self.step_block(input_left.as_deref(), input_right.as_deref())?;
        interleave_stereo(l, r, out.as_mut());
        Ok(BLOCK_SIZE as u32)
    }

    #[napi]
    pub fn next_block(
        &mut self,
        input_left: Option<Float32Array>,
        input_right: Option<Float32Array>,
    ) -> Result<StereoBuffer> {
        let (l, r) = self.step_block(input_left.as_deref(), input_right.as_deref())?;
        Ok(StereoBuffer {
            left: Float32Array::new(l.to_vec()),
            right: Float32Array::new(r.to_vec()),
        })
    }

    #[napi]
    pub fn next_block_interleaved(
        &mut self,
        input_left: Option<Float32Array>,
        input_right: Option<Float32Array>,
    ) -> Result<Float32Array> {
        let (l, r) = self.step_block(input_left.as_deref(), input_right.as_deref())?;
        let mut out = vec![0.0f32; BLOCK_SIZE * 2];
        interleave_stereo(l, r, &mut out);
        Ok(Float32Array::new(out))
    }

    #[napi]
    pub fn render_frames(&mut self, num_frames: u32) -> Result<Float32Array> {
        let out = self.render_interleaved_vec(num_frames as usize)?;
        Ok(Float32Array::new(out))
    }

    #[napi]
    pub fn render_planar(&mut self, num_frames: u32) -> Result<StereoBuffer> {
        let total = num_frames as usize;
        let mut left = Vec::new();
        let mut right = Vec::new();
        left.try_reserve_exact(total)
            .map_err(|_| Error::from_reason("left render buffer allocation failed"))?;
        right
            .try_reserve_exact(total)
            .map_err(|_| Error::from_reason("right render buffer allocation failed"))?;

        self.render_blocks(total, |l, r| {
            left.extend_from_slice(l);
            right.extend_from_slice(r);
        })?;

        Ok(StereoBuffer {
            left: Float32Array::new(left),
            right: Float32Array::new(right),
        })
    }

    #[napi]
    pub fn render_seconds(&mut self, seconds: f64) -> Result<Float32Array> {
        let frames = self.seconds_to_frames(seconds)?;
        let out = self.render_interleaved_vec(frames)?;
        Ok(Float32Array::new(out))
    }

    #[napi]
    pub fn render_wav(&mut self, seconds: f64, format: Option<WavFormat>) -> Result<Buffer> {
        let frames = self.seconds_to_frames(seconds)?;
        let interleaved = self.render_interleaved_vec(frames)?;
        let bytes = wav::encode_wav_bytes(
            &interleaved,
            self.config.sample_rate,
            2,
            format.unwrap_or(WavFormat::Pcm16),
        )?;
        Ok(Buffer::from(bytes))
    }

    fn register_sample(
        &mut self,
        name: &str,
        data: Vec<f32>,
        channels: usize,
        sample_rate: Option<u32>,
    ) -> Result<()> {
        let key = normalize_sample_name(name)?;
        let sr = validate_sample_rate(sample_rate.unwrap_or(self.config.sample_rate))? as usize;
        let frames = data.len() / channels;
        if channels == 2 && frames < 2 {
            return Err(Error::from_reason(
                "stereo sample must contain at least 2 frames per channel",
            ));
        }

        let static_slice = self.samples.alloc(data);
        self.engine.add_sample(&key, static_slice, channels, sr);
        Ok(())
    }

    fn validate_msg(&self, msg: &str) -> Result<()> {
        let cleaned: String = msg.chars().filter(|c| !c.is_whitespace()).collect();
        for cmd in cleaned.split(';').filter(|c| !c.is_empty()) {
            let mut parts = cmd.split(',');
            let (Some(chain_name), Some(chain_pos_s), Some(param_pos_s), Some(val_s), None) = (
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
            ) else {
                return Err(Error::from_reason(format!(
                    "Invalid message syntax '{cmd}': expected 'chain,nodeIndex,paramIndex,value'"
                )));
            };

            let chain_pos = chain_pos_s.parse::<usize>().map_err(|_| {
                Error::from_reason(format!("Invalid node index '{chain_pos_s}' in '{cmd}'"))
            })?;
            param_pos_s.parse::<u8>().map_err(|_| {
                Error::from_reason(format!(
                    "Invalid parameter index '{param_pos_s}' in '{cmd}'"
                ))
            })?;

            if let Ok(v) = val_s.parse::<f32>() {
                if !v.is_finite() {
                    return Err(Error::from_reason(format!(
                        "Non-finite numeric value '{val_s}' in '{cmd}'"
                    )));
                }
            }

            if let Some(chain) = self.engine.index_info.get(chain_name) {
                if chain_pos >= chain.len() {
                    return Err(Error::from_reason(format!(
                        "Node index {chain_pos} out of bounds for chain '{chain_name}' (len {})",
                        chain.len()
                    )));
                }
            }
        }
        Ok(())
    }

    fn step_block(
        &mut self,
        in_left: Option<&[f32]>,
        in_right: Option<&[f32]>,
    ) -> Result<(&[f32], &[f32])> {
        static SILENCE: [f32; BLOCK_SIZE] = [0.0; BLOCK_SIZE];

        let left = match in_left {
            Some(buf) => Some(require_min_len(buf, BLOCK_SIZE, "inputLeft")?),
            None => None,
        };
        let right = match in_right {
            Some(buf) => Some(require_min_len(buf, BLOCK_SIZE, "inputRight")?),
            None => None,
        };

        let has_input_node = self
            .engine
            .index_info
            .get("~input")
            .is_some_and(|nodes| !nodes.is_empty());

        let inputs = if has_input_node {
            vec![left.unwrap_or(&SILENCE), right.unwrap_or(&SILENCE)]
        } else if left.is_some() || right.is_some() {
            return Err(Error::from_reason(
                "Cannot pass audio input when '~input' chain has been removed",
            ));
        } else {
            Vec::new()
        };

        let out = self.engine.next_block(inputs);
        self.clock_frames += BLOCK_SIZE as u64;
        Ok((&out[0][..BLOCK_SIZE], &out[1][..BLOCK_SIZE]))
    }

    fn render_blocks(
        &mut self,
        total_frames: usize,
        mut sink: impl FnMut(&[f32], &[f32]),
    ) -> Result<()> {
        let mut remaining = total_frames;
        while remaining > 0 {
            let take = remaining.min(BLOCK_SIZE);
            let (l, r) = self.step_block(None, None)?;
            sink(&l[..take], &r[..take]);
            remaining -= take;
        }
        Ok(())
    }

    fn render_interleaved_vec(&mut self, total_frames: usize) -> Result<Vec<f32>> {
        let total_samples = total_frames
            .checked_mul(2)
            .ok_or_else(|| Error::from_reason("render frame count overflow"))?;
        let mut interleaved = try_alloc_vec(total_samples, 0.0f32, "render buffer")?;
        let mut offset = 0usize;

        self.render_blocks(total_frames, |l, r| {
            interleave_stereo(l, r, &mut interleaved[offset..offset + l.len() * 2]);
            offset += l.len() * 2;
        })?;
        Ok(interleaved)
    }

    fn seconds_to_frames(&self, seconds: f64) -> Result<usize> {
        if !seconds.is_finite() || seconds < 0.0 {
            return Err(Error::from_reason(
                "seconds must be a non-negative finite number",
            ));
        }
        let frames = (seconds * self.config.sample_rate as f64).round();
        if !frames.is_finite() || frames > u32::MAX as f64 {
            return Err(Error::from_reason(
                "requested render duration exceeds maximum frame count",
            ));
        }
        Ok(frames as usize)
    }
}

#[napi]
pub fn encode_wav(
    interleaved: Float32Array,
    sample_rate: u32,
    channels: Option<u32>,
    format: Option<WavFormat>,
) -> Result<Buffer> {
    let ch = channels.unwrap_or(2);
    let ch_u16 = u16::try_from(ch).map_err(|_| Error::from_reason("channels must fit in u16"))?;
    let bytes = wav::encode_wav_bytes(
        interleaved.as_ref(),
        sample_rate,
        ch_u16,
        format.unwrap_or(WavFormat::Pcm16),
    )?;
    Ok(Buffer::from(bytes))
}
