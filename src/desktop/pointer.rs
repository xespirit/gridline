use crate::geometry::{self, Layout, ResizeEdges, SplitAxis};

use super::resize::{PointerAction, pointer_action};
use super::{Desktop, Drag, WindowId};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PointerShape {
    #[default]
    Default,
    Horizontal,
    Vertical,
    DiagonalDown,
    DiagonalUp,
    Move,
}

impl PointerShape {
    /// OSC 22 is ignored by hosts without pointer-shape support. No query is sent.
    pub fn escape_sequence(self) -> &'static str {
        match self {
            Self::Default => "\x1b]22;\x1b\\",
            Self::Horizontal => "\x1b]22;ew-resize\x1b\\",
            Self::Vertical => "\x1b]22;ns-resize\x1b\\",
            Self::DiagonalDown => "\x1b]22;nwse-resize\x1b\\",
            Self::DiagonalUp => "\x1b]22;nesw-resize\x1b\\",
            Self::Move => "\x1b]22;move\x1b\\",
        }
    }

    fn from_edges(edges: ResizeEdges) -> Self {
        if edges.is_corner() {
            if edges.left == edges.top {
                Self::DiagonalDown
            } else {
                Self::DiagonalUp
            }
        } else if edges.left || edges.right {
            Self::Horizontal
        } else {
            Self::Vertical
        }
    }
}

impl Desktop {
    fn pointer_target(&self) -> Option<(WindowId, PointerAction)> {
        let point = self.pointer?;
        let visible = self.visible();
        let window = self
            .windows
            .iter()
            .rev()
            .find(|window| visible.contains(&window.id) && window.rect.contains(point))?;

        pointer_action(window.rect, point, self.pointer_modifiers).map(|action| (window.id, action))
    }

    pub fn resize_hover(&self) -> Option<(WindowId, ResizeEdges)> {
        if self.dialog.is_some()
            || self.menu.is_some()
            || self.has_context_menu()
            || self.selecting_terminal()
            || self.is_resizing()
            || self.file_scroll_drag.is_some()
            || self.file_drag.is_some()
        {
            return None;
        }

        if let Some(Drag::Window { window, edges, .. }) = self.drag {
            return edges.map(|edges| (window, edges));
        }

        match self.pointer_target()? {
            (id, PointerAction::Resize(edges)) => Some((id, edges)),
            (_, PointerAction::Move) => None,
        }
    }

    pub fn pointer_shape(&self) -> PointerShape {
        if self.dialog.is_some()
            || self.menu.is_some()
            || self.has_context_menu()
            || self.selecting_terminal()
            || self.is_resizing()
        {
            return PointerShape::Default;
        }

        if self.file_scroll_drag.is_some() {
            return PointerShape::Vertical;
        }

        if self.dragging_files() {
            return PointerShape::Move;
        }

        match &self.drag {
            Some(Drag::Window { edges, .. }) => {
                return edges.map_or(PointerShape::Move, PointerShape::from_edges);
            }

            Some(Drag::Split { split, .. }) => {
                return match split.axis {
                    SplitAxis::Columns => PointerShape::Horizontal,
                    SplitAxis::Rows => PointerShape::Vertical,
                };
            }

            None => {}
        }

        let Some((id, action)) = self.pointer_target() else {
            return PointerShape::Default;
        };

        let edges = match action {
            PointerAction::Move => return PointerShape::Move,
            PointerAction::Resize(edges) => edges,
        };

        let floating = self
            .windows
            .iter()
            .any(|window| window.id == id && window.is_floating(self.layout));

        if !floating
            && self.layout != Layout::Floating
            && let Some(point) = self.pointer
        {
            let visible = self.visible();
            let rectangles: Vec<_> = self
                .windows
                .iter()
                .filter(|window| visible.contains(&window.id) && !window.is_floating(self.layout))
                .map(|window| window.rect)
                .collect();

            if let Some(split) = geometry::split_at(&rectangles, point) {
                return match split.axis {
                    SplitAxis::Columns => PointerShape::Horizontal,
                    SplitAxis::Rows => PointerShape::Vertical,
                };
            }
        }

        PointerShape::from_edges(edges)
    }
}
