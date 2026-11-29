use crate::driver_cache::{CacheFootprint, default_driver_cache_roots, snapshot_cache_footprint};
use crate::pso_dx12::Dx12WarmContext;
use crate::pso_store::{pipeline_library_path, read_pipeline_library_if_compatible};
use crate::scheduler::PauseController;
use crate::types::{VerificationMethod, VerificationProof};
use crate::worker::{WorkerLaunchSpec, WorkerMode, WorkerPsoJob, run_isolated_batch};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_COMPUTE_PIPELINE_STATE_DESC, D3D12_PIPELINE_STATE_FLAG_NONE, D3D12_SHADER_BYTECODE,
    ID3D12PipelineLibrary, ID3D12PipelineState,
};
use windows::core::PCWSTR;

const MAX_VERIFY_SAMPLE: usize = 16;
const CACHE_HIT_THRESHOLD_US: u64 = 2_500;

pub fn select_verification_sample(jobs: &[WorkerPsoJob], max_sample: usize) -> Vec<WorkerPsoJob> {
    let cap = max_sample.clamp(1, MAX_VERIFY_SAMPLE);
    if jobs.len() <= cap {
        return jobs.to_vec();
    }
    let step = (jobs.len() as f64) / (cap as f64);
    let mut out = Vec::with_capacity(cap);
    for i in 0..cap {
        let idx = ((i as f64) * step).floor() as usize;
        if let Some(job) = jobs.get(idx.min(jobs.len() - 1)) {
            out.push(job.clone());
        }
    }
    out
}

pub fn median_ms(samples_us: &[u64]) -> f64 {
    if samples_us.is_empty() {
        return 0.0;
    }
    let mut sorted = samples_us.to_vec();
    sorted.sort_unstable();
    let mid = sorted.len() / 2;
    let med_us = if sorted.len() % 2 == 1 {
        sorted[mid] as f64
    } else {
        (sorted[mid - 1] as f64 + sorted[mid] as f64) * 0.5
    };
    med_us / 1000.0
}

pub fn snapshot_default_driver_cache() -> CacheFootprint {
    let roots = default_driver_cache_roots();
    snapshot_cache_footprint(&roots)
}

#[allow(clippy::too_many_arguments)]
pub fn verify_driver_cache_fresh_process(
    game_id: &str,
    worker_exe: PathBuf,
    worker_args: Vec<String>,
    stage_root: PathBuf,
    stage_exe_name: Option<String>,
    jobs: &[WorkerPsoJob],
    cold_timings_us: Option<&HashMap<u32, u64>>,
    cache_delta_bytes: i64,
    cache_delta_files: i64,
    ctrl: &PauseController,
) -> Result<VerificationProof, String> {
    if jobs.is_empty() {
        return Err("no pipelines available to verify".into());
    }
    let sample = select_verification_sample(jobs, MAX_VERIFY_SAMPLE);
    let spec = WorkerLaunchSpec {
        worker_exe,
        worker_args,
        stage_root,
        stage_exe_name,
        mode: WorkerMode::VerifyTimingsOnly,
        threads: 1,
        out_library_path: None,
        per_item_timeout: Duration::from_secs(15),
        max_restarts: 2,
    };

    let report = run_isolated_batch(&spec, &sample, ctrl, |_, _, _| {})?;
    let mut warm_us_list = Vec::new();
    let mut cold_us_list = Vec::new();
    let mut cache_hits = 0usize;

    for t in &report.timings {
        if !t.ok {
            continue;
        }
        warm_us_list.push(t.elapsed_us);
        if let Some(cold_map) = cold_timings_us
            && let Some(&cold_us) = cold_map.get(&t.index)
        {
            cold_us_list.push(cold_us);
            if t.elapsed_us < CACHE_HIT_THRESHOLD_US
                || (cold_us > 0 && t.elapsed_us.saturating_mul(2) <= cold_us)
            {
                cache_hits += 1;
            }
        } else if t.elapsed_us < CACHE_HIT_THRESHOLD_US {
            cache_hits += 1;
        }
    }

    let sampled_ok = warm_us_list.len();
    let warm_median_ms = median_ms(&warm_us_list);
    let cold_median_ms = if !cold_us_list.is_empty() {
        median_ms(&cold_us_list)
    } else {
        warm_median_ms
    };
    let speedup_ratio = if !cold_us_list.is_empty() && warm_median_ms > 0.001 {
        cold_median_ms / warm_median_ms
    } else {
        1.0
    };
    let hit_rate = if sampled_ok > 0 {
        cache_hits as f64 / sampled_ok as f64
    } else {
        0.0
    };

    let verified_landed = sampled_ok > 0
        && ((hit_rate >= 0.75
            && (speedup_ratio >= 1.5
                || warm_median_ms < (CACHE_HIT_THRESHOLD_US as f64 / 1000.0)))
            || (cache_delta_bytes > 0 && hit_rate >= 0.5));

    let summary = if verified_landed {
        format!(
            "Verified in fresh process: {cache_hits}/{sampled_ok} hits ({:.0}%), cold {cold_median_ms:.2} ms -> warm {warm_median_ms:.2} ms ({speedup_ratio:.1}x), cache delta {:+} bytes ({:+} files).",
            hit_rate * 100.0,
            cache_delta_bytes,
            cache_delta_files
        )
    } else {
        format!(
            "Not confirmed in driver cache: {cache_hits}/{sampled_ok} hits ({:.0}%), cold {cold_median_ms:.2} ms -> warm {warm_median_ms:.2} ms ({speedup_ratio:.1}x), cache delta {:+} bytes.",
            hit_rate * 100.0,
            cache_delta_bytes
        )
    };

    Ok(VerificationProof {
        game_id: game_id.to_string(),
        method: VerificationMethod::FreshProcessTimingAndCacheDelta,
        sampled_pipelines: sampled_ok,
        cache_hits,
        hit_rate,
        cold_median_ms,
        warm_median_ms,
        speedup_ratio,
        driver_cache_delta_bytes: cache_delta_bytes,
        driver_cache_delta_files: cache_delta_files,
        verified_landed,
        driver_version: report.driver_version,
        summary,
    })
}

pub fn verify_pipeline_library_warm_load(
    data_dir: &Path,
    game_id: &str,
    jobs: &[WorkerPsoJob],
) -> Result<VerificationProof, String> {
    let ctx = Dx12WarmContext::new()?;
    let lib_path = pipeline_library_path(data_dir, game_id);
    let Some((_hdr, lib_blob)) = read_pipeline_library_if_compatible(
        &lib_path,
        ctx.vendor_id(),
        ctx.device_id(),
        ctx.driver_version(),
    )?
    else {
        return Err("no compatible saved pipeline library for current GPU driver".into());
    };

    let sample = select_verification_sample(jobs, MAX_VERIFY_SAMPLE);
    let lib: ID3D12PipelineLibrary = unsafe {
        ctx.device()
            .CreatePipelineLibrary(&lib_blob)
            .map_err(|e| format!("CreatePipelineLibrary(load) failed: {e}"))?
    };

    let mut warm_us = Vec::new();
    let mut hits = 0usize;
    for job in &sample {
        if job.record.kind != crate::pso_format::RecordedPsoKind::Compute {
            continue;
        }
        let Ok(rs) = ctx.create_root_signature(&job.record.root_sig_blob) else {
            continue;
        };
        let mut wname: Vec<u16> = format!(
            "p_{}",
            &job.record.key_hex[..job.record.key_hex.len().min(32)]
        )
        .encode_utf16()
        .collect();
        wname.push(0);
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&rs) },
            CS: D3D12_SHADER_BYTECODE {
                pShaderBytecode: job.record.cs.as_ptr() as *const _,
                BytecodeLength: job.record.cs.len(),
            },
            NodeMask: job.record.node_mask,
            CachedPSO: Default::default(),
            Flags: D3D12_PIPELINE_STATE_FLAG_NONE,
        };
        let t0 = Instant::now();
        let loaded: windows::core::Result<ID3D12PipelineState> =
            unsafe { lib.LoadComputePipeline(PCWSTR(wname.as_ptr()), &desc) };
        if loaded.is_ok() {
            hits += 1;
            warm_us.push(t0.elapsed().as_micros() as u64);
        }
    }

    let sampled = sample.len();
    let warm_med = median_ms(&warm_us);
    let hit_rate = if sampled > 0 {
        hits as f64 / sampled as f64
    } else {
        0.0
    };
    let verified = hits > 0 && hit_rate >= 0.75;
    Ok(VerificationProof {
        game_id: game_id.to_string(),
        method: VerificationMethod::PipelineLibraryWarmLoad,
        sampled_pipelines: sampled,
        cache_hits: hits,
        hit_rate,
        cold_median_ms: warm_med,
        warm_median_ms: warm_med,
        speedup_ratio: 1.0,
        driver_cache_delta_bytes: lib_blob.len() as i64,
        driver_cache_delta_files: 1,
        verified_landed: verified,
        driver_version: ctx.driver_version().to_string(),
        summary: format!(
            "PipelineLibrary warm load: {hits}/{sampled} pipelines loaded ({:.0}%), median {warm_med:.3} ms.",
            hit_rate * 100.0
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_ms_computes_odd_and_even_samples() {
        assert!((median_ms(&[1000, 5000, 3000]) - 3.0).abs() < 1e-6);
        assert!((median_ms(&[1000, 2000, 4000, 8000]) - 3.0).abs() < 1e-6);
        assert_eq!(median_ms(&[]), 0.0);
    }
}
