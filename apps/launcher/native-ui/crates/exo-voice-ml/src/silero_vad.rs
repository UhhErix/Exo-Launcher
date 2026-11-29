use std::ffi::CString;
use std::path::Path;

use crate::ort_ffi::{OrtRuntime, OrtSessionHandle};

const CHUNK_16K: usize = 512;
const CONTEXT_16K: usize = 64;
const INPUT_LEN: usize = CONTEXT_16K + CHUNK_16K;
const STATE_LEN: usize = 2 * 128;
const RESAMPLE_TAPS: usize = 31;

fn make_lowpass_taps(cutoff_norm: f32) -> [f32; RESAMPLE_TAPS] {
    let mut taps = [0.0f32; RESAMPLE_TAPS];
    let mid = (RESAMPLE_TAPS - 1) as f32 * 0.5;
    let mut sum = 0.0f64;
    for (i, t) in taps.iter_mut().enumerate() {
        let n = i as f32 - mid;
        let sinc = if n.abs() < 1e-6 {
            2.0 * cutoff_norm
        } else {
            (2.0 * std::f32::consts::PI * cutoff_norm * n).sin() / (std::f32::consts::PI * n)
        };
        let win = 0.54
            - 0.46 * (2.0 * std::f32::consts::PI * i as f32 / (RESAMPLE_TAPS - 1) as f32).cos();
        let v = sinc * win;
        *t = v;
        sum += v as f64;
    }
    let inv = (1.0 / sum) as f32;
    for t in &mut taps {
        *t *= inv;
    }
    taps
}

pub struct SileroVadStream {
    session: OrtSessionHandle,
    in_name: CString,
    state_name: CString,
    sr_name: CString,
    out_name: CString,
    state_out_name: CString,
    state: Vec<f32>,
    context: [f32; CONTEXT_16K],
    input_buf: Vec<f32>,
    sr_buf: [i64; 1],
    taps: [f32; RESAMPLE_TAPS],
    dec_hist: Vec<f32>,
    mono48: Vec<f32>,
    pending16: Vec<f32>,
    pending_len: usize,
    last_prob: f32,
}

impl SileroVadStream {
    pub fn load(ort_dll: &Path, model_path: &Path, intra_threads: i32) -> Result<Self, String> {
        let rt = OrtRuntime::load(ort_dll)?;
        let session = rt.create_session(model_path, intra_threads.max(1))?;
        Ok(Self {
            session,
            in_name: CString::new("input").unwrap(),
            state_name: CString::new("state").unwrap(),
            sr_name: CString::new("sr").unwrap(),
            out_name: CString::new("output").unwrap(),
            state_out_name: CString::new("stateN").unwrap(),
            state: vec![0.0f32; STATE_LEN],
            context: [0.0f32; CONTEXT_16K],
            input_buf: vec![0.0f32; INPUT_LEN],
            sr_buf: [16_000],
            taps: make_lowpass_taps(7000.0 / 48000.0),
            dec_hist: vec![0.0f32; RESAMPLE_TAPS - 1 + 960],
            mono48: vec![0.0f32; 960],
            pending16: vec![0.0f32; CHUNK_16K + 640],
            pending_len: 0,
            last_prob: 0.0,
        })
    }

    pub fn reset(&mut self) {
        self.state.fill(0.0);
        self.context.fill(0.0);
        self.dec_hist.fill(0.0);
        self.pending_len = 0;
        self.last_prob = 0.0;
    }

    pub fn process_chunk_16k(&mut self, chunk512: &[f32]) -> Result<f32, String> {
        if chunk512.len() != CHUNK_16K {
            return Err("silero vad expects 512 samples at 16 kHz".to_string());
        }
        self.input_buf[..CONTEXT_16K].copy_from_slice(&self.context);
        self.input_buf[CONTEXT_16K..INPUT_LEN].copy_from_slice(chunk512);
        self.context
            .copy_from_slice(&chunk512[CHUNK_16K - CONTEXT_16K..]);

        let in_shape = [1i64, INPUT_LEN as i64];
        let st_shape = [2i64, 1, 128];
        let sr_shape: [i64; 0] = [];
        let rt = self.session.rt;
        let t_in = rt.create_f32_tensor(&mut self.input_buf, &in_shape)?;
        let t_st = rt.create_f32_tensor(&mut self.state, &st_shape)?;
        let t_sr = rt.create_i64_tensor(&mut self.sr_buf, &sr_shape)?;

        let outs = self.session.run(
            &[
                self.in_name.as_ptr(),
                self.state_name.as_ptr(),
                self.sr_name.as_ptr(),
            ],
            &[
                t_in.val as *const _,
                t_st.val as *const _,
                t_sr.val as *const _,
            ],
            &[self.out_name.as_ptr(), self.state_out_name.as_ptr()],
        )?;
        let prob = outs[0].as_f32_slice()?[0];
        let next_state = outs[1].as_f32_slice()?;
        if next_state.len() == STATE_LEN {
            self.state.copy_from_slice(next_state);
        }
        self.last_prob = prob.clamp(0.0, 1.0);
        Ok(self.last_prob)
    }

    pub fn process_48k_stereo(&mut self, stereo: &[f32]) -> Result<f32, String> {
        let frames = stereo.len() / 2;
        if frames == 0 || !frames.is_multiple_of(3) {
            return Ok(self.last_prob);
        }
        if self.mono48.len() != frames {
            self.mono48.resize(frames, 0.0);
        }
        for i in 0..frames {
            self.mono48[i] = 0.5 * (stereo[i * 2] + stereo[i * 2 + 1]);
        }
        let keep = RESAMPLE_TAPS - 1;
        if self.dec_hist.len() < keep + frames {
            self.dec_hist.resize(keep + frames, 0.0);
        }
        self.dec_hist[keep..keep + frames].copy_from_slice(&self.mono48);
        let n16 = frames / 3;
        if self.pending16.len() < self.pending_len + n16 {
            self.pending16.resize(self.pending_len + n16, 0.0);
        }
        for k in 0..n16 {
            let base = k * 3;
            let mut acc = 0.0f32;
            for (j, &t) in self.taps.iter().enumerate() {
                acc += self.dec_hist[base + j] * t;
            }
            self.pending16[self.pending_len + k] = acc;
        }
        self.dec_hist.copy_within(frames..frames + keep, 0);
        self.pending_len += n16;

        let mut max_prob = self.last_prob;
        let mut ran = false;
        while self.pending_len >= CHUNK_16K {
            let mut chunk = [0.0f32; CHUNK_16K];
            chunk.copy_from_slice(&self.pending16[..CHUNK_16K]);
            let rem = self.pending_len - CHUNK_16K;
            self.pending16.copy_within(CHUNK_16K..self.pending_len, 0);
            self.pending_len = rem;
            let p = self.process_chunk_16k(&chunk)?;
            max_prob = if ran { max_prob.max(p) } else { p };
            ran = true;
        }
        Ok(max_prob)
    }
}
