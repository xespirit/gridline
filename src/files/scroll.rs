use ratatui::layout::Rect;

use super::{ItemLayout, Panel};

/// Shared geometry for painting the thumb and mapping pointer positions to rows.
pub struct FileScrollbar {
    pub track: Rect,
    pub thumb: Rect,
    max_row: usize,
}

fn scale(value: usize, from: usize, to: usize) -> usize {
    if from == 0 {
        return 0;
    }

    ((value as u128 * to as u128 + from as u128 / 2) / from as u128) as usize
}

impl FileScrollbar {
    pub fn row_at(&self, y: u16, grab: u16) -> usize {
        let travel = self.track.height - self.thumb.height;
        let position = y
            .saturating_sub(self.track.y)
            .saturating_sub(grab)
            .min(travel);

        scale(usize::from(position), usize::from(travel), self.max_row)
    }
}

impl ItemLayout {
    pub fn max_scroll_row(&self, count: usize) -> usize {
        count
            .div_ceil(self.columns)
            .saturating_sub(self.rows().max(1))
    }

    pub fn scrollbar(&self, count: usize, offset: usize) -> Option<FileScrollbar> {
        let track = self.scroll_track?;
        let total = count.div_ceil(self.columns);
        let max_row = self.max_scroll_row(count);

        if max_row == 0 {
            return None;
        }

        let minimum = if track.height >= 4 { 2 } else { 1 };
        let height = (usize::from(track.height) * self.rows() / total)
            .max(minimum)
            .min(usize::from(track.height - 1)) as u16;

        let row = (offset / self.columns).min(max_row);
        let position = scale(row, max_row, usize::from(track.height - height));
        let thumb = Rect::new(track.x, track.y + position as u16, 1, height);

        Some(FileScrollbar {
            track,
            thumb,
            max_row,
        })
    }
}

impl Panel {
    pub fn scroll_to(&mut self, row: usize, layout: &ItemLayout) {
        if self.loading {
            return;
        }

        self.manual_scroll = true;
        let offset = row.min(layout.max_scroll_row(self.entries.len())) * layout.columns;
        *self.selection.offset_mut() = offset;
    }

    pub fn scroll_by(&mut self, rows: isize, layout: &ItemLayout) {
        let row = self.selection.offset() / layout.columns;
        self.scroll_to(row.saturating_add_signed(rows), layout);
    }
}
