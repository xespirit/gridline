use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use super::{Desktop, Placement, WindowId};
use crate::geometry::{self, Layout, ResizeEdges, Split, SplitAxis};

pub(super) enum PointerAction {
    Move,
    Resize(ResizeEdges),
}

/// The controller and hover feedback use the same move/resize policy.
pub(super) fn pointer_action(
    rect: Rect,
    point: Position,
    modifiers: KeyModifiers,
) -> Option<PointerAction> {
    if !rect.contains(point) {
        return None;
    }

    if modifiers.contains(KeyModifiers::ALT) {
        return Some(PointerAction::Move);
    }

    if crate::ui::window_control_at(rect, point).is_some() {
        return None;
    }

    let edges = ResizeEdges::at(rect, point);

    if point.y == rect.y
        && !modifiers.contains(KeyModifiers::SHIFT)
        && !edges.is_some_and(ResizeEdges::is_corner)
    {
        return Some(PointerAction::Move);
    }

    edges.map(PointerAction::Resize)
}

pub(super) enum Drag {
    Window {
        window: WindowId,
        start: Position,
        original: Rect,
        edges: Option<ResizeEdges>,
    },
    Split {
        start: Position,
        split: Split,
        original: TiledArrangement,
    },
}

pub(super) struct TiledArrangement {
    layout: Layout,
    area: Rect,
    windows: Vec<(WindowId, Rect)>,
}

struct WindowRestore {
    id: WindowId,
    floating: Rect,
    maximized: bool,
}

pub(super) struct KeyboardResize {
    window: WindowId,
    layout: Layout,
    windows: Vec<WindowRestore>,
}

impl Desktop {
    pub fn is_resizing(&self) -> bool {
        self.resizing.is_some()
    }

    pub(super) fn tiled_rectangles(&self, area: Rect, ids: &[WindowId]) -> Vec<Rect> {
        let saved = self.tiled_arrangements.iter().find(|saved| {
            saved.layout == self.layout
                && saved.windows.len() == ids.len()
                && ids
                    .iter()
                    .all(|id| saved.windows.iter().any(|(saved, _)| saved == id))
        });

        if let Some(saved) = saved {
            return ids
                .iter()
                .map(|id| {
                    let (_, rect) = saved
                        .windows
                        .iter()
                        .find(|(saved, _)| saved == id)
                        .expect("matching arrangement");

                    geometry::scale_rect(*rect, saved.area, area)
                })
                .collect();
        }

        geometry::tiled(area, self.layout, ids.len())
    }

    fn float_windows(&mut self, focused: WindowId) {
        if self.layout != Layout::Floating
            && let Some(window) = self.windows.iter_mut().find(|window| window.id == focused)
            && window.placement == Placement::Floating
        {
            if window.maximized {
                window.floating = window.rect;
            }

            window.maximized = false;
            self.focus(focused);

            return;
        }

        if self.layout != Layout::Floating {
            let visible = self.visible();

            for window in &mut self.windows {
                if visible.contains(&window.id) {
                    window.floating = window.rect;
                }

                window.maximized = false;
            }
        } else if let Some(window) = self.windows.iter_mut().find(|window| window.id == focused) {
            if window.maximized {
                window.floating = window.rect;
            }

            window.maximized = false;
        }

        self.layout = Layout::Floating;
        self.focus(focused);
    }

    pub(super) fn begin_pointer_drag(
        &mut self,
        id: WindowId,
        point: Position,
        modifiers: KeyModifiers,
    ) -> bool {
        let Some(window) = self.windows.iter().find(|window| window.id == id) else {
            return false;
        };

        let rect = window.rect;
        let Some(action) = pointer_action(rect, point, modifiers) else {
            return false;
        };

        let edges = match action {
            PointerAction::Move => None,
            PointerAction::Resize(edges) => Some(edges),
        };

        if edges.is_some() && !window.is_floating(self.layout) {
            let visible = self.visible();
            let windows: Vec<_> = self
                .windows
                .iter()
                .filter(|window| visible.contains(&window.id) && !window.is_floating(self.layout))
                .map(|window| (window.id, window.rect))
                .collect();

            let rectangles: Vec<_> = windows.iter().map(|(_, rect)| *rect).collect();

            if let Some(split) = geometry::split_at(&rectangles, point) {
                let original = TiledArrangement {
                    layout: self.layout,
                    area: geometry::workspace(self.area),
                    windows,
                };

                self.drag = Some(Drag::Split {
                    start: point,
                    split,
                    original,
                });
                self.notice = "Resize layout divider · release to keep the new sizes".into();

                return true;
            }
        }

        self.float_windows(id);
        self.drag = Some(Drag::Window {
            window: id,
            start: point,
            original: rect,
            edges,
        });
        self.notice = if edges.is_none() {
            "Moving window - release to keep its position".into()
        } else {
            "Resizing window - release to keep its size".into()
        };

        true
    }

    pub(super) fn drag_mouse(&mut self, mouse: MouseEvent) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };

        if matches!(mouse.kind, MouseEventKind::Up(_)) {
            self.notice = match drag {
                Drag::Split { .. } => "Layout resized · divider positions retained".into(),
                Drag::Window { edges: Some(_), .. } => {
                    "Window resized - drag sides/corners or Shift+top to resize".into()
                }

                Drag::Window { edges: None, .. } => {
                    "Window moved - top border or Alt+left-drag moves it".into()
                }
            };

            return true;
        }

        if mouse.kind != MouseEventKind::Drag(MouseButton::Left) {
            self.drag = Some(drag);

            return false;
        }

        match &drag {
            Drag::Window {
                window,
                start,
                original,
                edges,
            } => {
                let dx = i32::from(mouse.column) - i32::from(start.x);
                let dy = i32::from(mouse.row) - i32::from(start.y);
                let area = geometry::workspace(self.area);

                if let Some(window) = self
                    .windows
                    .iter_mut()
                    .find(|candidate| candidate.id == *window)
                {
                    window.floating = if let Some(edges) = edges {
                        geometry::resize_bounds(*original, area, *edges, dx, dy)
                    } else {
                        let x = (i32::from(original.x) + dx).clamp(0, i32::from(u16::MAX)) as u16;
                        let y = (i32::from(original.y) + dy).clamp(0, i32::from(u16::MAX)) as u16;

                        geometry::clamp(Rect::new(x, y, original.width, original.height), area)
                    };
                }
            }

            Drag::Split {
                start,
                split,
                original,
            } => {
                let delta = match split.axis {
                    SplitAxis::Columns => i32::from(mouse.column) - i32::from(start.x),
                    SplitAxis::Rows => i32::from(mouse.row) - i32::from(start.y),
                };

                let rectangles: Vec<_> = original.windows.iter().map(|(_, rect)| *rect).collect();
                let resized = geometry::resize_split(&rectangles, *split, delta);
                let windows = original
                    .windows
                    .iter()
                    .map(|(id, _)| *id)
                    .zip(resized)
                    .collect();

                self.tiled_arrangements
                    .retain(|saved| saved.layout != original.layout);
                self.tiled_arrangements.push(TiledArrangement {
                    layout: original.layout,
                    area: original.area,
                    windows,
                });
            }
        }

        self.drag = Some(drag);
        self.reflow();

        true
    }

    pub(super) fn begin_resize(&mut self) {
        let Some(window) = self.focused else {
            return;
        };

        if self.resizing.is_some() {
            return;
        }

        let windows = self
            .windows
            .iter()
            .map(|window| WindowRestore {
                id: window.id,
                floating: window.floating,
                maximized: window.maximized,
            })
            .collect();

        let original = KeyboardResize {
            window,
            layout: self.layout,
            windows,
        };

        self.float_windows(window);
        self.resizing = Some(original);
    }

    pub(super) fn resize_key(&mut self, key: KeyEvent) -> bool {
        let Some(mode) = &self.resizing else {
            return false;
        };

        let step = if key.modifiers.contains(KeyModifiers::SHIFT) {
            5
        } else {
            1
        };

        let (dx, dy) = match key.code {
            KeyCode::Left => (-step, 0),
            KeyCode::Right => (step, 0),
            KeyCode::Up => (0, -step),
            KeyCode::Down => (0, step),
            KeyCode::Enter => {
                self.finish_resize(false);

                return true;
            }

            KeyCode::Esc => {
                self.finish_resize(true);

                return true;
            }

            _ => return true,
        };

        if let Some(window) = self
            .windows
            .iter_mut()
            .find(|window| window.id == mode.window)
        {
            let edges = ResizeEdges {
                right: true,
                bottom: true,
                ..ResizeEdges::default()
            };

            window.floating = geometry::resize_bounds(
                window.floating,
                geometry::workspace(self.area),
                edges,
                dx,
                dy,
            );
        }

        self.reflow();

        true
    }

    fn finish_resize(&mut self, cancel: bool) {
        let Some(original) = self.resizing.take() else {
            return;
        };

        if cancel {
            self.layout = original.layout;

            for window in &mut self.windows {
                if let Some(saved) = original.windows.iter().find(|saved| saved.id == window.id) {
                    window.floating = saved.floating;
                    window.maximized = saved.maximized;
                }
            }

            self.windows.sort_by_key(|window| {
                original
                    .windows
                    .iter()
                    .position(|saved| saved.id == window.id)
            });
            self.notice = "Resize cancelled · previous layout restored".into();
        } else {
            self.notice = "Window resized · drag a border or press Ctrl+G, R to adjust it".into();
        }

        self.reflow();
    }
}
