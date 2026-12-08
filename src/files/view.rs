use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Position, Rect};

use super::Panel;

const ICON_CELL_HEIGHT: u16 = 6;
const ICON_MIN_WIDTH: u16 = 10;
const ICON_COLUMN_WIDTH: u16 = 14;
const SCROLLBAR_MIN_WIDTH: u16 = 4;
const SCROLLBAR_MIN_HEIGHT: u16 = 2;
const SCROLLBAR_WIDTH: u16 = 1;
const SCROLLBAR_RESERVED_WIDTH: u16 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileView {
    #[default]
    Icons,
    Details,
}

impl FileView {
    pub fn name(self) -> &'static str {
        match self {
            Self::Icons => "Icons",
            Self::Details => "Details",
        }
    }
}

/// Rendering, keyboard movement and mouse hit testing use the same cell grid.
pub struct ItemLayout {
    pub area: Rect,
    pub columns: usize,
    pub cell_height: u16,
    pub scroll_track: Option<Rect>,
}

impl ItemLayout {
    pub fn new(area: Rect, view: FileView) -> Self {
        let icons = view == FileView::Icons
            && area.height >= ICON_CELL_HEIGHT
            && area.width >= ICON_MIN_WIDTH;
        let columns = if icons {
            usize::from(area.width / ICON_COLUMN_WIDTH).max(1)
        } else {
            1
        };

        Self {
            area,
            columns,
            cell_height: if icons { ICON_CELL_HEIGHT } else { 1 },
            scroll_track: None,
        }
    }

    pub fn for_entries(area: Rect, view: FileView, count: usize) -> Self {
        let mut layout = Self::new(area, view);

        if area.width >= SCROLLBAR_MIN_WIDTH
            && area.height >= SCROLLBAR_MIN_HEIGHT
            && count > layout.columns * layout.rows()
        {
            let items = Rect::new(
                area.x,
                area.y,
                area.width - SCROLLBAR_RESERVED_WIDTH,
                area.height,
            );

            layout = Self::new(items, view);

            if count > layout.columns * layout.rows() {
                layout.scroll_track = Some(Rect::new(
                    area.right() - SCROLLBAR_WIDTH,
                    area.y,
                    SCROLLBAR_WIDTH,
                    area.height,
                ));
            } else {
                // A narrow icon pane can become a compact list that fits every entry.
                layout.area = area;
            }
        }

        layout
    }

    pub fn rows(&self) -> usize {
        usize::from(self.area.height / self.cell_height)
    }

    pub fn cell(&self, index: usize, offset: usize) -> Option<Rect> {
        let relative = index.checked_sub(offset)?;
        let row = relative / self.columns;
        let column = relative % self.columns;

        if row >= self.rows() {
            return None;
        }

        let left = usize::from(self.area.width) * column / self.columns;
        let right = usize::from(self.area.width) * (column + 1) / self.columns;

        Some(Rect::new(
            self.area.x + left as u16,
            self.area.y + row as u16 * self.cell_height,
            (right - left) as u16,
            self.cell_height,
        ))
    }

    pub fn hit(&self, point: Position, offset: usize, count: usize) -> Option<usize> {
        if !self.area.contains(point) || self.area.width == 0 {
            return None;
        }

        // Invert the rounded boundaries used by `cell`, including remainder columns.
        let column = (usize::from(point.x - self.area.x + 1) * self.columns - 1)
            / usize::from(self.area.width);

        let row = usize::from((point.y - self.area.y) / self.cell_height);

        if row >= self.rows() {
            return None;
        }

        let index = offset + row * self.columns + column;

        (index < count).then_some(index)
    }
}

impl Panel {
    pub(crate) fn listing_generation(&self) -> u64 {
        self.generation
    }

    pub(super) fn default_selection(&self) -> Option<usize> {
        (self.view == FileView::Details && !self.entries.is_empty()).then_some(0)
    }

    pub fn ensure_visible(&mut self, layout: &ItemLayout) {
        let columns = layout.columns;
        let rows = layout.rows().max(1);
        let mut offset = self.selection.offset() / columns * columns;

        if !self.manual_scroll
            && let Some(selected) = self.selection.selected()
        {
            if selected < offset {
                offset = selected / columns * columns;
            }

            if selected >= offset + rows * columns {
                offset = (selected / columns + 1 - rows) * columns;
            }
        }

        let maximum = layout.max_scroll_row(self.entries.len()) * columns;
        *self.selection.offset_mut() = offset.min(maximum);
    }

    pub fn set_view(&mut self, view: FileView) {
        self.view = view;
        self.manual_scroll = false;

        if view == FileView::Icons && self.selected().is_some_and(|entry| entry.parent) {
            self.selection.select(None);
        } else if self.selection.selected().is_none() {
            self.selection.select(self.default_selection());
        }

        *self.selection.offset_mut() = 0;
    }

    pub fn move_selection(&mut self, code: KeyCode, area: Rect) -> bool {
        self.selection_key(KeyEvent::new(code, KeyModifiers::NONE), area)
    }

    pub fn selection_key(&mut self, key: KeyEvent, area: Rect) -> bool {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);

        match key.code {
            KeyCode::Char('a' | 'A') if control => {
                self.select_all();

                return true;
            }

            KeyCode::Char(' ') if control => {
                self.select_index(self.selection.selected(), KeyModifiers::CONTROL);

                return true;
            }

            KeyCode::Esc => {
                self.select_index(None, KeyModifiers::NONE);

                return true;
            }

            _ => {}
        }

        let layout = ItemLayout::for_entries(area, self.view, self.entries.len());
        let vertical = layout.columns as isize;
        let page = vertical * layout.rows().max(1) as isize;
        let delta = match key.code {
            KeyCode::Left => -1,
            KeyCode::Right => 1,
            KeyCode::Up => -vertical,
            KeyCode::Down => vertical,
            KeyCode::PageUp => -page,
            KeyCode::PageDown => page,
            KeyCode::Home => isize::MIN,
            KeyCode::End => isize::MAX,
            _ => return false,
        };

        if !self.loading {
            self.manual_scroll = false;

            if !self.entries.is_empty() {
                let selected = if let Some(index) = self.selection.selected() {
                    index
                        .saturating_add_signed(delta)
                        .min(self.entries.len() - 1)
                } else {
                    match key.code {
                        KeyCode::End => self.entries.len() - 1,
                        KeyCode::Home => 0,
                        _ => self.selection.offset().min(self.entries.len() - 1),
                    }
                };

                if control && !key.modifiers.contains(KeyModifiers::SHIFT) {
                    let paths = self
                        .selected_entries()
                        .map(|entry| entry.path.clone())
                        .collect();

                    self.selected_paths = Some(paths);
                    self.selection.select(Some(selected));
                } else {
                    self.select_index(Some(selected), key.modifiers);
                }
            }

            self.ensure_visible(&layout);
        }

        true
    }
}
