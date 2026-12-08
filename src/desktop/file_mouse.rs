use std::time::Instant;

use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use super::{App, AppId, Desktop};
use crate::files::{FileView, ItemLayout};

pub(super) struct FileScrollDrag {
    app: AppId,
    pane: usize,
    grab: u16,
    track: Rect,
    view: FileView,
    generation: u64,
    last_y: u16,
}

impl Desktop {
    pub(super) fn file_scroll_drag_mouse(&mut self, mouse: MouseEvent) -> bool {
        let Some(mut drag) = self.file_scroll_drag.take() else {
            return false;
        };

        if self.dialog.is_some()
            || self.menu.is_some()
            || self.has_context_menu()
            || self.is_resizing()
            || self.focused_app() != Some(drag.app)
        {
            return false;
        }

        if matches!(mouse.kind, MouseEventKind::Up(_)) {
            return true;
        }

        if mouse.kind != MouseEventKind::Drag(MouseButton::Left) {
            if mouse.kind == MouseEventKind::Moved {
                self.file_scroll_drag = Some(drag);

                return true;
            }

            return false;
        }

        let visible = self.visible();
        let Some(window) = self
            .windows
            .iter()
            .find(|window| window.app == drag.app && visible.contains(&window.id))
        else {
            return true;
        };

        let pane = crate::ui::file_panels(crate::geometry::content(window.rect))[drag.pane];
        let Some(App::Files(files)) = self.apps.get_mut(&drag.app) else {
            return true;
        };

        let panel = &mut files.panels[drag.pane];
        let layout = ItemLayout::for_entries(
            crate::ui::file_entries(pane),
            panel.view,
            panel.entries.len(),
        );
        let Some(scrollbar) = layout.scrollbar(panel.entries.len(), panel.selection.offset())
        else {
            return true;
        };

        if panel.loading
            || panel.view != drag.view
            || panel.listing_generation() != drag.generation
            || scrollbar.track != drag.track
        {
            return true;
        }

        if mouse.row != drag.last_y {
            panel.scroll_to(scrollbar.row_at(mouse.row, drag.grab), &layout);
            drag.last_y = mouse.row;
        }

        self.file_scroll_drag = Some(drag);

        true
    }

    pub(super) fn files_mouse(&mut self, app: AppId, content: Rect, mouse: MouseEvent) -> bool {
        let Some(App::Files(files)) = self.apps.get_mut(&app) else {
            return false;
        };

        let point = Position::new(mouse.column, mouse.row);
        let down = mouse.kind == MouseEventKind::Down(MouseButton::Left);
        let right = mouse.kind == MouseEventKind::Down(MouseButton::Right);
        let panes = crate::ui::file_panels(content);
        let Some(pane) = panes.iter().position(|area| area.contains(point)) else {
            return true;
        };

        if down && mouse.row == panes[pane].y {
            files.edit_path(pane);

            return true;
        }

        if down || right {
            files.cancel_path_edit();
        }

        let rows = crate::ui::file_entries(panes[pane]);
        let panel = &mut files.panels[pane];
        let layout = ItemLayout::for_entries(rows, panel.view, panel.entries.len());
        panel.ensure_visible(&layout);

        if let Some(scrollbar) = layout.scrollbar(panel.entries.len(), panel.selection.offset())
            && scrollbar.track.contains(point)
            && (down || right)
        {
            if down && !panel.loading {
                if scrollbar.thumb.contains(point) {
                    self.file_scroll_drag = Some(FileScrollDrag {
                        app,
                        pane,
                        grab: mouse.row - scrollbar.thumb.y,
                        track: scrollbar.track,
                        view: panel.view,
                        generation: panel.listing_generation(),
                        last_y: mouse.row,
                    });
                } else {
                    let page = layout.rows().max(1) as isize;
                    panel.scroll_by(
                        if mouse.row < scrollbar.thumb.y {
                            -page
                        } else {
                            page
                        },
                        &layout,
                    );
                }
            }

            files.active = pane;
            files.clear_click();

            return true;
        }

        let mut open = None;
        let mut context = None;

        if right && rows.contains(point) {
            let index = layout.hit(point, panel.selection.offset(), panel.entries.len());

            if index.is_some_and(|index| panel.is_selected(index)) {
                panel.selection.select(index);
            } else {
                panel.select_index(index, KeyModifiers::NONE);
            }

            files.active = pane;
            files.clear_click();
            context = Some(index.is_some());
        } else if down && rows.contains(point) {
            let index = layout.hit(point, panel.selection.offset(), panel.entries.len());

            if let Some(index) = index
                && !panel.loading
                && !files.busy
                && !panel.entries[index].parent
            {
                self.file_drag = Some(super::file_drag::FileDrag::begin(
                    app,
                    pane,
                    panel,
                    index,
                    layout
                        .cell(index, panel.selection.offset())
                        .expect("hit cell"),
                    mouse,
                ));
                files.active = pane;
            } else {
                open = files.click_with_modifiers(pane, index, mouse.modifiers, Instant::now());
            }
        } else if down {
            files.active = pane;
            files.clear_click();
        }

        if rows.contains(point)
            && matches!(
                mouse.kind,
                MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
            )
        {
            files.clear_click();
            files.panels[pane].scroll_by(
                if mouse.kind == MouseEventKind::ScrollUp {
                    -3
                } else {
                    3
                },
                &layout,
            );
        }

        if let Some(path) = open {
            self.open_file(path);
        }

        if let Some(item) = context {
            if item {
                self.open_file_context(app, pane, point);
            } else {
                self.open_directory_context(app, pane, point);
            }
        }

        true
    }
}
