use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Position, Rect};

use super::{Command, Desktop};
use crate::geometry;

const TILE_WIDTH: u16 = 16;
const TILE_HEIGHT: u16 =
    crate::ui::ICON_HEIGHT + DesktopIconLayout::LABEL_GAP + DesktopIconLayout::LABEL_HEIGHT;
const MIN_OUTLINE_WIDTH: u16 = 10;
const MARGIN_X: u16 = 2;
const MARGIN_Y: u16 = 1;
const COLUMN_GAP: u16 = 2;
const ROW_GAP: u16 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DesktopLauncher {
    #[default]
    Files,
    Terminal,
    Editor,
}

impl DesktopLauncher {
    pub const ALL: [Self; 3] = [Self::Files, Self::Terminal, Self::Editor];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Files => "File Manager",
            Self::Terminal => "Terminal",
            Self::Editor => "Text Editor",
        }
    }

    pub const fn command(self) -> Command {
        match self {
            Self::Files => Command::Files,
            Self::Terminal => Command::Terminal,
            Self::Editor => Command::Editor,
        }
    }
}

/// Shared by drawing, keyboard navigation, and background mouse hit testing.
pub struct DesktopIconLayout {
    pub items: Vec<(DesktopLauncher, Rect)>,
    pub rows: usize,
    pub compact: bool,
}

impl DesktopIconLayout {
    pub const LABEL_GAP: u16 = 1;
    pub const LABEL_HEIGHT: u16 = 2;

    pub fn new(workspace: Rect) -> Self {
        if workspace.width <= 1 {
            return Self {
                items: Vec::new(),
                rows: 0,
                compact: true,
            };
        }

        let margin_x = if workspace.width >= TILE_WIDTH + MARGIN_X * 2 {
            MARGIN_X
        } else {
            0
        };
        let margin_y = if workspace.height >= TILE_HEIGHT + MARGIN_Y * 2 {
            MARGIN_Y
        } else {
            0
        };
        let area = Rect::new(
            workspace.x + margin_x,
            workspace.y + margin_y,
            workspace.width.saturating_sub(margin_x * 2),
            workspace.height.saturating_sub(margin_y * 2),
        );
        let mut layout = Self::grid(area, false);

        if layout
            .items
            .first()
            .is_none_or(|(_, cell)| cell.width < MIN_OUTLINE_WIDTH || cell.height < TILE_HEIGHT)
        {
            layout = Self::grid(area, true);
        }

        layout
    }

    fn grid(area: Rect, compact: bool) -> Self {
        if area.is_empty() {
            return Self {
                items: Vec::new(),
                rows: 0,
                compact,
            };
        }

        let height = if compact {
            1
        } else {
            TILE_HEIGHT.min(area.height)
        };
        let row_gap = if compact { 0 } else { ROW_GAP };
        let rows = usize::from(area.height.saturating_add(row_gap) / (height + row_gap))
            .min(DesktopLauncher::ALL.len())
            .max(1);
        let columns = DesktopLauncher::ALL
            .len()
            .div_ceil(rows)
            .min(usize::from(area.width));
        let gap = COLUMN_GAP.min(
            area.width.saturating_sub(columns as u16) / (columns.saturating_sub(1) as u16).max(1),
        );
        let width = ((area.width - gap * (columns - 1) as u16) / columns as u16).min(TILE_WIDTH);
        let items = DesktopLauncher::ALL
            .into_iter()
            .take(rows * columns)
            .enumerate()
            .map(|(index, launcher)| {
                let column = index / rows;
                let row = index % rows;

                (
                    launcher,
                    Rect::new(
                        area.x + column as u16 * (width + gap),
                        area.y + row as u16 * (height + row_gap),
                        width,
                        height,
                    ),
                )
            })
            .collect();

        Self {
            items,
            rows,
            compact,
        }
    }

    pub fn hit(&self, point: Position) -> Option<DesktopLauncher> {
        self.items
            .iter()
            .find(|(_, rect)| rect.contains(point))
            .map(|(launcher, _)| *launcher)
    }

    fn navigate(&self, selected: Option<DesktopLauncher>, key: KeyCode) -> Option<DesktopLauncher> {
        if self.items.is_empty() {
            return None;
        }

        let last = self.items.len() - 1;
        let index = selected.and_then(|selected| {
            self.items
                .iter()
                .position(|(launcher, _)| *launcher == selected)
        });

        let Some(index) = index else {
            return match key {
                KeyCode::End | KeyCode::BackTab => Some(self.items[last].0),
                KeyCode::Home
                | KeyCode::Tab
                | KeyCode::Up
                | KeyCode::Down
                | KeyCode::Left
                | KeyCode::Right => Some(self.items[0].0),
                _ => None,
            };
        };

        let next = match key {
            KeyCode::Tab => (index + 1) % self.items.len(),
            KeyCode::BackTab => (index + last) % self.items.len(),
            KeyCode::Home => 0,
            KeyCode::End => last,
            KeyCode::Up if index % self.rows > 0 => index - 1,
            KeyCode::Down if index % self.rows + 1 < self.rows => (index + 1).min(last),
            KeyCode::Left if index >= self.rows => index - self.rows,
            KeyCode::Right if (index / self.rows + 1) * self.rows <= last => {
                (index + self.rows).min(last)
            }

            KeyCode::Left | KeyCode::Right => index,
            KeyCode::Up | KeyCode::Down => index,
            _ => return None,
        };

        Some(self.items[next].0)
    }
}

impl Desktop {
    pub(super) fn desktop_icon_key(&mut self, key: KeyEvent) {
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return;
        }

        let layout = DesktopIconLayout::new(geometry::workspace(self.area));

        if key.code == KeyCode::Esc {
            self.desktop_selection = None;

            return;
        }

        if key.code == KeyCode::Enter {
            if let Some(selected) = self.desktop_selection
                && layout
                    .items
                    .iter()
                    .any(|(launcher, _)| *launcher == selected)
            {
                self.command(selected.command());
            }
        } else if let Some(selected) = layout.navigate(self.desktop_selection, key.code) {
            self.desktop_selection = Some(selected);
        }
    }

    pub(super) fn desktop_icon_click(&mut self, point: Position, now: Instant) {
        let previous = self.desktop_click.take();

        if !geometry::workspace(self.area).contains(point) {
            return;
        }

        self.focused = None;
        self.prefix = false;
        self.clear_clicks();

        if let Some(launcher) = DesktopIconLayout::new(geometry::workspace(self.area)).hit(point) {
            let double = self.desktop_selection == Some(launcher)
                && previous.is_some_and(|(last, time)| {
                    last == launcher
                        && now.saturating_duration_since(time) <= crate::DOUBLE_CLICK_INTERVAL
                });

            self.desktop_selection = Some(launcher);

            if double {
                self.command(launcher.command());
            } else {
                self.desktop_click = Some((launcher, now));
            }
        } else {
            self.desktop_selection = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{DOUBLE_CLICK_INTERVAL, desktop::App};

    #[test]
    fn double_click_requires_the_same_icon_within_the_shared_interval() {
        for delay in [
            Duration::ZERO,
            DOUBLE_CLICK_INTERVAL,
            DOUBLE_CLICK_INTERVAL + Duration::from_nanos(1),
        ] {
            let mut desktop = Desktop::with_area(".".into(), false, Rect::new(0, 0, 120, 40));
            let layout = DesktopIconLayout::new(geometry::workspace(desktop.area));
            let point = |launcher| {
                let area = layout
                    .items
                    .iter()
                    .find(|(item, _)| *item == launcher)
                    .unwrap()
                    .1;

                Position::new(area.x, area.y)
            };
            let now = Instant::now();

            desktop.desktop_icon_click(point(DesktopLauncher::Files), now);
            desktop.desktop_icon_click(point(DesktopLauncher::Editor), now);
            assert!(
                desktop.apps.is_empty(),
                "clicks on different icons only select"
            );
            desktop.desktop_icon_click(point(DesktopLauncher::Editor), now + delay);
            assert_eq!(
                desktop.apps.len(),
                usize::from(delay <= DOUBLE_CLICK_INTERVAL)
            );

            if desktop.apps.is_empty() {
                desktop.desktop_icon_click(point(DesktopLauncher::Editor), now + delay);
            }

            assert_eq!(desktop.apps.len(), 1);
            assert!(matches!(desktop.apps.values().next(), Some(App::Editor(_))));
        }
    }
}
