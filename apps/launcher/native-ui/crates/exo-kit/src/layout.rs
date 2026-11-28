use crate::button::IconBtn;
use crate::components::{amoled_card, modal_card_transition, modal_scrim_transition};
use crate::glass::{ExoGlass, apply_glass};
use crate::icons::{icon_close, icon_search};
use crate::tokens::{
    BG, BTN_H, CARD_GAP, CARD_PAD_X, CARD_PAD_Y, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH,
    MODAL_DEFAULT_MAX_W, PAGE_BOTTOM, PAGE_GAP, PAGE_GUTTER, PAGE_SCROLL_FADE_BOTTOM,
    PAGE_SCROLL_FADE_TOP, PAGE_TITLE_GAP, PAGE_TOP, RADIUS_PANEL, RADIUS_PILL, RADIUS_SHEET,
    RADIUS_SMALL, ROW_CONTROL_GAP, ROW_GAP, ROW_INNER_MIN_H, ROW_PAD_X, ROW_PAD_Y, SEARCH_FIELD_H,
    SECTION_HEAD_MIN_H, SPRING_BASE, TITLEBAR_HEIGHT, bad, card_border, fg_faint, fg_muted,
    focus_ring_color, glass_rim_bottom, glass_rim_top, glass_still_control_fill, hairline,
    hover_fill, scaled, scrim_fill, type_body, type_control, type_page, type_section, type_small,
    type_title,
};
use rune::{
    Align, Color, Cursor, El, ScrollFade, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input,
};
use std::rc::Rc;

const SLIDER_VALUE_W: f32 = 52.0;
const FIELD_MIN_H: f32 = SEARCH_FIELD_H;

pub fn divider() -> El {
    el().w_full().h(1.0).fill(hairline())
}

pub fn section_head(title: impl Into<String>, action: Option<El>) -> El {
    row()
        .w_full()
        .min_h(SECTION_HEAD_MIN_H)
        .gap(12.0)
        .center_y()
        .justify_between()
        .child(
            text(title.into())
                .font(type_section())
                .color(FG)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
        .children(action)
}

pub fn section_head_keyed(
    key: impl Into<String>,
    title: impl Into<String>,
    action: Option<El>,
) -> El {
    row()
        .w_full()
        .min_h(SECTION_HEAD_MIN_H)
        .gap(12.0)
        .center_y()
        .justify_between()
        .child(
            text(title.into())
                .key(key)
                .font(type_section())
                .color(FG)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
        .children(action)
}

pub fn page_card(title: Option<&str>, action: Option<El>) -> El {
    let mut card = amoled_card(RADIUS_PANEL)
        .w_full()
        .px(CARD_PAD_X)
        .py(CARD_PAD_Y)
        .gap(CARD_GAP);
    if let Some(heading) = title {
        card = card.child(section_head(heading, action));
    } else if let Some(act) = action {
        card = card.child(row().w_full().justify_end().center_y().child(act));
    }
    card
}

pub fn list_card(title: Option<&str>, action: Option<El>, rows: Vec<El>) -> El {
    let mut card = amoled_card(RADIUS_PANEL)
        .w_full()
        .clip_rounded(RADIUS_PANEL);
    let has_head = title.is_some() || action.is_some();
    if let Some(heading) = title {
        card = card.child(
            el().w_full()
                .px(CARD_PAD_X)
                .pt(CARD_PAD_Y)
                .pb(CARD_GAP)
                .child(section_head(heading, action)),
        );
    } else if let Some(act) = action {
        card = card.child(
            row()
                .w_full()
                .px(CARD_PAD_X)
                .pt(CARD_PAD_Y)
                .pb(CARD_GAP)
                .justify_end()
                .center_y()
                .child(act),
        );
    }
    if has_head && !rows.is_empty() {
        card = card.child(divider());
    }
    for (idx, r) in rows.into_iter().enumerate() {
        if idx > 0 {
            card = card.child(divider());
        }
        card = card.child(r);
    }
    card
}

pub fn card_of(rows: Vec<El>) -> El {
    list_card(None, None, rows)
}

pub fn card_note(words: impl Into<String>, ink: Color) -> El {
    el().w_full().px(ROW_PAD_X).py(ROW_PAD_Y).child(
        text(words.into())
            .font(type_small())
            .color(ink)
            .w_full()
            .wrap(),
    )
}

pub fn card_block(child: El) -> El {
    el().w_full().px(ROW_PAD_X).py(ROW_PAD_Y).child(child)
}

pub fn row_extra(child: El) -> El {
    col()
        .w_full()
        .px(ROW_PAD_X)
        .pb(ROW_PAD_Y + 4.0)
        .gap(10.0)
        .child(child)
}

pub fn text_field(input: El) -> El {
    row()
        .role("textbox")
        .w_full()
        .min_h(FIELD_MIN_H)
        .px(12.0)
        .center_y()
        .cursor(Cursor::Text)
        .radius(RADIUS_SMALL)
        .fill(glass_still_control_fill())
        .border_gradient(1.0, glass_rim_top(), glass_rim_bottom())
        .focus_visible_within_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .child(input.grow(1.0).color(FG))
}

pub struct SearchField<'a> {
    key: String,
    clear_key: Option<String>,
    edit: &'a TextEdit,
    label: String,
    placeholder: Option<String>,
    clear_label: String,
    width: Option<f32>,
    glass: bool,
}

impl<'a> SearchField<'a> {
    pub fn new(key: impl Into<String>, edit: &'a TextEdit, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            clear_key: None,
            edit,
            label: label.into(),
            placeholder: None,
            clear_label: "Clear search".into(),
            width: None,
            glass: false,
        }
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    pub fn clear_key(mut self, key: impl Into<String>) -> Self {
        self.clear_key = Some(key.into());
        self
    }

    pub fn clear_label(mut self, label: impl Into<String>) -> Self {
        self.clear_label = label.into();
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn glass(mut self, glass: bool) -> Self {
        self.glass = glass;
        self
    }

    fn assemble(self, input: El, clear_btn: Option<El>) -> El {
        let icon_ink = if self.glass {
            FG.alpha(0.82)
        } else {
            fg_muted()
        };
        let has_clear = clear_btn.is_some();
        let mut bar = row()
            .role("textbox")
            .h(SEARCH_FIELD_H)
            .pl(12.0)
            .pr(if has_clear { 4.0 } else { 12.0 })
            .gap(8.0)
            .center_y()
            .hit()
            .cursor(Cursor::Text)
            .radius(RADIUS_PILL)
            .focus_visible_within_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color());
        bar = match self.width {
            Some(w) => bar.w(w),
            None => bar.w_full(),
        };
        bar = if self.glass {
            apply_glass(bar, ExoGlass::Control)
        } else {
            bar.fill(glass_still_control_fill())
                .border(1.0, card_border())
        };
        bar = bar.child(icon_search(14.0, icon_ink)).child(input);
        if let Some(btn) = clear_btn {
            bar = bar.child(btn);
        }
        bar
    }

    fn base_input(&self) -> El {
        let placeholder = self
            .placeholder
            .clone()
            .unwrap_or_else(|| self.label.clone());
        let ph_ink = if self.glass {
            FG.alpha(0.75)
        } else {
            fg_muted()
        };
        text_input(self.edit, type_body())
            .key(self.key.clone())
            .label(self.label.clone())
            .grow(1.0)
            .min_w(0.0)
            .single_line()
            .color(FG)
            .placeholder(placeholder, ph_ink)
    }

    fn clear_button_empty(&self) -> Option<El> {
        (!self.edit.text.trim().is_empty()).then(|| {
            let ck = self
                .clear_key
                .clone()
                .unwrap_or_else(|| format!("{}-clear", self.key));
            let ink = if self.glass {
                FG.alpha(0.82)
            } else {
                fg_muted()
            };
            IconBtn::quiet(ck, self.clear_label.clone(), icon_close(12.0, ink))
                .compact()
                .build()
        })
    }

    fn clear_button_with<S: 'static, C>(&self, on_clear: C) -> Option<El>
    where
        C: Fn(&mut S) + 'static,
    {
        (!self.edit.text.trim().is_empty()).then(|| {
            let ck = self
                .clear_key
                .clone()
                .unwrap_or_else(|| format!("{}-clear", self.key));
            let ink = if self.glass {
                FG.alpha(0.82)
            } else {
                fg_muted()
            };
            IconBtn::quiet(ck, self.clear_label.clone(), icon_close(12.0, ink))
                .compact()
                .on_press(on_clear)
        })
    }

    pub fn on_submit<S: 'static>(self, f: impl Fn(&mut S) + 'static) -> SearchFieldSubmit<'a, S> {
        self.on_submit_tx(move |s: &mut S, _| f(s))
    }

    pub fn on_submit_tx<S: 'static>(
        self,
        f: impl Fn(&mut S, &mut Tx) + 'static,
    ) -> SearchFieldSubmit<'a, S> {
        SearchFieldSubmit {
            field: self,
            on_submit: Rc::new(f),
        }
    }

    pub fn build(self) -> El {
        let input = self.base_input();
        let clear = self.clear_button_empty();
        self.assemble(input, clear)
    }

    pub fn on_edit<S: 'static, F>(self, access: F) -> El
    where
        F: for<'b> Fn(&'b mut S) -> &'b mut TextEdit + Copy + 'static,
    {
        self.on_edit_with_clear(access, move |s: &mut S| {
            let e = access(s);
            e.text.clear();
            e.sync_invariants();
        })
    }

    pub fn on_edit_with_clear<S: 'static, F, C>(self, access: F, on_clear: C) -> El
    where
        F: for<'b> Fn(&'b mut S) -> &'b mut TextEdit + Copy + 'static,
        C: Fn(&mut S) + 'static,
    {
        let input = self.base_input().on_edit(access);
        let clear = self.clear_button_with(on_clear);
        self.assemble(input, clear)
    }
}

pub type SearchSubmitCb<S> = Rc<dyn Fn(&mut S, &mut Tx)>;

pub struct SearchFieldSubmit<'a, S: 'static> {
    field: SearchField<'a>,
    on_submit: SearchSubmitCb<S>,
}

impl<'a, S: 'static> SearchFieldSubmit<'a, S> {
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.field = self.field.placeholder(placeholder);
        self
    }

    pub fn clear_key(mut self, key: impl Into<String>) -> Self {
        self.field = self.field.clear_key(key);
        self
    }

    pub fn clear_label(mut self, label: impl Into<String>) -> Self {
        self.field = self.field.clear_label(label);
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.field = self.field.width(width);
        self
    }

    pub fn glass(mut self, glass: bool) -> Self {
        self.field = self.field.glass(glass);
        self
    }

    pub fn build(self) -> El {
        let submit = self.on_submit;
        let input = self
            .field
            .base_input()
            .on_submit(move |s: &mut S, tx| submit(s, tx));
        let clear = self.field.clear_button_empty();
        self.field.assemble(input, clear)
    }

    pub fn on_edit<F>(self, access: F) -> El
    where
        F: for<'b> Fn(&'b mut S) -> &'b mut TextEdit + Copy + 'static,
    {
        self.on_edit_with_clear(access, move |s: &mut S| {
            let e = access(s);
            e.text.clear();
            e.sync_invariants();
        })
    }

    pub fn on_edit_with_clear<F, C>(self, access: F, on_clear: C) -> El
    where
        F: for<'b> Fn(&'b mut S) -> &'b mut TextEdit + Copy + 'static,
        C: Fn(&mut S) + 'static,
    {
        let submit = self.on_submit;
        let input = self
            .field
            .base_input()
            .on_edit(access)
            .on_submit(move |s: &mut S, tx| submit(s, tx));
        let clear = self.field.clear_button_with(on_clear);
        self.field.assemble(input, clear)
    }
}

pub fn search_field<'a>(
    key: impl Into<String>,
    edit: &'a TextEdit,
    label: impl Into<String>,
) -> SearchField<'a> {
    SearchField::new(key, edit, label)
}

pub struct ListRow {
    label: String,
    detail: Option<String>,
    error: Option<String>,
    highlight: bool,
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
            highlight: false,
            key: None,
            icon: None,
            control: None,
        }
    }

    pub fn detail(mut self, detail: Option<impl Into<String>>) -> Self {
        self.detail = detail.map(Into::into).filter(|s| !s.is_empty());
        self
    }

    pub fn error(mut self, error: Option<impl Into<String>>) -> Self {
        self.error = error.map(Into::into).filter(|s| !s.is_empty());
        self
    }

    pub fn highlight(mut self, on: bool) -> Self {
        self.highlight = on;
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
        let mut left = col().grow(1.0).min_w(0.0).gap(2.0).child(
            text(self.label.clone())
                .key(label_key)
                .font(type_control())
                .color(FG)
                .w_full()
                .wrap(),
        );
        if let Some(ref sub) = self.detail {
            left = left.child(
                text(sub.clone())
                    .key(sub_key)
                    .font(type_small())
                    .color(fg_muted())
                    .w_full()
                    .wrap(),
            );
        }
        if let Some(ref err) = self.error {
            left = left.child(
                text(err.clone())
                    .font(type_small())
                    .color(bad())
                    .w_full()
                    .wrap(),
            );
        }
        left
    }

    fn wrap(&self) -> El {
        let mut wrap = col().w_full().px(ROW_PAD_X).py(ROW_PAD_Y);
        if let Some(ref k) = self.key {
            wrap = wrap.key(k.clone());
        }
        if self.highlight {
            wrap = wrap.fill(hover_fill());
        }
        wrap
    }

    pub fn build(mut self) -> El {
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
        let trailing = self
            .control
            .take()
            .map(|ctrl| row().justify_end().center_y().child(ctrl));
        self.wrap().child(
            row()
                .w_full()
                .min_h(ROW_INNER_MIN_H)
                .gap(ROW_GAP)
                .justify_between()
                .center_y()
                .child(left)
                .children(trailing),
        )
    }

    pub fn build_stacked(mut self, below: El) -> El {
        let text_col = self.text_col();
        let _ = self.control.take();
        self.wrap().child(
            col()
                .w_full()
                .gap(10.0)
                .child(row().w_full().min_h(20.0).center_y().child(text_col))
                .child(below),
        )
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

pub fn value_text(value: impl Into<String>) -> El {
    text(value.into()).font(type_body()).color(fg_muted())
}

pub fn controls(items: Vec<El>) -> El {
    row().gap(ROW_CONTROL_GAP).center_y().children(items)
}

pub fn value_row(label: &str, value: impl Into<String>, trailing: Option<El>) -> El {
    let mut items = vec![value_text(value)];
    items.extend(trailing);
    ListRow::new(label).control(controls(items)).build()
}

pub fn slider_control(track: El, value: impl Into<String>) -> El {
    row().gap(12.0).center_y().child(track).child(
        row().w(scaled(SLIDER_VALUE_W)).justify_end().child(
            text(value.into())
                .font(type_small())
                .color(fg_muted())
                .truncate(),
        ),
    )
}

pub struct PageFrame {
    key: Option<String>,
    title: String,
    title_key: Option<String>,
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
            leading: None,
            status: None,
            actions: Vec::new(),
            max_w: None,
            gap: PAGE_GAP,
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
        let mut title_el = text(self.title).font(type_page()).color(FG).truncate();
        if let Some(tk) = self.title_key {
            title_el = title_el.key(tk);
        }
        let mut left = row()
            .grow(1.0)
            .min_w(0.0)
            .gap(PAGE_TITLE_GAP)
            .center_y()
            .children(self.leading)
            .child(title_el.shrink())
            .children(self.status);

        if self.actions.is_empty() {
            left = left.w_full();
        }

        let mut header = row()
            .w_full()
            .min_h(scaled(BTN_H))
            .gap(PAGE_GAP)
            .justify_between()
            .center_y()
            .child(left);
        if !self.actions.is_empty() {
            header = header.child(row().gap(ROW_CONTROL_GAP).center_y().children(self.actions));
        }

        let mut inner = col()
            .w_full()
            .gap(self.gap)
            .child(header)
            .children(self.children);

        if let Some(mw) = self.max_w {
            inner = inner.max_w(mw);
        }
        if !self.scrollable {
            inner = inner.grow(1.0).min_h(0.0);
        }

        let content = col()
            .w_full()
            .pt(PAGE_TOP)
            .px(PAGE_GUTTER)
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
            .scroll_fade(
                ScrollFade::strength(PAGE_SCROLL_FADE_TOP)
                    .with_end(ScrollFade::strength(PAGE_SCROLL_FADE_BOTTOM)),
            )
            .child(content)
        } else {
            root.child(content.grow(1.0).min_h(0.0))
        }
    }
}

pub fn page_frame(title: impl Into<String>) -> PageFrame {
    PageFrame::new(title)
}

pub fn page_title(title: impl Into<String>, subtitle: Option<&str>, action: Option<El>) -> El {
    let mut left = col().grow(1.0).min_w(0.0).gap(2.0).child(
        text(title.into())
            .font(type_page())
            .color(FG)
            .w_full()
            .truncate(),
    );
    if let Some(sub) = subtitle
        && !sub.is_empty()
    {
        left = left.child(
            text(sub)
                .font(type_small())
                .color(fg_muted())
                .w_full()
                .wrap(),
        );
    }
    row()
        .w_full()
        .min_h(scaled(BTN_H))
        .gap(PAGE_GAP)
        .justify_between()
        .center_y()
        .child(left)
        .children(action)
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
    let mut col_el = col()
        .w_full()
        .px(PAGE_GUTTER)
        .py(PAGE_GUTTER)
        .gap(CARD_GAP)
        .center()
        .child(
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
        col_el = col_el.child(
            text(b)
                .font(type_body())
                .color(fg_muted())
                .align(Align::Center)
                .w_full()
                .max_w(scaled(460.0))
                .wrap(),
        );
    }
    if let Some(d) = detail
        && !d.is_empty()
    {
        let detail_color = match tone {
            EmptyTone::Neutral => fg_faint(),
            EmptyTone::Error => bad(),
        };
        col_el = col_el.child(
            text(d)
                .font(type_small())
                .color(detail_color)
                .align(Align::Center)
                .w_full()
                .max_w(scaled(460.0))
                .wrap(),
        );
    }
    if !actions.is_empty() {
        col_el = col_el.child(
            row()
                .gap(ROW_CONTROL_GAP)
                .center()
                .flex_wrap()
                .mt(4.0)
                .children(actions),
        );
    }
    col_el
}

pub type ModalCloseCb<S> = Rc<dyn Fn(&mut S, &mut Tx)>;

pub struct ModalHost<S: 'static> {
    key: String,
    label: Option<String>,
    title: Option<String>,
    max_w: f32,
    max_h: Option<f32>,
    surface: ExoGlass,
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
            max_w: scaled(MODAL_DEFAULT_MAX_W),
            max_h: None,
            surface: ExoGlass::Panel,
            radius: None,
            click_outside: true,
            extra_live: Vec::new(),
            return_focus: None,
            header: None,
            footer: None,
            pad_x: CARD_PAD_X,
            pad_y: CARD_PAD_Y,
            gap: CARD_GAP,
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

    pub fn surface(mut self, surface: ExoGlass) -> Self {
        self.surface = surface;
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
        let radius = self.radius.unwrap_or(match self.surface {
            ExoGlass::Sheet => RADIUS_SHEET,
            _ => RADIUS_PANEL,
        });
        let aria_label = self
            .label
            .or_else(|| self.title.clone())
            .unwrap_or_else(|| self.key.clone());

        let header = match self.header {
            Some(h) => Some(h),
            None => self.title.map(|t| {
                let on_close = Rc::clone(&self.close);
                col()
                    .w_full()
                    .child(
                        row()
                            .w_full()
                            .px(CARD_PAD_X)
                            .py(CARD_PAD_Y)
                            .gap(12.0)
                            .center_y()
                            .justify_between()
                            .child(
                                text(t)
                                    .font(type_title())
                                    .color(FG)
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .truncate(),
                            )
                            .child(
                                IconBtn::quiet(
                                    format!("{}-close", self.key),
                                    "Close",
                                    icon_close(14.0, fg_muted()),
                                )
                                .compact()
                                .on_press_tx(move |s: &mut S, tx| on_close(s, tx)),
                            ),
                    )
                    .child(divider())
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
            .scroll_fade(
                ScrollFade::strength(PAGE_SCROLL_FADE_TOP)
                    .with_end(ScrollFade::strength(PAGE_SCROLL_FADE_BOTTOM)),
            )
            .child(
                col()
                    .w_full()
                    .px(self.pad_x)
                    .py(self.pad_y)
                    .gap(self.gap)
                    .children(self.children),
            );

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
            .radius(radius)
            .continuous_corners()
            .clip_rounded(radius)
            .hit()
            .cursor(Cursor::Default)
            .motion(SPRING_BASE)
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

        card = apply_glass(card, self.surface);
        if let Some(h) = header {
            card = card.child(h);
        }
        card = card.child(scroll_body);
        if let Some(f) = self.footer {
            card = card.child(divider()).child(f);
        }

        col()
            .key(format!("{}-host", self.key))
            .pin(Some(0.0), Some(TITLEBAR_HEIGHT), Some(0.0), Some(0.0))
            .padding(PAGE_GUTTER)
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
