use super::*;

const LIBRARY_DRAG_THRESHOLD: f32 = 10.0;
const LIBRARY_DROP_HYSTERESIS: f32 = 3.0;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum DragRegionKind {
    PinnedHead,
    PinnedRow(String),
    FoldersHead,
    FolderRow(String),
    NormalSection,
}

#[derive(Clone, Debug)]
struct DragRegion {
    kind: DragRegionKind,
    rect: rune::Live<[f32; 4]>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct DragGeometry {
    regions: Vec<DragRegion>,
    #[cfg(test)]
    pub(crate) bindings: usize,
    #[cfg(test)]
    pub(crate) reads: std::cell::Cell<usize>,
}

impl DragGeometry {
    pub(super) fn finish_layout(&mut self, count: usize) {
        self.regions.truncate(count);
    }

    pub(super) fn bind(&mut self, index: &mut usize, kind: DragRegionKind, row: El) -> El {
        if self.regions.get(*index).is_none_or(|r| r.kind != kind) {
            let region = DragRegion {
                kind,
                rect: rune::Live::new([0.0; 4]),
            };
            if *index == self.regions.len() {
                self.regions.push(region);
            } else {
                self.regions[*index] = region;
            }
            #[cfg(test)]
            {
                self.bindings += 1;
            }
        }
        let row = row.drawn_rect_into(&self.regions[*index].rect);
        *index += 1;
        row
    }

    fn rect(&self, region: &DragRegion) -> [f32; 4] {
        #[cfg(test)]
        self.reads.set(self.reads.get() + 1);
        region.rect.get()
    }

    fn row_centers(&self, folders: bool) -> impl DoubleEndedIterator<Item = (&str, f32)> + Clone {
        self.regions.iter().filter_map(move |region| {
            let id = match (&region.kind, folders) {
                (DragRegionKind::FolderRow(id), true) | (DragRegionKind::PinnedRow(id), false) => {
                    id
                }
                _ => return None,
            };
            let [_, top, _, height] = self.rect(region);
            (height > 0.0).then_some((id.as_str(), top + height * 0.5))
        })
    }
}

fn reorder_anchor<'a>(
    mut rows: impl DoubleEndedIterator<Item = (&'a str, f32)> + Clone,
    source: &str,
    y: f32,
    accepted: Option<(&str, bool)>,
) -> Option<(&'a str, bool)> {
    let (_, source_y) = rows
        .clone()
        .find(|(id, _)| id.eq_ignore_ascii_case(source))?;
    let after = y > source_y;
    if let Some((id, side)) = accepted
        && side == after
        && let Some((id, center)) = rows.clone().find(|(row, _)| row.eq_ignore_ascii_case(id))
    {
        let travel = if after { y - center } else { center - y };
        if (-LIBRARY_DROP_HYSTERESIS..=0.0).contains(&travel) {
            return Some((id, after));
        }
    }
    let (id, _) = if after {
        rows.rev().find(|(_, center)| y > *center)
    } else {
        rows.find(|(_, center)| y < *center)
    }?;
    (!id.eq_ignore_ascii_case(source)).then_some((id, after))
}

fn compute_drop_target(
    geometry: &DragGeometry,
    payload: &LibraryDragPayload,
    y: f32,
    accepted: Option<&LibraryDropTarget>,
) -> Option<LibraryDropTarget> {
    let hit = geometry
        .regions
        .iter()
        .rev()
        .find(|r| {
            let [_, top, _, height] = geometry.rect(r);
            height > 0.0 && y >= top
        })
        .or_else(|| geometry.regions.first())?;
    match (payload, &hit.kind) {
        (
            LibraryDragPayload::Folder { id },
            DragRegionKind::FoldersHead | DragRegionKind::FolderRow(_),
        ) => {
            let accepted = match accepted {
                Some(LibraryDropTarget::FolderAt { anchor, after }) => {
                    Some((anchor.as_str(), *after))
                }
                _ => None,
            };
            let (anchor, after) = reorder_anchor(geometry.row_centers(true), id, y, accepted)?;
            Some(LibraryDropTarget::FolderAt {
                anchor: anchor.into(),
                after,
            })
        }
        (
            LibraryDragPayload::Game {
                id,
                from_pinned: true,
                ..
            },
            DragRegionKind::PinnedHead | DragRegionKind::PinnedRow(_),
        ) => {
            let accepted = match accepted {
                Some(LibraryDropTarget::PinnedAt { anchor, after }) => {
                    Some((anchor.as_str(), *after))
                }
                _ => None,
            };
            let (anchor, after) = reorder_anchor(geometry.row_centers(false), id, y, accepted)?;
            Some(LibraryDropTarget::PinnedAt {
                anchor: anchor.into(),
                after,
            })
        }
        (LibraryDragPayload::Game { from_folder, .. }, DragRegionKind::FolderRow(id))
            if from_folder.as_deref() != Some(id) =>
        {
            Some(LibraryDropTarget::IntoFolder(id.clone()))
        }
        (
            LibraryDragPayload::Game {
                from_folder: Some(_),
                ..
            },
            DragRegionKind::NormalSection,
        ) => Some(LibraryDropTarget::RemoveFromFolder),
        _ => None,
    }
}
fn drag_destination(
    order: impl IntoIterator<Item = String>,
    source: &str,
    anchor: &str,
    after: bool,
) -> Option<usize> {
    let mut from = None;
    let mut beside = None;
    for (i, id) in order.into_iter().enumerate() {
        if id.eq_ignore_ascii_case(source) {
            from = Some(i);
        }
        if id.eq_ignore_ascii_case(anchor) {
            beside = Some(i);
        }
    }
    let from = from?;
    let slot = beside? + usize::from(after);
    let dst = slot - usize::from(from < slot);
    (dst != from).then_some(dst)
}

fn finish_library_drag(s: &mut AppState) {
    let payload = s.lib.drag.payload.take();
    let target = s.lib.drag.target.take();
    let (Some(payload), Some(target)) = (payload, target) else {
        return;
    };
    match (payload, target) {
        (LibraryDragPayload::Game { id, .. }, LibraryDropTarget::PinnedAt { anchor, after }) => {
            if let Some(dst) = drag_destination(s.pinned_games(), &id, &anchor, after) {
                s.reorder_pinned_game(&id, dst);
            }
        }
        (LibraryDragPayload::Game { id, .. }, LibraryDropTarget::IntoFolder(fid)) => {
            s.move_game_to_folder(&id, &fid);
        }
        (LibraryDragPayload::Game { id, .. }, LibraryDropTarget::RemoveFromFolder) => {
            s.remove_game_from_folder(&id);
        }
        (LibraryDragPayload::Folder { id }, LibraryDropTarget::FolderAt { anchor, after }) => {
            let order = s.library_folders().into_iter().map(|folder| folder.id);
            if let Some(dst) = drag_destination(order, &id, &anchor, after) {
                s.reorder_folder(&id, dst);
            }
        }
        _ => {}
    }
}

fn update_library_drop(s: &mut AppState, y: f32) -> bool {
    let drag = &mut s.lib.drag;
    let target = drag.payload.as_ref().and_then(|payload| {
        compute_drop_target(
            &s.lib.drag_geometry.borrow(),
            payload,
            y,
            drag.target.as_ref(),
        )
    });
    if target == drag.target {
        return false;
    }
    drag.target = target;
    true
}

pub(super) fn pinned_drag_key(id: &str) -> String {
    format!("row-pinned-{}", id.to_ascii_lowercase())
}

pub(super) fn library_row_drag(
    wrapper: El,
    payload: LibraryDragPayload,
    control_key: String,
    press: impl Fn(&mut AppState, &mut Tx) + Clone + 'static,
) -> El {
    wrapper
        .claims_drag_axis(false)
        .drag_threshold(LIBRARY_DRAG_THRESHOLD.next_down())
        .on_drag(move |s: &mut AppState, d, tx| {
            let [x, y] = d.window_point();
            let over_threshold = d.dy.abs() >= LIBRARY_DRAG_THRESHOLD;
            match d.phase {
                Phase::Down => {
                    d.data = d.h * 0.5 - d.start_y;
                    tx.live_only();
                }
                Phase::Move if s.lib.drag.payload.is_some() || over_threshold => {
                    let started = s.lib.drag.payload.is_none();
                    s.lib.drag.payload.get_or_insert_with(|| payload.clone());
                    let target_changed = update_library_drop(s, y + d.data);
                    if !started && !target_changed {
                        tx.live_only();
                    }
                }
                Phase::Move => {
                    if d.dx.abs() >= LIBRARY_DRAG_THRESHOLD {
                        d.set_data_xy([1.0, 0.0]);
                    }
                    tx.live_only();
                }
                Phase::Up if d.cancelled() => s.lib.drag.clear(),
                Phase::Up if s.lib.drag.payload.is_some() => {
                    update_library_drop(s, y + d.data);
                    finish_library_drag(s);
                }
                Phase::Up
                    if d.touch()
                        && !over_threshold
                        && d.dx.abs() < LIBRARY_DRAG_THRESHOLD
                        && d.data_xy()[0] == 0.0 =>
                {
                    // Rune hands off vertical touch at 8 points. Until the row's drag threshold
                    // is crossed, keep that handoff pending and use the original row action.
                    // A touch that Rune never handed off goes straight to the pill's on_press.
                    let key = control_key.clone();
                    let press = press.clone();
                    tx.element_at_with(
                        x - d.dx,
                        y - d.dy,
                        rune::Pick::new().interactive(true),
                        move |s: &mut AppState, hit, tx| {
                            if let Some(hit) = hit.filter(|h| h.key() == Some(key.as_str())) {
                                let [left, top, width, height] = hit.rect();
                                if (left..left + width).contains(&x)
                                    && (top..top + height).contains(&y)
                                {
                                    tx.focus(key, false);
                                    press(s, tx);
                                    return;
                                }
                            }
                            tx.live_only();
                        },
                    );
                }
                Phase::Up => tx.live_only(),
            }
        })
}
