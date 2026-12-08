use ratatui::layout::{Position, Rect};

use super::{MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, clamp};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResizeEdges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl ResizeEdges {
    pub fn at(rect: Rect, point: Position) -> Option<Self> {
        if !rect.contains(point) {
            return None;
        }

        let mut edges = Self {
            left: point.x == rect.x,
            right: point.x == rect.right() - 1,
            top: point.y == rect.y,
            bottom: point.y == rect.bottom() - 1,
        };

        if edges.top || edges.bottom {
            edges.left |= point.x == rect.x.saturating_add(1);
            edges.right |= point.x == rect.right().saturating_sub(2);
        }

        (edges.left || edges.right || edges.top || edges.bottom).then_some(edges)
    }

    pub fn is_corner(self) -> bool {
        (self.left || self.right) && (self.top || self.bottom)
    }
}

pub fn resize_bounds(rect: Rect, area: Rect, edges: ResizeEdges, dx: i32, dy: i32) -> Rect {
    let rect = clamp(rect, area);
    let min_width = i32::from(MIN_WINDOW_WIDTH.min(area.width));
    let min_height = i32::from(MIN_WINDOW_HEIGHT.min(area.height));
    let (mut left, mut right) = (i32::from(rect.x), i32::from(rect.right()));
    let (mut top, mut bottom) = (i32::from(rect.y), i32::from(rect.bottom()));

    if edges.left {
        left = left
            .saturating_add(dx)
            .clamp(i32::from(area.x), right - min_width);
    }

    if edges.right {
        right = right
            .saturating_add(dx)
            .clamp(left + min_width, i32::from(area.right()));
    }

    if edges.top {
        top = top
            .saturating_add(dy)
            .clamp(i32::from(area.y), bottom - min_height);
    }

    if edges.bottom {
        bottom = bottom
            .saturating_add(dy)
            .clamp(top + min_height, i32::from(area.bottom()));
    }

    Rect::new(
        left as u16,
        top as u16,
        (right - left) as u16,
        (bottom - top) as u16,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitAxis {
    Columns,
    Rows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Split {
    pub axis: SplitAxis,
    pub position: u16,
}

pub fn split_at(rectangles: &[Rect], point: Position) -> Option<Split> {
    for first in rectangles
        .iter()
        .filter(|rect| rect.width > 0 && rect.height > 0)
    {
        for second in rectangles
            .iter()
            .filter(|rect| rect.width > 0 && rect.height > 0)
        {
            let shared_y = first.y.max(second.y)..first.bottom().min(second.bottom());
            let shared_x = first.x.max(second.x)..first.right().min(second.right());

            if first.right() == second.x
                && shared_y.contains(&point.y)
                && (point.x == first.right() - 1 || point.x == second.x)
            {
                return Some(Split {
                    axis: SplitAxis::Columns,
                    position: second.x,
                });
            }

            // Either border resizes the divider; the lower title text still moves its window.
            if first.bottom() == second.y
                && shared_x.contains(&point.x)
                && (point.y == first.bottom() - 1 || point.y == second.y)
            {
                return Some(Split {
                    axis: SplitAxis::Rows,
                    position: second.y,
                });
            }
        }
    }

    None
}

pub fn resize_split(rectangles: &[Rect], split: Split, delta: i32) -> Vec<Rect> {
    let (mut minimum, mut maximum) = (i32::MIN, i32::MAX);
    let (mut leading, mut trailing) = (false, false);

    for rect in rectangles {
        let (start, end, length, minimum_size) = match split.axis {
            SplitAxis::Columns => (rect.x, rect.right(), rect.width, MIN_WINDOW_WIDTH),
            SplitAxis::Rows => (rect.y, rect.bottom(), rect.height, MIN_WINDOW_HEIGHT),
        };

        if end == split.position {
            leading = true;
            minimum = minimum.max(i32::from(minimum_size) - i32::from(length));
        }

        if start == split.position {
            trailing = true;
            maximum = maximum.min(i32::from(length) - i32::from(minimum_size));
        }
    }

    if !leading || !trailing || minimum > maximum {
        return rectangles.to_vec();
    }

    let delta = delta.clamp(minimum, maximum);

    rectangles
        .iter()
        .map(|rect| {
            let mut resized = *rect;

            match split.axis {
                SplitAxis::Columns if rect.right() == split.position => {
                    resized.width = (i32::from(rect.width) + delta) as u16
                }

                SplitAxis::Columns if rect.x == split.position => {
                    resized.x = (i32::from(rect.x) + delta) as u16;
                    resized.width = (i32::from(rect.width) - delta) as u16;
                }

                SplitAxis::Rows if rect.bottom() == split.position => {
                    resized.height = (i32::from(rect.height) + delta) as u16
                }

                SplitAxis::Rows if rect.y == split.position => {
                    resized.y = (i32::from(rect.y) + delta) as u16;
                    resized.height = (i32::from(rect.height) - delta) as u16;
                }

                _ => {}
            }

            resized
        })
        .collect()
}

/// Scale boundaries separately so adjacent windows keep sharing the same edge.
pub fn scale_rect(rect: Rect, previous: Rect, current: Rect) -> Rect {
    if previous.width == 0 || previous.height == 0 {
        return clamp(rect, current);
    }

    let column = |x: u16| {
        current.x.saturating_add(
            (u32::from(x.saturating_sub(previous.x)) * u32::from(current.width)
                / u32::from(previous.width)) as u16,
        )
    };

    let row = |y: u16| {
        current.y.saturating_add(
            (u32::from(y.saturating_sub(previous.y)) * u32::from(current.height)
                / u32::from(previous.height)) as u16,
        )
    };

    let (left, right) = (column(rect.x), column(rect.right()));
    let (top, bottom) = (row(rect.y), row(rect.bottom()));

    Rect::new(
        left,
        top,
        right.saturating_sub(left),
        bottom.saturating_sub(top),
    )
}
