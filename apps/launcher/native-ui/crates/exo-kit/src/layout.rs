use crate::button::{Btn, BtnKind, IconBtn};
use crate::components::{modal_card_transition, modal_scrim_transition};
use crate::controls::value_field;
use crate::icons::icon_close;
use crate::material::{Ground, Material, Shape, material};
use crate::scrollbar::ExoScrollBar;
use crate::tokens::{
    BG, COLUMN_GAP, CONTROL_GAP, DIALOG_MAX_W, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH,
    LABEL_VALUE_GAP, LIST_ROW_PAD_X, MOTION_IN, MOTION_OUT, PAGE_BOTTOM, PAGE_SCROLL_FADE_BOTTOM,
    PAGE_SCROLL_FADE_TOP, PAGE_TOP, PAGE_X, PANEL_PAD_BOTTOM, PANEL_PAD_TOP, PANEL_PAD_X,
    PENDING_BAR_H, RADIUS_FIELD, RADIUS_PILL, ROW_GAP, ROW_MIN_H, ROW_PRESS_SCALE,
    SECTION_HEAD_PAD, SECTION_HEAD_TO_ROWS, TOAST_H, TOP_BAR_H, bad, fg_secondary, fg_tertiary,
    focus_ring_color, good, hairline, hairline_strong, hover_fill, pressed_fill, scaled,
    scrim_fill, selected_fill, type_body, type_control, type_dialog_title, type_label, type_metric,
    type_metric_unit, type_page_title, type_page_title_compact, type_panel_title, type_row_title,
    type_section, type_title, warn,
};
use rune::{
    Align, Color, Cursor, El, Live, ScrollFade, ScrollPos, ScrollSpec, Tx, col, el, row, text,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub fn divider() -> El {
    el().w_full().h(1.0).fill(hairline()).a11y_hidden()
}

pub fn divider_strong() -> El {
    el().w_full().h(1.0).fill(hairline_strong()).a11y_hidden()
}

pub fn vdivider() -> El {
    el().w(1.0).h_full().fill(hairline_strong()).a11y_hidden()
}

pub fn page_scroll_fade() -> ScrollFade {
    ScrollFade::strength(PAGE_SCROLL_FADE_TOP)
        .with_end(ScrollFade::strength(PAGE_SCROLL_FADE_BOTTOM))
}

pub fn compact_scroll_fade() -> ScrollFade {
    ScrollFade::strength(12.0).with_end(ScrollFade::strength(18.0))
}

fn section_label(title: String) -> El {
    text(title)
        .font(type_section())
        .color(fg_secondary())
        .grow(1.0)
        .min_w(0.0)
        .wrap()
}

pub fn section_head(title: impl Into<String>, action: Option<El>) -> El {
    col()
        .w_full()
        .child(
            row()
                .w_full()
                .pb(SECTION_HEAD_PAD)
                .gap(12.0)
                .center_y()
                .justify_between()
                .child(section_label(title.into()))
                .children(action),
        )
        .child(divider_strong())
}

pub fn section_head_keyed(
    key: impl Into<String>,
    title: impl Into<String>,
    action: Option<El>,
) -> El {
    col()
        .w_full()
        .child(
            row()
                .w_full()
                .pb(SECTION_HEAD_PAD)
                .gap(12.0)
                .center_y()
                .justify_between()
                .child(section_label(title.into()).key(key))
                .children(action),
        )
        .child(divider_strong())
}

pub fn section_aside(words: impl Into<String>) -> El {
    text(words.into()).font(type_section()).color(fg_tertiary())
}

pub fn section(title: Option<&str>, action: Option<El>) -> El {
    let mut s = col().w_full();
    match (title, action) {
        (Some(t), a) => {
            s = s
                .child(section_head(t, a))
                .child(el().h(SECTION_HEAD_TO_ROWS))
        }
        (None, Some(a)) => s = s.child(row().w_full().justify_end().center_y().child(a)),
        (None, None) => {}
    }
    s
}

pub fn list_section(title: Option<&str>, action: Option<El>, rows: Vec<El>) -> El {
    section(title, action).children(rows)
}

pub fn rows_of(rows: Vec<El>) -> El {
    col().w_full().children(rows)
}

pub fn row_note(words: impl Into<String>, ink: Color) -> El {
    el().w_full().py(10.0).child(
        text(words.into())
            .font(crate::tokens::type_detail())
            .color(ink)
            .w_full()
            .wrap(),
    )
}

pub fn row_block(child: El) -> El {
    el().w_full().py(12.0).child(child)
}

pub fn row_extra(child: El) -> El {
    col().w_full().pb(14.0).gap(10.0).child(child)
}

pub struct ListRow {
    label: String,
    detail: Option<String>,
    error: Option<String>,
    changed: Option<String>,
    highlight: bool,
    interactive: bool,
    compact: bool,
    divider: bool,
    key: Option<String>,
    icon: Option<El>,
    control: Option<El>,
}

pub type SetRow = ListRow;

impl ListRow {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: None,
            error: None,
            changed: None,
            highlight: false,
            interactive: false,
            compact: false,
            divider: true,
            key: None,
            icon: None,
            control: None,
        }
    }

    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    pub fn detail(mut self, detail: Option<impl Into<String>>) -> Self {
        self.detail = detail.map(Into::into).filter(|s| !s.is_empty());
        self
    }

    pub fn error(mut self, error: Option<impl Into<String>>) -> Self {
        self.error = error.map(Into::into).filter(|s| !s.is_empty());
        self
    }

    pub fn changed(mut self, from: Option<impl Into<String>>) -> Self {
        self.changed = from.map(Into::into).filter(|s| !s.is_empty());
        self
    }

    pub fn highlight(mut self, on: bool) -> Self {
        self.highlight = on;
        self
    }

    pub fn interactive(mut self, on: bool) -> Self {
        self.interactive = on;
        self
    }

    pub fn divider(mut self, on: bool) -> Self {
        self.divider = on;
        self
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn icon(mut self, icon: El) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn control(mut self, control: El) -> Self {
        self.control = Some(control);
        self
    }

    fn text_col(&self) -> El {
        let (label_key, sub_key) = match self.key {
            Some(ref k) => (format!("{k}-label"), format!("{k}-sub")),
            None => (
                format!("set-label-{}", self.label),
                format!("set-sub-{}", self.label),
            ),
        };
        let mut left = col().grow(1.0).min_w(0.0).gap(3.0).child(
            text(self.label.clone())
                .key(label_key)
                .font(type_row_title())
                .color(FG)
                .w_full()
                .wrap(),
        );
        if let Some(ref from) = self.changed {
            left = left.child(
                row()
                    .gap(7.0)
                    .center_y()
                    .child(el().size(6.0, 6.0).radius(RADIUS_PILL).fill(FG))
                    .child(
                        text(from.clone())
                            .key(sub_key.clone())
                            .font(crate::tokens::type_detail())
                            .color(FG)
                            .wrap(),
                    ),
            );
        } else if let Some(ref sub) = self.detail {
            left = left.child(
                text(sub.clone())
                    .key(sub_key)
                    .font(crate::tokens::type_detail())
                    .color(fg_tertiary())
                    .w_full()
                    .wrap(),
            );
        }
        if let Some(ref err) = self.error {
            left = left.child(
                text(err.clone())
                    .font(crate::tokens::type_detail())
                    .color(bad())
                    .w_full()
                    .wrap(),
            );
        }
        left
    }

    fn surface(&self, interactive: bool) -> El {
        let pad_y = if self.compact { 8.0 } else { 12.0 };
        let inset = interactive || self.highlight;
        let mut surface = col()
            .min_h(if self.compact { 47.0 } else { ROW_MIN_H - 1.0 })
            .py(pad_y)
            .justify_center()
            .radius(RADIUS_FIELD);
        surface = if inset {
            surface.mx(-LIST_ROW_PAD_X).px(LIST_ROW_PAD_X)
        } else {
            surface.w_full()
        };
        if let Some(ref k) = self.key {
            surface = surface.key(format!("{k}-surface"));
        }
        if self.highlight {
            surface = surface.fill(selected_fill());
        }
        if interactive {
            surface = surface
                .role("button")
                .label(self.label.clone())
                .focusable(true)
                .hit()
                .cursor(Cursor::Pointer)
                .press_on_down()
                .press_scale(ROW_PRESS_SCALE)
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .focus_fill(selected_fill())
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                .child(crate::focus::focus_contrast(
                    RADIUS_FIELD,
                    FOCUS_RING_OFFSET,
                ))
                .motion(MOTION_OUT);
        }
        surface
    }

    fn outer(&self, surface: El) -> El {
        let mut outer = col().w_full();
        if let Some(ref k) = self.key {
            outer = outer.key(k.clone());
        }
        outer = outer.child(surface);
        if self.divider {
            outer = outer.child(divider());
        }
        outer
    }

    fn build_inner(mut self, interactive: bool) -> (Self, El) {
        let text_col = self.text_col();
        let left = match self.icon.take() {
            Some(ic) => row()
                .grow(1.0)
                .min_w(0.0)
                .gap(14.0)
                .center_y()
                .child(ic)
                .child(text_col),
            None => text_col,
        };
        let trailing = self.control.take().map(|ctrl| {
            let wrap = row().gap(CONTROL_GAP).justify_end().center_y().child(ctrl);
            if interactive {
                wrap.hover_alone()
            } else {
                wrap
            }
        });
        let content = row()
            .w_full()
            .gap(ROW_GAP)
            .justify_between()
            .center_y()
            .child(left)
            .children(trailing);
        let surface = self.surface(interactive).child(content);
        (self, surface)
    }

    pub fn build(self) -> El {
        let interactive = self.interactive;
        let (me, surface) = self.build_inner(interactive);
        me.outer(surface)
    }

    pub fn on_press<S: 'static>(self, f: impl Fn(&mut S) + 'static) -> El {
        let (me, surface) = self.build_inner(true);
        me.outer(surface.on_press(f))
    }

    pub fn on_press_tx<S: 'static>(self, f: impl Fn(&mut S, &mut Tx) + 'static) -> El {
        let (me, surface) = self.build_inner(true);
        me.outer(surface.on_press_tx(f))
    }

    pub fn build_stacked(mut self, below: El) -> El {
        let text_col = self.text_col();
        let _ = self.control.take();
        let interactive = self.interactive;
        let surface = self.surface(interactive).child(
            col()
                .w_full()
                .gap(if self.compact { 8.0 } else { 12.0 })
                .child(row().w_full().center_y().child(text_col))
                .child(below),
        );
        self.outer(surface)
    }
}

pub fn set_row(
    title: &str,
    subtitle: Option<&str>,
    error: Option<&str>,
    highlight: bool,
    control: El,
) -> El {
    ListRow::new(title)
        .detail(subtitle)
        .error(error)
        .highlight(highlight)
        .control(control)
        .build()
}

pub fn value_row(label: &str, value: impl Into<String>, trailing: Option<El>) -> El {
    let mut items = vec![crate::controls::value_text(value)];
    items.extend(trailing);
    ListRow::new(label)
        .control(crate::controls::controls(items))
        .build()
}

pub fn slider_control(track: El, value: impl Into<String>) -> El {
    crate::controls::slider_with_value(track, value_field(value, None))
}

type HeaderLives = HashMap<String, Live<f32>>;

thread_local! {
    static HEADER_SCROLL: RefCell<HeaderLives> = RefCell::new(HashMap::new());
}

const HEADER_REVEAL: f32 = 28.0;
const HEADER_ROW_H: f32 = 64.0;

fn header_glass_live(key: &str) -> Live<f32> {
    HEADER_SCROLL.with(|cell| {
        let mut map = cell.borrow_mut();
        if map.len() > 64 && !map.contains_key(key) {
            map.clear();
        }
        map.entry(key.to_owned())
            .or_insert_with(|| Live::new(0.0))
            .clone()
    })
}

pub fn header_scroll_tracker(key: &str) -> impl Fn(ScrollPos) + 'static {
    let glass = header_glass_live(key);
    move |at: ScrollPos| {
        glass.set((at.offset[1] / HEADER_REVEAL).clamp(0.0, 1.0));
    }
}

pub fn header_anchor_key(key: &str) -> String {
    format!("{key}-anchor")
}

pub fn header_anchor(key: &str) -> El {
    el().key(header_anchor_key(key))
        .w_full()
        .h(0.0)
        .a11y_hidden()
}
pub struct PageHeader {
    key: String,
    title: String,
    title_key: Option<String>,
    count: Option<String>,
    leading: Option<El>,
    status: Option<El>,
    actions: Vec<El>,
    sticky: bool,
    scrolled: Option<bool>,
}

impl PageHeader {
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            title_key: None,
            count: None,
            leading: None,
            status: None,
            actions: Vec::new(),
            sticky: true,
            scrolled: None,
        }
    }

    pub fn count(mut self, count: Option<String>) -> Self {
        self.count = count;
        self
    }

    pub fn scrolled(mut self, scrolled: bool) -> Self {
        self.scrolled = Some(scrolled);
        self
    }

    pub fn title_key(mut self, key: impl Into<String>) -> Self {
        self.title_key = Some(key.into());
        self
    }

    pub fn leading(mut self, leading: El) -> Self {
        self.leading = Some(leading);
        self
    }

    pub fn status(mut self, status: El) -> Self {
        self.status = Some(status);
        self
    }

    pub fn action(mut self, action: El) -> Self {
        self.actions.push(action);
        self
    }

    pub fn actions(mut self, actions: impl IntoIterator<Item = El>) -> Self {
        self.actions.extend(actions);
        self
    }

    pub fn sticky(mut self, sticky: bool) -> Self {
        self.sticky = sticky;
        self
    }

    pub fn build(self) -> El {
        let glass_live = header_glass_live(&self.key);
        let compact = match self.scrolled {
            Some(on) => {
                glass_live.snap(if on { 1.0 } else { 0.0 });
                on
            }
            None => {
                rune::memo::window_layout_with(&header_anchor_key(&self.key), |r| r[1] < TOP_BAR_H)
                    .unwrap_or(false)
            }
        };
        let size = if compact {
            type_page_title_compact()
        } else {
            type_page_title()
        };
        let mut title = text(self.title).font(size).color(FG).truncate();
        if let Some(k) = self.title_key {
            title = title.key(k);
        }
        let title = row()
            .key(format!(
                "{}-title-{}",
                self.key,
                if compact { "compact" } else { "full" }
            ))
            .min_w(0.0)
            .gap(LABEL_VALUE_GAP)
            .center_y()
            .transition(
                rune::Transition::opacity().springs(rune::SpringPair::new(MOTION_IN, MOTION_OUT)),
            )
            .child(title.shrink())
            .children(self.count.map(|count| {
                text(count)
                    .font(rune::TextStyle {
                        weight: 500.0,
                        ..size
                    })
                    .color(fg_tertiary())
            }));
        let glass = material(
            el().key(format!("{}-glass", self.key))
                .pin(Some(-PAGE_X), Some(-TOP_BAR_H), Some(-PAGE_X), Some(0.0))
                .inert()
                .a11y_hidden(),
            Material::Header,
            Ground::Art,
        )
        .child(
            el().pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(1.0)
                .fill(hairline()),
        )
        .live_opacity(glass_live.smooth(MOTION_IN));
        let left = row()
            .grow(1.0)
            .min_w(0.0)
            .gap(12.0)
            .center_y()
            .children(self.leading)
            .child(title.shrink())
            .children(self.status);
        let mut header = row()
            .key(self.key)
            .w_full()
            .h(HEADER_ROW_H)
            .gap(16.0)
            .justify_between()
            .center_y()
            .motion(MOTION_IN);
        if self.sticky {
            header = header.sticky_top(TOP_BAR_H);
        }
        if self.sticky || self.scrolled == Some(true) {
            header = header.child(glass);
        }
        header.child(left).children(
            (!self.actions.is_empty())
                .then(|| row().gap(CONTROL_GAP).center_y().children(self.actions)),
        )
    }
}

pub struct PageFrame {
    key: Option<String>,
    title: String,
    title_key: Option<String>,
    count: Option<String>,
    leading: Option<El>,
    status: Option<El>,
    actions: Vec<El>,
    max_w: Option<f32>,
    gap: f32,
    scrollable: bool,
    children: Vec<El>,
}

impl PageFrame {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            key: None,
            title: title.into(),
            title_key: None,
            count: None,
            leading: None,
            status: None,
            actions: Vec::new(),
            max_w: None,
            gap: 34.0,
            scrollable: true,
            children: Vec::new(),
        }
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn title_key(mut self, key: impl Into<String>) -> Self {
        self.title_key = Some(key.into());
        self
    }

    pub fn count(mut self, count: Option<String>) -> Self {
        self.count = count;
        self
    }

    pub fn leading(mut self, leading: El) -> Self {
        self.leading = Some(leading);
        self
    }

    pub fn status(mut self, status: El) -> Self {
        self.status = Some(status);
        self
    }

    pub fn action(mut self, action: El) -> Self {
        self.actions.push(action);
        self
    }

    pub fn actions(mut self, actions: impl IntoIterator<Item = El>) -> Self {
        self.actions.extend(actions);
        self
    }

    pub fn max_w(mut self, width: f32) -> Self {
        self.max_w = Some(width);
        self
    }

    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    pub fn scrollable(mut self, scrollable: bool) -> Self {
        self.scrollable = scrollable;
        self
    }

    pub fn child(mut self, child: El) -> Self {
        self.children.push(child);
        self
    }

    pub fn children(mut self, children: impl IntoIterator<Item = El>) -> Self {
        self.children.extend(children);
        self
    }

    pub fn build(self) -> El {
        let header_key = format!(
            "{}-header",
            self.key.clone().unwrap_or_else(|| self.title.clone())
        );
        let mut header = PageHeader::new(header_key.clone(), self.title)
            .sticky(self.scrollable)
            .count(self.count)
            .actions(self.actions);
        if let Some(k) = self.title_key {
            header = header.title_key(k);
        }
        if let Some(l) = self.leading {
            header = header.leading(l);
        }
        if let Some(s) = self.status {
            header = header.status(s);
        }
        let mut inner = col()
            .w_full()
            .gap(self.gap)
            .child(header_anchor(&header_key).mb(-self.gap))
            .child(header.build())
            .children(self.children);
        if let Some(mw) = self.max_w {
            inner = inner.max_w(mw);
        }
        if !self.scrollable {
            inner = inner.grow(1.0).min_h(0.0);
        }
        let content = col()
            .w_full()
            .pt(PAGE_TOP - (HEADER_ROW_H - scaled(38.0)) * 0.5)
            .px(PAGE_X)
            .pb(PAGE_BOTTOM)
            .child(inner);
        let mut root = col().w_full().h_full().min_h(0.0).fill(BG);
        if let Some(k) = self.key {
            root = root.key(k);
        }
        if self.scrollable {
            root.scroll(ScrollSpec {
                stick_bottom: false,
            })
            .on_scroll_offset(header_scroll_tracker(&header_key))
            .child(content)
            .exo_page_scroll_bar()
        } else {
            root.child(content.grow(1.0).min_h(0.0))
        }
    }
}

pub fn page_frame(title: impl Into<String>) -> PageFrame {
    PageFrame::new(title)
}

pub fn page_title(title: impl Into<String>, subtitle: Option<&str>, action: Option<El>) -> El {
    let mut left = col().grow(1.0).min_w(0.0).gap(6.0).child(
        text(title.into())
            .font(type_page_title())
            .color(FG)
            .w_full()
            .truncate(),
    );
    if let Some(sub) = subtitle
        && !sub.is_empty()
    {
        left = left.child(
            text(sub)
                .font(type_control())
                .color(fg_secondary())
                .w_full()
                .wrap(),
        );
    }
    row()
        .w_full()
        .gap(16.0)
        .justify_between()
        .center_y()
        .child(left)
        .children(action)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Warn,
    Bad,
    Neutral,
}

impl Tone {
    pub fn color(self) -> Color {
        match self {
            Self::Good => good(),
            Self::Warn => warn(),
            Self::Bad => bad(),
            Self::Neutral => fg_tertiary(),
        }
    }
}

pub fn status_dot(tone: Tone, size: f32, ring: Option<(f32, Color)>) -> El {
    status_dot_color(tone.color(), size, ring)
}

pub fn status_dot_color(color: Color, size: f32, ring: Option<(f32, Color)>) -> El {
    let mut dot = el().size(size, size).radius(RADIUS_PILL).fill(color);
    if let Some((ring_w, ring_color)) = ring
        && ring_w > 0.0
    {
        dot = dot.outline(ring_w, 0.0, ring_color);
    }
    dot
}

pub fn status_text(label: String, tone: Tone) -> El {
    if tone == Tone::Neutral {
        return text(label).font(type_control()).color(fg_tertiary());
    }
    row()
        .gap(9.0)
        .center_y()
        .child(status_dot(tone, 7.0, None))
        .child(
            text(label)
                .font(rune::TextStyle {
                    weight: 400.0,
                    ..type_control()
                })
                .color(fg_secondary()),
        )
}

pub fn status_line(label: impl Into<String>, tone: Tone) -> El {
    text(label.into())
        .font(crate::tokens::type_detail())
        .color(match tone {
            Tone::Neutral | Tone::Good => fg_tertiary(),
            other => other.color(),
        })
}

pub struct Metric {
    key: Option<String>,
    label: String,
    value: String,
    unit: Option<String>,
    detail: Option<String>,
}

impl Metric {
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: None,
            label: label.into(),
            value: value.into(),
            unit: None,
            detail: None,
        }
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = Some(unit.into());
        self
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn build(self) -> El {
        let mut m = col().min_w(0.0);
        if let Some(k) = self.key {
            m = m.key(k);
        }
        m.child(text(self.label).font(type_label()).color(fg_secondary()))
            .child(
                row()
                    .mt(LABEL_VALUE_GAP)
                    .gap(3.0)
                    .items_end()
                    .child(text(self.value).font(type_metric()).color(FG))
                    .children(self.unit.map(|u| {
                        text(u)
                            .font(type_metric_unit())
                            .color(fg_secondary())
                            .pb(2.0)
                    })),
            )
            .children(self.detail.map(|d| {
                text(d)
                    .font(crate::tokens::type_detail())
                    .color(fg_tertiary())
                    .mt(8.0)
                    .truncate()
            }))
    }
}

pub fn metric_row(metrics: Vec<El>) -> El {
    let mut r = row().w_full().items_stretch();
    for (i, m) in metrics.into_iter().enumerate() {
        if i > 0 {
            r = r.child(el().w(1.0).fill(hairline_strong()).a11y_hidden());
        }
        r = r.child(
            el().grow(1.0)
                .min_w(0.0)
                .pl(if i == 0 { 0.0 } else { 22.0 })
                .pr(22.0)
                .py(2.0)
                .child(m),
        );
    }
    r
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmptyTone {
    Neutral,
    Error,
}

pub fn empty_state(
    title: impl Into<String>,
    body: Option<&str>,
    detail: Option<&str>,
    tone: EmptyTone,
    actions: Vec<El>,
) -> El {
    let mut c = col().w_full().px(PAGE_X).py(48.0).gap(10.0).center().child(
        text(title.into())
            .font(type_title())
            .color(FG)
            .align(Align::Center)
            .w_full()
            .max_w(scaled(460.0))
            .wrap(),
    );
    if let Some(b) = body
        && !b.is_empty()
    {
        c = c.child(
            text(b)
                .font(type_body())
                .color(fg_secondary())
                .align(Align::Center)
                .w_full()
                .max_w(scaled(460.0))
                .wrap(),
        );
    }
    if let Some(d) = detail
        && !d.is_empty()
    {
        c = c.child(
            text(d)
                .font(crate::tokens::type_detail())
                .color(match tone {
                    EmptyTone::Neutral => fg_tertiary(),
                    EmptyTone::Error => bad(),
                })
                .align(Align::Center)
                .w_full()
                .max_w(scaled(460.0))
                .wrap(),
        );
    }
    if !actions.is_empty() {
        c = c.child(
            row()
                .gap(CONTROL_GAP)
                .center()
                .flex_wrap()
                .mt(10.0)
                .children(actions),
        );
    }
    c
}

pub type ModalCloseCb<S> = Rc<dyn Fn(&mut S, &mut Tx)>;

pub struct ModalHost<S: 'static> {
    key: String,
    label: Option<String>,
    title: Option<String>,
    max_w: f32,
    max_h: Option<f32>,
    material: Material,
    ground: Ground,
    radius: Option<f32>,
    click_outside: bool,
    extra_live: Vec<String>,
    return_focus: Option<String>,
    header: Option<El>,
    footer: Option<El>,
    pad_x: f32,
    pad_y: f32,
    gap: f32,
    children: Vec<El>,
    close: ModalCloseCb<S>,
}

impl<S: 'static> ModalHost<S> {
    pub fn new(key: impl Into<String>, close: impl Fn(&mut S) + 'static) -> Self {
        Self::new_tx(key, move |s: &mut S, _| close(s))
    }

    pub fn new_tx(key: impl Into<String>, close: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        Self {
            key: key.into(),
            label: None,
            title: None,
            max_w: scaled(520.0),
            max_h: None,
            material: Material::Raised,
            ground: Ground::Void,
            radius: None,
            click_outside: true,
            extra_live: Vec::new(),
            return_focus: None,
            header: None,
            footer: None,
            pad_x: 22.0,
            pad_y: 18.0,
            gap: 12.0,
            children: Vec::new(),
            close: Rc::new(close),
        }
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn width(mut self, max_w: f32) -> Self {
        self.max_w = max_w;
        self
    }

    pub fn max_h(mut self, max_h: f32) -> Self {
        self.max_h = Some(max_h);
        self
    }

    pub fn material(mut self, material: Material) -> Self {
        self.material = material;
        self
    }

    pub fn ground(mut self, ground: Ground) -> Self {
        self.ground = ground;
        self
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }

    pub fn click_outside(mut self, enabled: bool) -> Self {
        self.click_outside = enabled;
        self
    }

    pub fn live<K: Into<String>>(mut self, keys: impl IntoIterator<Item = K>) -> Self {
        self.extra_live.extend(keys.into_iter().map(Into::into));
        self
    }

    pub fn return_focus(mut self, key: impl Into<String>) -> Self {
        self.return_focus = Some(key.into());
        self
    }

    pub fn header(mut self, header: El) -> Self {
        self.header = Some(header);
        self
    }

    pub fn footer(mut self, footer: El) -> Self {
        self.footer = Some(footer);
        self
    }

    pub fn body_padding(mut self, pad_x: f32, pad_y: f32) -> Self {
        self.pad_x = pad_x;
        self.pad_y = pad_y;
        self
    }

    pub fn body_gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    pub fn child(mut self, child: El) -> Self {
        self.children.push(child);
        self
    }

    pub fn children(mut self, children: impl IntoIterator<Item = El>) -> Self {
        self.children.extend(children);
        self
    }

    pub fn build(self) -> El {
        let radius = self.radius.unwrap_or(self.material.radius());
        let aria_label = self
            .label
            .or_else(|| self.title.clone())
            .unwrap_or_else(|| self.key.clone());
        let ground = if self.material.floats() {
            Ground::Glass
        } else {
            Ground::Raised
        };
        let header = match self.header {
            Some(h) => Some(h),
            None => self.title.map(|t| {
                let on_close = Rc::clone(&self.close);
                row()
                    .w_full()
                    .pl(self.pad_x)
                    .pr(14.0)
                    .pt(16.0)
                    .gap(12.0)
                    .center_y()
                    .justify_between()
                    .child(
                        text(t)
                            .font(type_dialog_title())
                            .color(FG)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(
                        IconBtn::new(
                            BtnKind::Plain,
                            format!("{}-close", self.key),
                            "Close dialog",
                            icon_close(16.0, fg_secondary()),
                        )
                        .ground(ground)
                        .compact()
                        .on_press_tx(move |s: &mut S, tx| on_close(s, tx)),
                    )
            }),
        };
        let scroll_body = col()
            .key(format!("{}-scroll", self.key))
            .w_full()
            .shrink()
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .scroll_fade(page_scroll_fade())
            .child(
                col()
                    .w_full()
                    .px(self.pad_x)
                    .py(self.pad_y)
                    .gap(self.gap)
                    .children(self.children),
            )
            .exo_scroll_bar();
        let mut live_keys: Vec<String> = Vec::with_capacity(1 + self.extra_live.len());
        live_keys.push("top-bar".into());
        live_keys.extend(self.extra_live);
        let dismiss = Rc::clone(&self.close);
        let mut card = col()
            .key(self.key.clone())
            .role("dialog")
            .label(aria_label)
            .w_full()
            .max_w(self.max_w)
            .shrink()
            .min_h(0.0)
            .hit()
            .cursor(Cursor::Default)
            .motion(MOTION_IN)
            .transition(modal_card_transition())
            .modal_tx(self.click_outside, move |s: &mut S, tx| dismiss(s, tx))
            .modal_live(live_keys)
            .modal_scrim(scrim_fill());
        if let Some(mh) = self.max_h {
            card = card.max_h(mh);
        }
        if let Some(rf) = self.return_focus {
            card = card.focus_return(rf);
        }
        card = material(
            card,
            self.material.shaped(Shape::Radius(radius)),
            self.ground,
        );
        if let Some(h) = header {
            card = card.child(h);
        }
        card = card.child(scroll_body);
        if let Some(f) = self.footer {
            card = card.child(f);
        }
        col()
            .key(format!("{}-host", self.key))
            .pin(Some(0.0), Some(TOP_BAR_H), Some(0.0), Some(0.0))
            .padding(PAGE_X * 0.6)
            .center()
            .transition(modal_scrim_transition())
            .child(card)
    }
}

pub fn modal_host<S: 'static>(
    key: impl Into<String>,
    close: impl Fn(&mut S) + 'static,
) -> ModalHost<S> {
    ModalHost::new(key, close)
}

pub fn modal_host_tx<S: 'static>(
    key: impl Into<String>,
    close: impl Fn(&mut S, &mut Tx) + 'static,
) -> ModalHost<S> {
    ModalHost::new_tx(key, close)
}

pub fn dialog_footer(buttons: Vec<El>) -> El {
    row()
        .w_full()
        .px(20.0)
        .pt(4.0)
        .pb(16.0)
        .gap(CONTROL_GAP)
        .justify_end()
        .center_y()
        .children(buttons)
}

pub struct ConfirmDialog<S: 'static> {
    key: String,
    title: String,
    body: Option<String>,
    cancel: String,
    action: String,
    destructive: bool,
    ground: Ground,
    on_cancel: ModalCloseCb<S>,
    on_confirm: ModalCloseCb<S>,
}

impl<S: 'static> ConfirmDialog<S> {
    pub fn new(
        key: impl Into<String>,
        title: impl Into<String>,
        action: impl Into<String>,
        on_cancel: impl Fn(&mut S, &mut Tx) + 'static,
        on_confirm: impl Fn(&mut S, &mut Tx) + 'static,
    ) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            body: None,
            cancel: "Cancel".into(),
            action: action.into(),
            destructive: false,
            ground: Ground::Void,
            on_cancel: Rc::new(on_cancel),
            on_confirm: Rc::new(on_confirm),
        }
    }

    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = Some(body.into());
        self
    }

    pub fn cancel_label(mut self, label: impl Into<String>) -> Self {
        self.cancel = label.into();
        self
    }

    pub fn destructive(mut self, on: bool) -> Self {
        self.destructive = on;
        self
    }

    pub fn ground(mut self, ground: Ground) -> Self {
        self.ground = ground;
        self
    }

    pub fn build(self) -> El {
        let key = self.key.clone();
        let dismiss = Rc::clone(&self.on_cancel);
        let card = self
            .card()
            .transition(modal_card_transition())
            .modal_tx(true, move |s: &mut S, tx| dismiss(s, tx))
            .modal_live(["top-bar"])
            .modal_scrim(scrim_fill());
        col()
            .key(format!("{key}-host"))
            .pin(Some(0.0), Some(TOP_BAR_H), Some(0.0), Some(0.0))
            .padding(PAGE_X)
            .center()
            .transition(modal_scrim_transition())
            .child(card)
    }

    pub fn card(self) -> El {
        let cancel = Rc::clone(&self.on_cancel);
        let confirm = Rc::clone(&self.on_confirm);
        let action_btn = if self.destructive {
            Btn::destructive(format!("{}-confirm", self.key), self.action).ground(Ground::Glass)
        } else {
            Btn::primary(format!("{}-confirm", self.key), self.action)
        };
        let mut content = col().w_full().pl(22.0).pr(20.0).pt(20.0).child(
            text(self.title.clone())
                .font(type_dialog_title())
                .color(FG)
                .w_full()
                .wrap(),
        );
        if let Some(b) = self.body {
            content = content.child(
                text(b)
                    .font(
                        rune::TextStyle {
                            size: scaled(13.0),
                            ..type_body()
                        }
                        .lh(scaled(13.0) * 1.45),
                    )
                    .color(fg_secondary())
                    .w_full()
                    .wrap()
                    .mt(7.0),
            );
        }
        material(
            col()
                .key(self.key.clone())
                .role("alertdialog")
                .label(self.title)
                .w_full()
                .max_w(DIALOG_MAX_W)
                .hit()
                .cursor(Cursor::Default),
            Material::Dialog,
            self.ground,
        )
        .child(content)
        .child(
            row()
                .w_full()
                .px(20.0)
                .pt(18.0)
                .pb(16.0)
                .gap(CONTROL_GAP)
                .justify_end()
                .center_y()
                .child(
                    Btn::quiet(format!("{}-cancel", self.key), self.cancel)
                        .ground(Ground::Glass)
                        .on_press_tx(move |s: &mut S, tx| cancel(s, tx)),
                )
                .child(action_btn.on_press_tx(move |s: &mut S, tx| confirm(s, tx))),
        )
    }
}

pub struct PendingBar<S: 'static> {
    key: String,
    label: String,
    on_discard: ModalCloseCb<S>,
    on_apply: ModalCloseCb<S>,
    busy: bool,
}

impl<S: 'static> PendingBar<S> {
    pub fn new(
        key: impl Into<String>,
        label: impl Into<String>,
        on_discard: impl Fn(&mut S, &mut Tx) + 'static,
        on_apply: impl Fn(&mut S, &mut Tx) + 'static,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            on_discard: Rc::new(on_discard),
            on_apply: Rc::new(on_apply),
            busy: false,
        }
    }

    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    pub fn build(self) -> El {
        let key = self.key.clone();
        row()
            .key(format!("{key}-dock"))
            .pin(Some(0.0), None, Some(0.0), Some(24.0))
            .justify_center()
            .child(self.bar())
    }

    pub fn bar(self) -> El {
        let discard = Rc::clone(&self.on_discard);
        let apply = Rc::clone(&self.on_apply);
        material(
            row()
                .key(self.key.clone())
                .role("region")
                .label(self.label.clone())
                .h(PENDING_BAR_H)
                .pl(20.0)
                .pr(9.0)
                .gap(CONTROL_GAP)
                .center_y()
                .transition(crate::components::popover_transition_for(
                    rune::Side::Top,
                    Align::Center,
                )),
            Material::Smoke,
            Ground::Void,
        )
        .child(
            row()
                .mr(14.0)
                .gap(8.0)
                .center_y()
                .child(el().size(6.0, 6.0).radius(RADIUS_PILL).fill(FG))
                .child(text(self.label).font(type_control()).color(FG)),
        )
        .child(
            Btn::quiet(format!("{}-discard", self.key), "Discard")
                .ground(Ground::Glass)
                .disabled(self.busy)
                .on_press_tx(move |s: &mut S, tx| discard(s, tx)),
        )
        .child(
            Btn::primary(format!("{}-apply", self.key), "Apply")
                .busy(self.busy)
                .on_press_tx(move |s: &mut S, tx| apply(s, tx)),
        )
    }
}

pub struct Toast {
    key: String,
    title: String,
    detail: Option<String>,
    icon: Option<El>,
    action: Option<El>,
}

impl Toast {
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            detail: None,
            icon: None,
            action: None,
        }
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn icon(mut self, icon: El) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn action(mut self, action: El) -> Self {
        self.action = Some(action);
        self
    }

    pub fn build(self) -> El {
        let mut words = row().grow(1.0).min_w(0.0).gap(0.0).center_y().child(
            text(self.title.clone())
                .font(type_control())
                .color(FG)
                .truncate(),
        );
        if let Some(d) = self.detail {
            words = words.child(
                text(format!(" · {d}"))
                    .font(rune::TextStyle {
                        weight: 500.0,
                        ..type_control()
                    })
                    .color(fg_tertiary())
                    .truncate(),
            );
        }
        material(
            row()
                .key(self.key)
                .role("status")
                .label(self.title)
                .min_h(TOAST_H)
                .pl(14.0)
                .pr(if self.action.is_some() { 8.0 } else { 16.0 })
                .gap(11.0)
                .center_y(),
            Material::Smoke,
            Ground::Void,
        )
        .children(self.icon)
        .child(words)
        .children(self.action)
    }
}

pub fn toast_stack(toasts: Vec<El>) -> El {
    col().gap(CONTROL_GAP).items_end().children(toasts)
}

pub fn toast_action(key: impl Into<String>, label: impl Into<String>, destructive: bool) -> Btn {
    let b = if destructive {
        Btn::destructive(key, label)
    } else {
        Btn::quiet(key, label)
    };
    b.compact().ground(Ground::Glass)
}

pub fn popover_surface(key: impl Into<String>, title: Option<&str>, rows: Vec<El>) -> El {
    let mut body = col().w_full();
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            body = body.child(divider());
        }
        body = body.child(r);
    }
    material(
        col()
            .key(key)
            .role("dialog")
            .pt(if title.is_some() { 12.0 } else { 8.0 })
            .px(14.0)
            .pb(8.0)
            .hit()
            .cursor(Cursor::Default),
        Material::Smoke,
        Ground::Void,
    )
    .children(title.map(|t| {
        text(t.to_string())
            .font(rune::TextStyle {
                weight: 600.0,
                ..type_label()
            })
            .color(fg_tertiary())
            .pb(6.0)
    }))
    .child(body)
}

pub fn popover_row(
    label: impl Into<String>,
    value: impl Into<String>,
    aside: Option<String>,
) -> El {
    row()
        .w_full()
        .min_h(42.0)
        .gap(8.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(label.into()).font(type_label()).color(fg_tertiary()))
                .child(
                    text(value.into())
                        .font(rune::TextStyle {
                            weight: 600.0,
                            ..type_control()
                        })
                        .color(FG)
                        .truncate(),
                ),
        )
        .children(aside.map(|a| {
            text(a)
                .font(crate::tokens::type_detail())
                .color(fg_tertiary())
        }))
}

pub fn panel(key: impl Into<String>, title: Option<&str>, ground: Ground) -> El {
    material(
        col()
            .key(key)
            .min_w(0.0)
            .pt(PANEL_PAD_TOP)
            .px(PANEL_PAD_X)
            .pb(PANEL_PAD_BOTTOM),
        Material::Panel,
        ground,
    )
    .children(title.map(|t| {
        text(t.to_string())
            .font(type_panel_title())
            .color(FG)
            .role("heading")
            .pb(SECTION_HEAD_TO_ROWS)
    }))
}

pub fn panel_row_ground(ground: Ground) -> Ground {
    if ground.is_art() {
        Ground::Glass
    } else {
        Ground::Raised
    }
}

pub fn columns(left: El, right: El) -> El {
    row()
        .w_full()
        .gap(COLUMN_GAP)
        .items_start()
        .child(left.grow(1.25).min_w(0.0))
        .child(right.grow(1.0).min_w(0.0))
}
