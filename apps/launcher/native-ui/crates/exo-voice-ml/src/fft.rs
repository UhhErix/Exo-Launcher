#[derive(Clone, Copy, Debug, Default)]
pub struct C32 {
    pub re: f32,
    pub im: f32,
}

impl C32 {
    #[inline(always)]
    pub const fn new(re: f32, im: f32) -> Self {
        Self { re, im }
    }

    #[inline(always)]
    pub fn conj(self) -> Self {
        Self {
            re: self.re,
            im: -self.im,
        }
    }

    #[inline(always)]
    pub fn c_add(self, o: Self) -> Self {
        Self {
            re: self.re + o.re,
            im: self.im + o.im,
        }
    }

    #[inline(always)]
    pub fn c_sub(self, o: Self) -> Self {
        Self {
            re: self.re - o.re,
            im: self.im - o.im,
        }
    }

    #[inline(always)]
    pub fn c_mul(self, o: Self) -> Self {
        Self {
            re: self.re * o.re - self.im * o.im,
            im: self.re * o.im + self.im * o.re,
        }
    }
}

#[derive(Clone)]
struct Stage {
    radix: usize,
    l: usize,
    m: usize,
    tw_fwd: Vec<C32>,
    tw_inv: Vec<C32>,
    dft_fwd: Vec<C32>,
    dft_inv: Vec<C32>,
}

struct StockhamPlan {
    n: usize,
    stages: Vec<Stage>,
    buf_a: Vec<C32>,
    buf_b: Vec<C32>,
}

impl StockhamPlan {
    fn new(n: usize) -> Self {
        let mut radices = Vec::new();
        let mut rem = n.max(1);
        while rem.is_multiple_of(4) {
            radices.push(4);
            rem /= 4;
        }
        while rem.is_multiple_of(2) {
            radices.push(2);
            rem /= 2;
        }
        while rem.is_multiple_of(3) {
            radices.push(3);
            rem /= 3;
        }
        while rem.is_multiple_of(5) {
            radices.push(5);
            rem /= 5;
        }
        if rem > 1 {
            radices.push(rem);
        }

        let mut stages = Vec::with_capacity(radices.len());
        let mut l = 1usize;
        for radix in radices {
            let m = n / (l * radix);
            let rl = radix * l;
            let mut tw_fwd = Vec::with_capacity(l * (radix - 1));
            let mut tw_inv = Vec::with_capacity(l * (radix - 1));
            for j in 0..l {
                for q in 1..radix {
                    let a = -2.0 * std::f64::consts::PI * ((q * j) as f64) / (rl as f64);
                    let (s, c) = a.sin_cos();
                    tw_fwd.push(C32::new(c as f32, s as f32));
                    tw_inv.push(C32::new(c as f32, (-s) as f32));
                }
            }
            let (dft_fwd, dft_inv) = if radix > 5 {
                let mut f = vec![C32::default(); radix * radix];
                let mut inv = vec![C32::default(); radix * radix];
                for u in 0..radix {
                    for q in 0..radix {
                        let a = -2.0 * std::f64::consts::PI * ((u * q) as f64) / (radix as f64);
                        let (s, c) = a.sin_cos();
                        f[u * radix + q] = C32::new(c as f32, s as f32);
                        inv[u * radix + q] = C32::new(c as f32, (-s) as f32);
                    }
                }
                (f, inv)
            } else {
                (Vec::new(), Vec::new())
            };
            stages.push(Stage {
                radix,
                l,
                m,
                tw_fwd,
                tw_inv,
                dft_fwd,
                dft_inv,
            });
            l = rl;
        }

        Self {
            n,
            stages,
            buf_a: vec![C32::default(); n],
            buf_b: vec![C32::default(); n],
        }
    }

    #[inline(always)]
    fn stage_r2(src: &[C32], dst: &mut [C32], l: usize, m: usize, tw: &[C32]) {
        let stride_j = 2 * m;
        for j in 0..l {
            let w1 = tw[j];
            let s0 = &src[j * stride_j..j * stride_j + m];
            let s1 = &src[j * stride_j + m..j * stride_j + 2 * m];
            let d0_off = j * m;
            let d1_off = (l + j) * m;
            if j == 0 {
                for k in 0..m {
                    let a = s0[k];
                    let b = s1[k];
                    dst[d0_off + k] = a.c_add(b);
                    dst[d1_off + k] = a.c_sub(b);
                }
            } else {
                for k in 0..m {
                    let a = s0[k];
                    let b = s1[k].c_mul(w1);
                    dst[d0_off + k] = a.c_add(b);
                    dst[d1_off + k] = a.c_sub(b);
                }
            }
        }
    }

    #[inline(always)]
    fn stage_r4(src: &[C32], dst: &mut [C32], l: usize, m: usize, tw: &[C32], inverse: bool) {
        let stride_j = 4 * m;
        let sign = if inverse { 1.0f32 } else { -1.0f32 };
        for j in 0..l {
            let base = j * stride_j;
            let s0 = &src[base..base + m];
            let s1 = &src[base + m..base + 2 * m];
            let s2 = &src[base + 2 * m..base + 3 * m];
            let s3 = &src[base + 3 * m..base + 4 * m];
            let d0 = j * m;
            let d1 = (l + j) * m;
            let d2 = (2 * l + j) * m;
            let d3 = (3 * l + j) * m;
            if j == 0 {
                for k in 0..m {
                    let x0 = s0[k];
                    let x1 = s1[k];
                    let x2 = s2[k];
                    let x3 = s3[k];
                    let t0 = x0.c_add(x2);
                    let t1 = x0.c_sub(x2);
                    let t2 = x1.c_add(x3);
                    let t3 = x1.c_sub(x3);
                    let t3_rot = C32::new(-sign * t3.im, sign * t3.re);
                    dst[d0 + k] = t0.c_add(t2);
                    dst[d1 + k] = t1.c_add(t3_rot);
                    dst[d2 + k] = t0.c_sub(t2);
                    dst[d3 + k] = t1.c_sub(t3_rot);
                }
            } else {
                let w1 = tw[j * 3];
                let w2 = tw[j * 3 + 1];
                let w3 = tw[j * 3 + 2];
                for k in 0..m {
                    let x0 = s0[k];
                    let x1 = s1[k].c_mul(w1);
                    let x2 = s2[k].c_mul(w2);
                    let x3 = s3[k].c_mul(w3);
                    let t0 = x0.c_add(x2);
                    let t1 = x0.c_sub(x2);
                    let t2 = x1.c_add(x3);
                    let t3 = x1.c_sub(x3);
                    let t3_rot = C32::new(-sign * t3.im, sign * t3.re);
                    dst[d0 + k] = t0.c_add(t2);
                    dst[d1 + k] = t1.c_add(t3_rot);
                    dst[d2 + k] = t0.c_sub(t2);
                    dst[d3 + k] = t1.c_sub(t3_rot);
                }
            }
        }
    }

    #[inline(always)]
    fn stage_r3(src: &[C32], dst: &mut [C32], l: usize, m: usize, tw: &[C32], inverse: bool) {
        const COS_120: f32 = -0.5;
        let sin_120: f32 = if inverse { 0.866_025_4 } else { -0.866_025_4 };
        let stride_j = 3 * m;
        for j in 0..l {
            let base = j * stride_j;
            let s0 = &src[base..base + m];
            let s1 = &src[base + m..base + 2 * m];
            let s2 = &src[base + 2 * m..base + 3 * m];
            let d0 = j * m;
            let d1 = (l + j) * m;
            let d2 = (2 * l + j) * m;
            let w1 = tw[j * 2];
            let w2 = tw[j * 2 + 1];
            for k in 0..m {
                let x0 = s0[k];
                let (x1, x2) = if j == 0 {
                    (s1[k], s2[k])
                } else {
                    (s1[k].c_mul(w1), s2[k].c_mul(w2))
                };
                let t1 = x1.c_add(x2);
                let t2 = x1.c_sub(x2);
                let re_mid = x0.re + COS_120 * t1.re;
                let im_mid = x0.im + COS_120 * t1.im;
                let re_rot = -sin_120 * t2.im;
                let im_rot = sin_120 * t2.re;
                dst[d0 + k] = x0.c_add(t1);
                dst[d1 + k] = C32::new(re_mid + re_rot, im_mid + im_rot);
                dst[d2 + k] = C32::new(re_mid - re_rot, im_mid - im_rot);
            }
        }
    }

    #[inline(always)]
    fn stage_r5(src: &[C32], dst: &mut [C32], l: usize, m: usize, tw: &[C32], inverse: bool) {
        const C1: f32 = 0.309_017; // cos(2*pi/5)
        const C2: f32 = -0.809_017; // cos(4*pi/5)
        let s1_k: f32 = if inverse { 0.951_056_54 } else { -0.951_056_54 }; // +-sin(2*pi/5)
        let s2_k: f32 = if inverse { 0.587_785_24 } else { -0.587_785_24 }; // +-sin(4*pi/5)
        let stride_j = 5 * m;
        for j in 0..l {
            let base = j * stride_j;
            let s0 = &src[base..base + m];
            let s1 = &src[base + m..base + 2 * m];
            let s2 = &src[base + 2 * m..base + 3 * m];
            let s3 = &src[base + 3 * m..base + 4 * m];
            let s4 = &src[base + 4 * m..base + 5 * m];
            let d0 = j * m;
            let d1 = (l + j) * m;
            let d2 = (2 * l + j) * m;
            let d3 = (3 * l + j) * m;
            let d4 = (4 * l + j) * m;
            let w1 = tw[j * 4];
            let w2 = tw[j * 4 + 1];
            let w3 = tw[j * 4 + 2];
            let w4 = tw[j * 4 + 3];
            for k in 0..m {
                let x0 = s0[k];
                let (x1, x2, x3, x4) = if j == 0 {
                    (s1[k], s2[k], s3[k], s4[k])
                } else {
                    (
                        s1[k].c_mul(w1),
                        s2[k].c_mul(w2),
                        s3[k].c_mul(w3),
                        s4[k].c_mul(w4),
                    )
                };
                let t1 = x1.c_add(x4);
                let t2 = x2.c_add(x3);
                let t3 = x1.c_sub(x4);
                let t4 = x2.c_sub(x3);

                dst[d0 + k] = x0.c_add(t1.c_add(t2));

                let m1_re = x0.re + C1 * t1.re + C2 * t2.re;
                let m1_im = x0.im + C1 * t1.im + C2 * t2.im;
                let m2_re = x0.re + C2 * t1.re + C1 * t2.re;
                let m2_im = x0.im + C2 * t1.im + C1 * t2.im;

                let r1_re = -(s1_k * t3.im + s2_k * t4.im);
                let r1_im = s1_k * t3.re + s2_k * t4.re;
                let r2_re = -(s2_k * t3.im - s1_k * t4.im);
                let r2_im = s2_k * t3.re - s1_k * t4.re;

                dst[d1 + k] = C32::new(m1_re + r1_re, m1_im + r1_im);
                dst[d4 + k] = C32::new(m1_re - r1_re, m1_im - r1_im);
                dst[d2 + k] = C32::new(m2_re + r2_re, m2_im + r2_im);
                dst[d3 + k] = C32::new(m2_re - r2_re, m2_im - r2_im);
            }
        }
    }

    fn stage_generic(
        src: &[C32],
        dst: &mut [C32],
        r: usize,
        l: usize,
        m: usize,
        tw: &[C32],
        dft: &[C32],
    ) {
        let stride_j = r * m;
        for j in 0..l {
            let base = j * stride_j;
            for k in 0..m {
                for u in 0..r {
                    let mut acc = src[base + k];
                    let row = &dft[u * r..u * r + r];
                    for q in 1..r {
                        let mut v = src[base + q * m + k];
                        if j > 0 {
                            v = v.c_mul(tw[j * (r - 1) + (q - 1)]);
                        }
                        acc = acc.c_add(v.c_mul(row[q]));
                    }
                    dst[(u * l + j) * m + k] = acc;
                }
            }
        }
    }

    fn execute(&mut self, input: &[C32], output: &mut [C32], inverse: bool) {
        debug_assert_eq!(input.len(), self.n);
        debug_assert_eq!(output.len(), self.n);
        if self.stages.is_empty() {
            output.copy_from_slice(input);
            return;
        }
        let num_stages = self.stages.len();
        if num_stages == 1 {
            let st = &self.stages[0];
            Self::run_stage(st, input, output, inverse);
            return;
        }

        Self::run_stage(&self.stages[0], input, &mut self.buf_a, inverse);
        let mut from_a = true;
        for idx in 1..num_stages - 1 {
            let st = &self.stages[idx];
            if from_a {
                Self::run_stage(st, &self.buf_a, &mut self.buf_b, inverse);
            } else {
                Self::run_stage(st, &self.buf_b, &mut self.buf_a, inverse);
            }
            from_a = !from_a;
        }
        let last = &self.stages[num_stages - 1];
        if from_a {
            Self::run_stage(last, &self.buf_a, output, inverse);
        } else {
            Self::run_stage(last, &self.buf_b, output, inverse);
        }
    }

    #[inline(always)]
    fn run_stage(st: &Stage, src: &[C32], dst: &mut [C32], inverse: bool) {
        let tw = if inverse { &st.tw_inv } else { &st.tw_fwd };
        match st.radix {
            2 => Self::stage_r2(src, dst, st.l, st.m, tw),
            4 => Self::stage_r4(src, dst, st.l, st.m, tw, inverse),
            3 => Self::stage_r3(src, dst, st.l, st.m, tw, inverse),
            5 => Self::stage_r5(src, dst, st.l, st.m, tw, inverse),
            r => {
                let dft = if inverse { &st.dft_inv } else { &st.dft_fwd };
                Self::stage_generic(src, dst, r, st.l, st.m, tw, dft);
            }
        }
    }
}

pub struct MixedRadixFft {
    n: usize,
    full_plan: StockhamPlan,
    half_plan: Option<StockhamPlan>,
    rfft_tw: Vec<C32>,
    work_in: Vec<C32>,
    work_out: Vec<C32>,
}

impl MixedRadixFft {
    pub fn new(n: usize) -> Self {
        assert!(n >= 1, "MixedRadixFft requires n >= 1");
        let full_plan = StockhamPlan::new(n);
        let (half_plan, rfft_tw) = if n >= 2 && n.is_multiple_of(2) {
            let m = n / 2;
            let mut tw = Vec::with_capacity(m / 2 + 1);
            for k in 0..=(m / 2) {
                let a = -2.0 * std::f64::consts::PI * (k as f64) / (n as f64);
                let (s, c) = a.sin_cos();
                tw.push(C32::new(c as f32, s as f32));
            }
            (Some(StockhamPlan::new(m)), tw)
        } else {
            (None, Vec::new())
        };

        Self {
            n,
            full_plan,
            half_plan,
            rfft_tw,
            work_in: vec![C32::default(); n],
            work_out: vec![C32::default(); n],
        }
    }

    pub fn forward(&mut self, input: &[C32], output: &mut [C32]) {
        self.full_plan.execute(input, output, false);
    }

    pub fn inverse(&mut self, input: &[C32], output: &mut [C32]) {
        self.full_plan.execute(input, output, true);
        let inv_n = 1.0 / (self.n as f32);
        for c in output.iter_mut() {
            c.re *= inv_n;
            c.im *= inv_n;
        }
    }

    pub fn rfft(&mut self, real: &[f32], out_bins: &mut [C32]) {
        debug_assert_eq!(real.len(), self.n);
        debug_assert_eq!(out_bins.len(), self.n / 2 + 1);
        if let Some(ref mut half) = self.half_plan {
            let m = self.n / 2;
            let inp = &mut self.work_in[..m];
            for k in 0..m {
                inp[k] = C32::new(real[2 * k], real[2 * k + 1]);
            }
            let z = &mut self.work_out[..m];
            half.execute(inp, z, false);

            let z0 = z[0];
            out_bins[0] = C32::new(z0.re + z0.im, 0.0);
            out_bins[m] = C32::new(z0.re - z0.im, 0.0);

            let half_m = m / 2;
            for k in 1..=half_m {
                let a = z[k];
                let b = z[m - k].conj();
                let even = C32::new(0.5 * (a.re + b.re), 0.5 * (a.im + b.im));
                let odd = C32::new(0.5 * (a.im - b.im), -0.5 * (a.re - b.re));
                let t = odd.c_mul(self.rfft_tw[k]);
                out_bins[k] = even.c_add(t);
                out_bins[m - k] = even.c_sub(t).conj();
            }
            return;
        }

        for (dst, &v) in self.work_in.iter_mut().zip(real.iter()) {
            *dst = C32::new(v, 0.0);
        }
        self.full_plan
            .execute(&self.work_in, &mut self.work_out, false);
        out_bins.copy_from_slice(&self.work_out[..self.n / 2 + 1]);
    }

    pub fn irfft(&mut self, bins: &[C32], out_real: &mut [f32]) {
        debug_assert_eq!(bins.len(), self.n / 2 + 1);
        debug_assert_eq!(out_real.len(), self.n);
        if let Some(ref mut half) = self.half_plan {
            let m = self.n / 2;
            let z_in = &mut self.work_in[..m];
            let x0 = bins[0].re;
            let xm = bins[m].re;
            z_in[0] = C32::new(0.5 * (x0 + xm), 0.5 * (x0 - xm));

            let half_m = m / 2;
            for k in 1..=half_m {
                let a = bins[k];
                let b = bins[m - k].conj();
                let even = C32::new(0.5 * (a.re + b.re), 0.5 * (a.im + b.im));
                let diff = C32::new(0.5 * (a.re - b.re), 0.5 * (a.im - b.im));
                let odd = diff.c_mul(self.rfft_tw[k].conj());
                let i_odd = C32::new(-odd.im, odd.re);
                z_in[k] = even.c_add(i_odd);
                z_in[m - k] = even.c_sub(i_odd).conj();
            }

            let z_out = &mut self.work_out[..m];
            half.execute(z_in, z_out, true);
            let inv_m = 1.0 / (m as f32);
            for k in 0..m {
                let c = z_out[k];
                out_real[2 * k] = c.re * inv_m;
                out_real[2 * k + 1] = c.im * inv_m;
            }
            return;
        }

        let half = self.n / 2;
        self.work_in[..=half].copy_from_slice(bins);
        let mirror_end = if self.n.is_multiple_of(2) {
            half
        } else {
            half + 1
        };
        for k in 1..mirror_end {
            let b = bins[k];
            self.work_in[self.n - k] = C32::new(b.re, -b.im);
        }
        self.full_plan
            .execute(&self.work_in, &mut self.work_out, true);
        let inv_n = 1.0 / (self.n as f32);
        for (dst, c) in out_real.iter_mut().zip(self.work_out.iter()) {
            *dst = c.re * inv_n;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn naive_dft(input: &[C32]) -> Vec<C32> {
        let n = input.len();
        let mut out = vec![C32::default(); n];
        for (k, dst) in out.iter_mut().enumerate() {
            let mut re = 0.0f64;
            let mut im = 0.0f64;
            for (j, &x) in input.iter().enumerate() {
                let a = -2.0 * std::f64::consts::PI * (((k * j) % n) as f64) / (n as f64);
                let (s, c) = a.sin_cos();
                re += (x.re as f64) * c - (x.im as f64) * s;
                im += (x.re as f64) * s + (x.im as f64) * c;
            }
            *dst = C32::new(re as f32, im as f32);
        }
        out
    }

    #[test]
    fn roundtrip_320_512_960() {
        for n in [12usize, 15, 28, 30, 64, 320, 480, 512, 960, 1024] {
            let mut fft = MixedRadixFft::new(n);
            let input: Vec<f32> = (0..n)
                .map(|i| ((i as f32) * 0.13).sin() + 0.4 * ((i as f32) * 0.47).cos())
                .collect();
            let mut bins = vec![C32::default(); n / 2 + 1];
            let mut recon = vec![0.0f32; n];
            fft.rfft(&input, &mut bins);
            fft.irfft(&bins, &mut recon);
            let max_err = input
                .iter()
                .zip(recon.iter())
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(max_err < 1e-4, "n={n} max_err={max_err}");
        }
    }

    #[test]
    fn matches_naive_dft_across_radices() {
        for n in [12usize, 15, 28, 30, 60, 64, 120, 320, 480] {
            let mut fft = MixedRadixFft::new(n);
            let real: Vec<f32> = (0..n)
                .map(|i| ((i as f32) * 0.21).sin() - 0.35 * ((i as f32) * 0.63).cos())
                .collect();
            let c_in: Vec<C32> = real.iter().map(|&v| C32::new(v, 0.0)).collect();
            let expected = naive_dft(&c_in);

            let mut c_out = vec![C32::default(); n];
            fft.forward(&c_in, &mut c_out);
            let max_c_err = c_out
                .iter()
                .zip(expected.iter())
                .map(|(a, b)| (a.re - b.re).abs().max((a.im - b.im).abs()))
                .fold(0.0f32, f32::max);
            assert!(max_c_err < 5e-3, "forward n={n} max_c_err={max_c_err}");

            let mut r_bins = vec![C32::default(); n / 2 + 1];
            fft.rfft(&real, &mut r_bins);
            let max_r_err = r_bins
                .iter()
                .zip(expected.iter())
                .map(|(a, b)| (a.re - b.re).abs().max((a.im - b.im).abs()))
                .fold(0.0f32, f32::max);
            assert!(max_r_err < 5e-3, "rfft n={n} max_r_err={max_r_err}");
        }
    }

    #[test]
    #[ignore]
    fn bench_fft_48k_roundtrip() {
        use std::hint::black_box;
        use std::time::Instant;
        for &(n, iters) in &[
            (960usize, 10_000usize),
            (480, 10_000),
            (320, 10_000),
            (512, 10_000),
        ] {
            let mut fft = MixedRadixFft::new(n);
            let input: Vec<f32> = (0..n)
                .map(|i| ((i as f32) * 0.13).sin() + 0.4 * ((i as f32) * 0.47).cos())
                .collect();
            let mut bins = vec![C32::default(); n / 2 + 1];
            let mut recon = vec![0.0f32; n];
            for _ in 0..100 {
                fft.rfft(&input, &mut bins);
                fft.irfft(&bins, &mut recon);
            }
            let t0 = Instant::now();
            let mut acc = 0.0f32;
            for _ in 0..iters {
                fft.rfft(black_box(&input), &mut bins);
                fft.irfft(black_box(&bins), &mut recon);
                acc += recon[0];
            }
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            println!(
                "[BENCH] fft_rfft_irfft(n={n}, iters={iters}): total={ms:.3} ms ({:.2} us/roundtrip, acc={acc:.2})",
                ms * 1000.0 / iters as f64
            );
        }
    }
}
