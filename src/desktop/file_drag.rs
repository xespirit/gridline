use std::{path::PathBuf, time::Instant};

use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use super::{App, AppId, Desktop};
use crate::files::{FileView, ItemLayout, Panel};

const DRAG_COLUMN_THRESHOLD: u16 = 2;
const DRAG_ROW_THRESHOLD: u16 = 1;
const INVALID_DROP_NOTICE: &str = "Drop onto a file pane or folder. Esc cancels.";

pub(super) struct FileDrag {
    app: AppId,
    pane: usize,
    origin: Position,
    cell: Rect,
    clicked: PathBuf,
    sources: Vec<PathBuf>,
    directories: Vec<PathBuf>,
    view: FileView,
    generation: u64,
    click_modifiers: KeyModifiers,
    toggled: bool,
    started: bool,
    target: Option<DropTarget>,
}

struct DropTarget {
    directory: PathBuf,
    area: Rect,
}

impl FileDrag {
    pub(super) fn begin(
        app: AppId,
        pane: usize,
        panel: &mut Panel,
        index: usize,
        cell: Rect,
        mouse: MouseEvent,
    ) -> Self {
        let selected = panel.is_selected(index);
        let toggled = !selected
            && mouse.modifiers.contains(KeyModifiers::CONTROL)
            && !mouse.modifiers.contains(KeyModifiers::SHIFT);

        if selected {
            panel.selection.select(Some(index));
        } else {
            panel.select_index(Some(index), mouse.modifiers);
        }

        Self {
            app,
            pane,
            origin: Position::new(mouse.column, mouse.row),
            cell,
            clicked: panel.entries[index].path.clone(),
            sources: panel
                .selected_entries()
                .map(|entry| entry.path.clone())
                .collect(),
            directories: panel
                .selected_entries()
                .filter(|entry| entry.directory)
                .map(|entry| entry.path.clone())
                .collect(),
            view: panel.view,
            generation: panel.listing_generation(),
            click_modifiers: mouse.modifiers,
            toggled,
            started: false,
            target: None,
        }
    }
}

fn intent(modifiers: KeyModifiers) -> Option<bool> {
    match (
        modifiers.contains(KeyModifiers::CONTROL),
        modifiers.contains(KeyModifiers::SHIFT),
    ) {
        (true, false) => Some(false),
        (false, true) => Some(true),
        _ => None,
    }
}

impl Desktop {
    pub fn file_drag_highlight(&self, app: AppId) -> Option<Rect> {
        self.file_drag
            .as_ref()
            .filter(|drag| drag.app == app && drag.started)?
            .target
            .as_ref()
            .map(|target| target.area)
    }

    pub(super) fn dragging_files(&self) -> bool {
        self.file_drag.as_ref().is_some_and(|drag| drag.started)
    }

    fn file_drop_target(&mut self, drag: &FileDrag, point: Position) -> Option<DropTarget> {
        let visible = self.visible();
        let window = self
            .windows
            .iter()
            .rev()
            .find(|window| visible.contains(&window.id) && window.rect.contains(point))?;

        if window.app != drag.app {
            return None;
        }

        let panels = crate::ui::file_panels(crate::geometry::content(window.rect));
        let pane = panels.iter().position(|rect| rect.contains(point))?;
        let App::Files(files) = self.apps.get_mut(&drag.app)? else {
            return None;
        };
        let panel = &mut files.panels[pane];

        if panel.loading || files.busy || panel.path_input.is_some() {
            return None;
        }

        let rows = crate::ui::file_entries(panels[pane]);
        let layout = ItemLayout::for_entries(rows, panel.view, panel.entries.len());
        panel.ensure_visible(&layout);

        if layout.scroll_track.is_some_and(|rect| rect.contains(point)) {
            return None;
        }

        let index = layout.hit(point, panel.selection.offset(), panel.entries.len());
        let (directory, area) = if let Some(index) = index
            && panel.entries[index].directory
        {
            (
                panel.entries[index].path.clone(),
                layout.cell(index, panel.selection.offset())?,
            )
        } else {
            (panel.path.clone(), rows)
        };

        if drag
            .directories
            .iter()
            .any(|source| directory.starts_with(source))
        {
            return None;
        }

        Some(DropTarget { directory, area })
    }

    pub(super) fn file_drag_mouse(&mut self, mouse: MouseEvent) -> bool {
        let Some(mut drag) = self.file_drag.take() else {
            return false;
        };
        let point = Position::new(mouse.column, mouse.row);
        let valid = self.focused_app() == Some(drag.app)
            && self.dialog.is_none()
            && self.menu.is_none()
            && !self.has_context_menu()
            && !self.is_resizing()
            && matches!(self.apps.get(&drag.app), Some(App::Files(files)) if !files.busy
                && !files.panels[drag.pane].loading
                && files.panels[drag.pane].view == drag.view
                && files.panels[drag.pane].listing_generation() == drag.generation
                && files.panels[drag.pane].selected_entries().map(|entry| &entry.path).eq(drag.sources.iter()));

        if !valid {
            return matches!(mouse.kind, MouseEventKind::Drag(_) | MouseEventKind::Up(_));
        }

        match mouse.kind {
            MouseEventKind::Drag(MouseButton::Left) => {
                if !drag.started
                    && (point.x.abs_diff(drag.origin.x) >= DRAG_COLUMN_THRESHOLD
                        || point.y.abs_diff(drag.origin.y) >= DRAG_ROW_THRESHOLD)
                {
                    drag.started = true;
                    self.clear_clicks();
                }

                if drag.started {
                    drag.target = self.file_drop_target(&drag, point);
                    self.notice = match &drag.target {
                        Some(target) => format!(
                            "{} {} items → {} | Ctrl: Copy, Shift: Move, Esc: Cancel",
                            match intent(mouse.modifiers) {
                                Some(false) => "Copy",
                                Some(true) => "Move",
                                None => "Drop",
                            },
                            drag.sources.len(),
                            target.directory.display()
                        ),
                        None => INVALID_DROP_NOTICE.into(),
                    };
                }

                self.file_drag = Some(drag);

                true
            }

            MouseEventKind::Up(MouseButton::Left) => {
                if !drag.started {
                    if drag.cell.contains(point) && !drag.toggled {
                        let open = if let Some(App::Files(files)) = self.apps.get_mut(&drag.app) {
                            let index = files.panels[drag.pane]
                                .entries
                                .iter()
                                .position(|entry| entry.path == drag.clicked);
                            files.click_with_modifiers(
                                drag.pane,
                                index,
                                drag.click_modifiers,
                                Instant::now(),
                            )
                        } else {
                            None
                        };

                        if let Some(path) = open {
                            self.open_file(path);
                        }
                    } else {
                        self.clear_clicks();
                    }

                    return true;
                }

                if let Some(target) = self.file_drop_target(&drag, point) {
                    if let Some(moving) = intent(mouse.modifiers) {
                        self.request_file_transfer(
                            drag.app,
                            drag.pane,
                            drag.sources,
                            target.directory,
                            moving,
                        );
                    } else {
                        self.open_drop_context(
                            drag.app,
                            drag.pane,
                            drag.sources,
                            target.directory,
                            point,
                        );
                    }
                } else {
                    self.notice =
                        "Drop cancelled: choose a file pane or a folder outside the selection."
                            .into();
                }

                true
            }

            MouseEventKind::Moved | MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                self.file_drag = Some(drag);

                mouse.kind == MouseEventKind::Moved
            }

            _ => {
                self.clear_clicks();

                false
            }
        }
    }
}
