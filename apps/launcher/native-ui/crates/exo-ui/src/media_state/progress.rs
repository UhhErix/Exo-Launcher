use super::*;

pub fn slider_live_geometry_h(width: f32, fraction: f32, track_h: f32) -> ([f32; 4], [f32; 2]) {
    let thumb_side = (exo_kit::SLIDER_HIT - exo_kit::SLIDER_THUMB) * 0.5;
    // A zero-height or unusably wide rail has no paintable fill.
    if !(0.0..=1.0e9).contains(&width) || !track_h.is_finite() || track_h <= 0.0 {
        return ([0.0; 4], [0.0, thumb_side]);
    }
    let frac = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let filled = ((width * frac * 2.0).round() * 0.5).min(width);
    let thumb_max = (width - exo_kit::SLIDER_THUMB).max(0.0);
    let thumb_at = (filled - exo_kit::SLIDER_THUMB * 0.5)
        .round()
        .clamp(0.0, thumb_max);
    ([0.0, 0.0, filled, track_h], [thumb_at, thumb_side])
}

pub fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn music_position_ms(pb: &MusicPlayback, anchor_s: f64, now_s: f64) -> Option<f64> {
    let pos = pb.position_ms? as f64;
    if !pos.is_finite() || pos < 0.0 {
        return None;
    }
    let rate = if pb.is_playing() {
        pb.rate
            .filter(|r| r.is_finite())
            .unwrap_or(1.0)
            .clamp(0.0, 16.0)
    } else {
        0.0
    };
    let elapsed_ms = if anchor_s.is_finite() && now_s.is_finite() {
        (now_s - anchor_s).max(0.0) * 1000.0
    } else {
        0.0
    };
    let raw = pos + elapsed_ms * rate;
    let finite = if raw.is_finite() { raw } else { pos };
    match pb.duration_ms {
        Some(dur) if dur > 0 => Some(finite.min(dur as f64)),
        _ => Some(finite),
    }
}

pub fn format_time_clock(ms: Option<f64>) -> String {
    let Some(v) = ms.filter(|v| v.is_finite() && *v >= 0.0) else {
        return "–:––".into();
    };
    let secs = (v / 1000.0).floor() as u64;
    format!("{}:{:02}", secs / 60, secs % 60)
}

pub fn format_remaining_clock(pos_ms: Option<f64>, dur_ms: Option<i64>) -> String {
    match (pos_ms, dur_ms) {
        (Some(p), Some(d)) if p.is_finite() && d > 0 => {
            let rem_ms = (d as f64 - p).max(0.0);
            let secs = (rem_ms / 1000.0).ceil() as u64;
            format!("-{}:{:02}", secs / 60, secs % 60)
        }
        (None, Some(d)) if d > 0 => format_time_clock(Some(d as f64)),
        _ => "–:––".into(),
    }
}

pub fn format_commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        let rem = s.len() - i;
        if i > 0 && rem.is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn needs_music_playback_refresh(control_ok: bool, playback: Option<&MusicPlayback>) -> bool {
    if !control_ok {
        return true;
    }
    playback.is_some_and(|p| !p.source.is_empty() && !p.source.eq_ignore_ascii_case("page"))
}
