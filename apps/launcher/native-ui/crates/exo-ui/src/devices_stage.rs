use crate::state::AppState;
use exo_kit::{
    BG, CONTROL_GAP, DETAIL_BAND_GAP, DETAIL_BAND_PAD, DETAIL_BAND_STACK_GAP, DETAIL_BAND_TOP,
    DETAIL_BOTTOM, DETAIL_COLUMN_GAP, DETAIL_HEAD_WEIGHT, DETAIL_NAME_MIN_W,
    DETAIL_PENDING_CLEARANCE, DETAIL_ROW_STACK_W, DETAIL_ROW_WEIGHT, DETAIL_SECTION_GAP,
    DETAIL_SECTIONS_TOP, DETAIL_SLIDER_MAX_W, DETAIL_SLIDER_MIN_W, DETAIL_SLIDER_SHARE,
    DETAIL_TITLE_LINES, DETAIL_TOP, DETAIL_TWO_COLUMN_W, DEVICE_NAME_GAP, ExoScrollBar, FG,
    ListRow, Metric, NOTE_PAD_Y, PAGE_X, PENDING_BAR_H, STATUS_DOT, STATUS_DOT_GAP, STATUS_ROW_H,
    STATUS_WORDS_GAP, Segmented, Switch, TOP_BAR_H, Tone, back_pill, divider_strong, fg_secondary,
    fg_tertiary, metric_hug_width, metric_row_hug, page_scroll_fade, scaled, section_aside,
    section_head, status_dot, type_control, type_detail, type_device_name, type_section,
};
use exo_rpc::PeripheralPort;
use rune::{Color, El, ScrollSpec, col, el, row, text};

pub(crate) fn viewport(s: &AppState) -> (f32, f32) {
    let w = s.chrome.top_bar_width;
    let h = s.chrome.window_height;
    (
        if w > 0.0 { w } else { 1280.0 },
        if h > 0.0 { h } else { 800.0 },
    )
}

pub(crate) fn two_columns(window_w: f32) -> bool {
    window_w >= DETAIL_TWO_COLUMN_W
}

pub(crate) fn column_width(s: &AppState) -> f32 {
    let window_w = viewport(s).0;
    let content = window_w - 2.0 * PAGE_X;
    if two_columns(window_w) {
        (content - DETAIL_COLUMN_GAP) * 0.5
    } else {
        content
    }
}

pub(crate) fn narrow_column(s: &AppState) -> bool {
    column_width(s) < scaled(DETAIL_ROW_STACK_W)
}

pub(crate) fn slider_width(s: &AppState) -> f32 {
    (column_width(s) * DETAIL_SLIDER_SHARE).clamp(DETAIL_SLIDER_MIN_W, DETAIL_SLIDER_MAX_W)
}

pub(crate) fn status_line(tone: Tone, words: impl Into<String>, ink: Color) -> El {
    row()
        .w_full()
        .min_w(0.0)
        .min_h(scaled(STATUS_ROW_H))
        .gap(STATUS_WORDS_GAP)
        .center_y()
        .child(status_dot(tone, STATUS_DOT, None))
        .child(
            text(words.into())
                .font(type_detail())
                .color(ink)
                .min_w(0.0)
                .truncate(),
        )
}

pub(crate) struct Section {
    body: El,
    weight: f32,
}

impl Section {
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.body = self.body.key(key.into());
        self
    }

    pub fn weigh(mut self, extra: f32) -> Self {
        if self.weight > 0.0 {
            self.weight += extra;
        }
        self
    }
}

pub(crate) fn detail_section(title: &str, aside: Option<String>, rows: Vec<El>) -> Section {
    if rows.is_empty() {
        return Section {
            body: el(),
            weight: 0.0,
        };
    }
    let weight = DETAIL_HEAD_WEIGHT + rows.len() as f32 * DETAIL_ROW_WEIGHT;
    Section {
        body: col()
            .w_full()
            .child(section_head(title, aside.map(section_aside)))
            .children(rows),
        weight,
    }
}

pub(crate) fn left_column_len(weights: &[f32]) -> usize {
    let total: f32 = weights.iter().sum();
    let mut left = 0.0;
    let mut best = (f32::MAX, weights.len());
    for (i, weight) in weights.iter().enumerate() {
        left += weight;
        let taller = left.max(total - left);
        if taller < best.0 {
            best = (taller, i + 1);
        }
    }
    best.1
}

pub(crate) struct DetailPage {
    pub key: &'static str,
    pub category: &'static str,
    pub name: String,
    pub tone: Tone,
    pub meta: String,
    pub metrics: Vec<Metric>,
    pub advice: Vec<El>,
    pub sections: Vec<Section>,
    pub footnote: Option<El>,
    pub pending: Option<El>,
    pub layers: Vec<El>,
}

fn metrics_fit_beside(name: &str, metrics_w: f32, content: f32) -> bool {
    let room = content - metrics_w - DETAIL_BAND_GAP;
    if room < scaled(DETAIL_NAME_MIN_W) {
        return false;
    }
    let style = type_device_name();
    let (_, one) = rune::text::measure("Ag", &[], style, None);
    let (_, all) = rune::text::measure(name, &[], style, Some(room));
    all <= one * DETAIL_TITLE_LINES as f32 + 0.5
}

fn header_band(
    key: &str,
    category: &'static str,
    name: String,
    tone: Tone,
    meta: String,
    metrics: Vec<Metric>,
    content: f32,
) -> El {
    let beside =
        !metrics.is_empty() && metrics_fit_beside(&name, metric_hug_width(&metrics), content);
    let identity = col()
        .key(format!("{key}-identity"))
        .min_w(0.0)
        .child(text(category).font(type_section()).color(fg_secondary()))
        .child(
            text(name)
                .key(format!("{key}-title"))
                .role("heading")
                .font(type_device_name())
                .color(FG)
                .w_full()
                .mt(DEVICE_NAME_GAP)
                .wrap()
                .max_lines(DETAIL_TITLE_LINES),
        )
        .child(
            el().w_full()
                .mt(CONTROL_GAP)
                .child(status_line(tone, meta, fg_secondary()).key(format!("{key}-meta"))),
        );
    let figures = (!metrics.is_empty()).then(|| {
        metric_row_hug(
            metrics
                .into_iter()
                .enumerate()
                .map(|(i, metric)| metric.key(format!("{key}-metric-{i}")).build())
                .collect(),
        )
        .key(format!("{key}-metrics"))
    });
    let band = if beside {
        row()
            .w_full()
            .gap(DETAIL_BAND_GAP)
            .center_y()
            .child(identity.grow(1.0))
            .children(figures)
    } else {
        col()
            .w_full()
            .gap(DETAIL_BAND_STACK_GAP)
            .child(identity.w_full())
            .children(figures)
    };
    band.key(format!("{key}-band"))
}

pub(crate) fn detail_page(
    s: &AppState,
    page: DetailPage,
    on_back: impl Fn(&mut AppState) + 'static,
) -> El {
    let DetailPage {
        key,
        category,
        name,
        tone,
        meta,
        metrics,
        advice,
        sections,
        footnote,
        pending,
        layers,
    } = page;
    let window_w = viewport(s).0;
    let content = window_w - 2.0 * PAGE_X;
    let sections: Vec<Section> = sections.into_iter().filter(|s| s.weight > 0.0).collect();
    let split = if two_columns(window_w) && sections.len() > 1 {
        let weights: Vec<f32> = sections.iter().map(|s| s.weight).collect();
        left_column_len(&weights)
    } else {
        sections.len()
    };
    let mut left: Vec<El> = sections.into_iter().map(|s| s.body).collect();
    let right = left.split_off(split.min(left.len()));
    let column = |index: usize, bodies: Vec<El>| {
        col()
            .key(format!("detail-col-{index}"))
            .grow(1.0)
            .min_w(0.0)
            .gap(DETAIL_SECTION_GAP)
            .children(bodies)
    };
    let mut columns = row()
        .key("detail-columns")
        .w_full()
        .gap(DETAIL_COLUMN_GAP)
        .items_start()
        .child(column(0, left));
    if two_columns(window_w) && !right.is_empty() {
        columns = columns.child(column(1, right));
    }
    let bottom = if pending.is_some() {
        PENDING_BAR_H + DETAIL_PENDING_CLEARANCE
    } else {
        DETAIL_BOTTOM
    };
    let body = col()
        .w_full()
        .px(PAGE_X)
        .pt(DETAIL_TOP - TOP_BAR_H)
        .pb(bottom)
        .child(back_pill("dev-back", "Devices", on_back))
        .child(el().w_full().mt(DETAIL_BAND_TOP).child(header_band(
            key, category, name, tone, meta, metrics, content,
        )))
        .child(
            el().key(format!("{key}-rule"))
                .w_full()
                .mt(DETAIL_BAND_PAD)
                .child(divider_strong()),
        )
        .children((!advice.is_empty()).then(|| col().w_full().children(advice)))
        .child(columns.mt(DETAIL_SECTIONS_TOP))
        .children(footnote.map(|note| el().w_full().mt(DETAIL_SECTION_GAP).child(note)));
    let scroll = col()
        .key(format!("{key}-scroll"))
        .pin(Some(0.0), Some(TOP_BAR_H), Some(0.0), Some(0.0))
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(page_scroll_fade())
        .child(body)
        .exo_scroll_bar();
    el().key(key)
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(BG)
        .child(scroll)
        .children(pending)
        .children(layers)
}

pub(crate) fn note_row(words: impl Into<String>) -> El {
    el().w_full().py(NOTE_PAD_Y).child(
        text(words.into())
            .font(type_detail())
            .color(fg_tertiary())
            .w_full()
            .wrap(),
    )
}

pub(crate) fn row_below(child: El) -> El {
    el().w_full().py(NOTE_PAD_Y).child(child)
}

pub(crate) fn footnote(words: &str, icon: El) -> El {
    row()
        .w_full()
        .gap(CONTROL_GAP)
        .center_y()
        .child(icon)
        .child(
            text(words)
                .font(type_detail())
                .color(fg_tertiary())
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
}

pub(crate) fn device_row(
    label: impl Into<String>,
    detail: Option<String>,
    error: Option<String>,
    control: Option<El>,
) -> El {
    let mut r = ListRow::new(label).detail(detail).error(error);
    if let Some(c) = control {
        r = r.control(c);
    }
    r.build()
}

pub(crate) fn value_words(words: impl Into<String>, tone: Tone) -> El {
    let words = words.into();
    if tone == Tone::Neutral {
        return text(words).font(type_control()).color(fg_secondary());
    }
    row()
        .gap(STATUS_DOT_GAP)
        .center_y()
        .child(status_dot(tone, STATUS_DOT, None))
        .child(text(words).font(type_control()).color(FG))
}

pub(crate) fn device_switch_press(
    key: impl Into<String>,
    label: impl Into<String>,
    on: bool,
    disabled: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    Switch::new(key, label, on)
        .disabled(disabled)
        .on_press(on_press)
}

pub(crate) fn segmented(
    key: &str,
    label: &str,
    selected: impl Into<String>,
    options: Vec<(String, String)>,
    disabled: bool,
    on_pick: impl Fn(&mut AppState, &str) + 'static,
) -> El {
    let mut control = Segmented::new(key, label, selected, move |s: &mut AppState, value, _| {
        on_pick(s, value)
    })
    .disabled(disabled);
    for (value, words) in options {
        control = control.option(value, words);
    }
    control.build()
}

pub(crate) fn port_advice(port: &PeripheralPort) -> Option<(&'static str, &'static str)> {
    match port.better.as_deref() {
        Some("free") => Some((
            "Move it to a processor USB port",
            "Ports wired straight to the processor skip the chipset, so input arrives sooner.",
        )),
        Some("hub") => Some((
            "Plug it straight into the PC",
            "A hub adds a stop between it and the PC.",
        )),
        _ => None,
    }
}

pub(crate) fn port_advice_words(port: &PeripheralPort) -> Option<(&'static str, String)> {
    let (title, how) = port_advice(port)?;
    let now = crate::devices_audio::port_words(port);
    let now = now
        .strip_prefix("Through")
        .map_or(now.clone(), |rest| format!("through{rest}"));
    Some((title, format!("{how} Now: {now}.")))
}

pub(crate) fn port_advice_row(key: &str, port: Option<&PeripheralPort>) -> Option<El> {
    let (title, detail) = port_advice_words(port?)?;
    Some(
        ListRow::new(title)
            .key(key)
            .icon(status_dot(Tone::Warn, STATUS_DOT, None))
            .detail(Some(detail))
            .build(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_columns_balance_whole_sections_in_reading_order() {
        assert_eq!(left_column_len(&[100.0, 100.0, 100.0, 100.0]), 2);
        assert_eq!(left_column_len(&[300.0, 100.0, 100.0, 100.0]), 1);
        assert_eq!(left_column_len(&[100.0, 100.0, 300.0]), 2);
        assert_eq!(left_column_len(&[120.0]), 1);
        assert_eq!(left_column_len(&[]), 0);
    }
}
