use ratatui::layout::Rect;

mod resize;

pub use resize::{
    ResizeEdges, Split, SplitAxis, resize_bounds, resize_split, scale_rect, split_at,
};

pub const MIN_WINDOW_WIDTH: u16 = 24;
pub const MIN_WINDOW_HEIGHT: u16 = 8;
pub const DESKTOP_BAR_HEIGHT: u16 = 3;
pub const WINDOW_TITLE_HEIGHT: u16 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    Commander,
    Editing,
    Dashboard,
    Grid,
    #[default]
    Floating,
}

impl Layout {
    pub fn name(self) -> &'static str {
        match self {
            Self::Commander => "COMMANDER",
            Self::Editing => "EDITING",
            Self::Dashboard => "DASHBOARD",
            Self::Grid => "GRID",
            Self::Floating => "DESKTOP",
        }
    }
}

pub fn workspace(area: Rect) -> Rect {
    let top = DESKTOP_BAR_HEIGHT.min(area.height);

    Rect::new(
        area.x,
        area.y.saturating_add(top),
        area.width,
        area.height.saturating_sub(top + 2),
    )
}

pub fn content(rect: Rect) -> Rect {
    Rect::new(
        rect.x.saturating_add(1),
        rect.y.saturating_add(WINDOW_TITLE_HEIGHT.min(rect.height)),
        rect.width.saturating_sub(2),
        rect.height.saturating_sub(WINDOW_TITLE_HEIGHT + 1),
    )
}

pub fn clamp(rect: Rect, area: Rect) -> Rect {
    let width = rect.width.max(MIN_WINDOW_WIDTH).min(area.width);
    let height = rect.height.max(MIN_WINDOW_HEIGHT).min(area.height);

    Rect::new(
        rect.x
            .clamp(area.x, area.right().saturating_sub(width).max(area.x)),
        rect.y
            .clamp(area.y, area.bottom().saturating_sub(height).max(area.y)),
        width,
        height,
    )
}

pub fn cascade(area: Rect, index: usize) -> Rect {
    let offset = (index % 5) as u16 * 3;

    clamp(
        Rect::new(
            area.x.saturating_add(3 + offset),
            area.y.saturating_add(1 + offset / 2),
            area.width * 3 / 4,
            area.height * 3 / 4,
        ),
        area,
    )
}

pub fn centered(area: Rect) -> Rect {
    let width = (u32::from(area.width) * 3 / 4) as u16;
    let height = (u32::from(area.height) * 3 / 4) as u16;
    let rect = clamp(Rect::new(area.x, area.y, width, height), area);

    Rect::new(
        area.x + (area.width - rect.width) / 2,
        area.y + (area.height - rect.height) / 2,
        rect.width,
        rect.height,
    )
}

/// The caller puts the primary app first. Geometry never owns an app or process.
pub fn tiled(area: Rect, layout: Layout, count: usize) -> Vec<Rect> {
    if count == 0 {
        return Vec::new();
    }

    if layout == Layout::Commander {
        let width = commander_width(area);
        let primary = Rect::new(area.x, area.y, width, area.height);
        let right = Rect::new(area.x + width, area.y, area.width - width, area.height);
        let mut rectangles = vec![primary];
        rectangles.extend(rows(right, count - 1));

        return rectangles;
    }

    if count == 1 {
        return vec![area];
    }

    if layout == Layout::Grid {
        let columns = (count as f64).sqrt().ceil() as usize;
        let rows = count.div_ceil(columns);

        return (0..count)
            .map(|i| {
                let row = i / columns;
                let in_row = columns.min(count - row * columns);
                let top = area.height as usize * row / rows;
                let bottom = area.height as usize * (row + 1) / rows;
                let left = area.width as usize * (i % columns) / in_row;
                let right = area.width as usize * (i % columns + 1) / in_row;

                Rect::new(
                    area.x + left as u16,
                    area.y + top as u16,
                    (right - left) as u16,
                    (bottom - top) as u16,
                )
            })
            .collect();
    }

    let mut rectangles = Vec::with_capacity(count);

    if layout == Layout::Editing {
        let width = area.width * 3 / 10;
        rectangles.push(Rect::new(area.x, area.y, width, area.height));

        let right = Rect::new(area.x + width, area.y, area.width - width, area.height);
        let height = if count == 2 {
            right.height
        } else {
            right.height * 2 / 3
        };

        rectangles.push(Rect::new(right.x, right.y, right.width, height));

        if count > 2 {
            rectangles.extend(columns(
                Rect::new(
                    right.x,
                    right.y + height,
                    right.width,
                    right.height - height,
                ),
                count - 2,
            ));
        }
    } else {
        let height = area.height * 2 / 3;
        rectangles.push(Rect::new(area.x, area.y, area.width, height));
        rectangles.extend(columns(
            Rect::new(area.x, area.y + height, area.width, area.height - height),
            count - 1,
        ));
    }

    rectangles
}

fn columns(area: Rect, count: usize) -> Vec<Rect> {
    (0..count)
        .map(|i| {
            let left = area.width as usize * i / count;
            let right = area.width as usize * (i + 1) / count;

            Rect::new(
                area.x + left as u16,
                area.y,
                (right - left) as u16,
                area.height,
            )
        })
        .collect()
}

pub fn commander_width(area: Rect) -> u16 {
    (u32::from(area.width) * 3 / 5) as u16
}

fn rows(area: Rect, count: usize) -> Vec<Rect> {
    (0..count)
        .map(|index| {
            let top = area.height as usize * index / count;
            let bottom = area.height as usize * (index + 1) / count;

            Rect::new(
                area.x,
                area.y + top as u16,
                area.width,
                (bottom - top) as u16,
            )
        })
        .collect()
}
