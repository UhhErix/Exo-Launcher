use super::*;

pub fn lyric_word_color(w: &exo_rpc::LyricsWord, pos_ms: f64) -> Color {
    let fg = exo_kit::FG;
    if !pos_ms.is_finite() || !w.start.is_finite() || !w.end.is_finite() {
        return if w.bg { fg.alpha(0.56) } else { fg.alpha(0.64) };
    }
    if pos_ms >= w.end {
        if w.bg { fg.alpha(0.84) } else { fg }
    } else if pos_ms >= w.start {
        let span = (w.end - w.start).max(40.0);
        let raw = (pos_ms - w.start) / span;
        let frac = if raw.is_finite() {
            raw.clamp(0.0, 1.0) as f32
        } else {
            1.0
        };
        let a = if w.bg {
            0.58 + 0.26 * frac
        } else {
            0.65 + 0.35 * frac
        };
        fg.alpha(a)
    } else if w.bg {
        fg.alpha(0.56)
    } else {
        fg.alpha(0.64)
    }
}

pub fn sanitize_lyrics_lines(mut lines: Vec<LyricsLine>, synced: bool) -> Vec<LyricsLine> {
    if synced {
        lines.retain(|l| l.start.is_finite());
        lines.sort_by(|a, b| a.start.total_cmp(&b.start));
    }
    for line in &mut lines {
        line.words
            .retain(|w| w.start.is_finite() && w.end.is_finite() && w.end >= w.start);
        line.words.sort_by(|a, b| a.start.total_cmp(&b.start));
    }
    lines
}

pub fn lyrics_active_index(
    lines: &[LyricsLine],
    synced: bool,
    pos_ms: Option<f64>,
) -> Option<usize> {
    if !synced {
        return None;
    }
    let pos = pos_ms.filter(|p| p.is_finite())?;
    let mut best: Option<(usize, f64)> = None;
    for (i, line) in lines.iter().enumerate() {
        if line.start.is_finite()
            && line.start <= pos
            && best.is_none_or(|(_, best_start)| line.start >= best_start)
        {
            best = Some((i, line.start));
        }
    }
    best.map(|(i, _)| i)
}

pub fn lyrics_gap_before(prev_end: Option<f64>, start: f64) -> Option<(f64, f64)> {
    let before = prev_end?;
    if start.is_finite() && before.is_finite() && start - before >= 4000.0 {
        Some((before, start))
    } else {
        None
    }
}

#[cfg(test)]
pub fn lyrics_gaps(lines: &[LyricsLine]) -> Vec<Option<(f64, f64)>> {
    lines
        .iter()
        .enumerate()
        .map(|(idx, line)| {
            let before = if idx == 0 {
                Some(0.0)
            } else {
                lines[idx - 1].words.iter().map(|w| w.end).reduce(f64::max)
            };
            lyrics_gap_before(before, line.start)
        })
        .collect()
}
