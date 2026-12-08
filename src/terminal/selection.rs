use crossterm::event::{MouseEvent, MouseEventKind};
use ratatui::layout::Position;

use super::TerminalSession;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub start: Position,
    pub end: Position,
}

impl Selection {
    pub fn contains(self, point: Position) -> bool {
        (point.y, point.x) >= (self.start.y, self.start.x)
            && (point.y, point.x) < (self.end.y, self.end.x)
    }
}

impl TerminalSession {
    pub fn clear_selection(&mut self) {
        self.selection = None;
        self.selection_anchor = None;
    }

    pub fn begin_selection(&mut self, column: u16, row: u16) {
        self.selection = None;
        self.selection_anchor = Some(self.selection_point(column, row));
    }

    pub fn selecting(&self) -> bool {
        self.selection_anchor.is_some()
    }

    fn selection_point(&self, column: u16, row: u16) -> Position {
        let screen = self.parser.screen();
        let (rows, columns) = screen.size();
        let mut column = column.min(columns.saturating_sub(1));
        let row = row.min(rows.saturating_sub(1));

        if screen
            .cell(row, column)
            .is_some_and(vt100::Cell::is_wide_continuation)
        {
            column = column.saturating_sub(1);
        }

        Position::new(column, row)
    }

    pub fn extend_selection(&mut self, column: u16, row: u16) {
        let Some(anchor) = self.selection_anchor else {
            return;
        };

        let point = self.selection_point(column, row);
        let (start, mut end) = if (anchor.y, anchor.x) <= (point.y, point.x) {
            (anchor, point)
        } else {
            (point, anchor)
        };

        let wide = self
            .parser
            .screen()
            .cell(end.y, end.x)
            .is_some_and(vt100::Cell::is_wide);

        end.x = end.x.saturating_add(if wide { 2 } else { 1 });
        self.selection = Some(Selection { start, end });
    }

    pub fn finish_selection(&mut self) {
        self.selection_anchor = None;
    }

    pub fn selected_text(&self) -> Option<String> {
        let selection = self.selection?;
        let text = self.parser.screen().contents_between(
            selection.start.y,
            selection.start.x,
            selection.end.y,
            selection.end.x,
        );

        (!text.is_empty()).then_some(text)
    }

    pub fn local_mouse(&self, mouse: MouseEvent) -> bool {
        mouse
            .modifiers
            .contains(crossterm::event::KeyModifiers::SHIFT)
            || self.parser.screen().mouse_protocol_mode() == vt100::MouseProtocolMode::None
    }

    pub fn selection_mouse(&mut self, mouse: MouseEvent, column: u16, row: u16) -> bool {
        match mouse.kind {
            MouseEventKind::Drag(crossterm::event::MouseButton::Left) if self.selecting() => {
                self.extend_selection(column, row);

                true
            }

            MouseEventKind::Up(crossterm::event::MouseButton::Left) if self.selecting() => {
                self.finish_selection();

                true
            }

            _ => false,
        }
    }
}
