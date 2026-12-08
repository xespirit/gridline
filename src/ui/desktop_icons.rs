use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::Style,
    widgets::{Block, Paragraph, Wrap},
};

use super::{
    ACCENT, SELECTION, TEXT,
    icons::{
        EDITOR_ICON, EDITOR_MARKER, FOLDER_COLOR, FOLDER_ICON, FOLDER_MARKER, ICON_HEIGHT,
        SOURCE_COLOR, TERMINAL_COLOR, TERMINAL_ICON, TERMINAL_MARKER,
    },
};
use crate::{
    desktop::{Desktop, DesktopIconLayout, DesktopLauncher},
    geometry,
};

pub(super) const DESKTOP_ICON_HINT: &str = "Arrows / Tab select · Enter or double-click opens";

pub(super) fn render_desktop_icons(frame: &mut Frame, desktop: &Desktop) {
    let layout = DesktopIconLayout::new(geometry::workspace(frame.area()));
    let active = desktop.focused_app().is_none()
        && desktop.menu.is_none()
        && desktop.dialog.is_none()
        && !desktop.has_context_menu()
        && !desktop.is_resizing();

    for (launcher, cell) in layout.items {
        let selected = active && desktop.desktop_selection == Some(launcher);
        let (outline, marker, color) = match launcher {
            DesktopLauncher::Files => (FOLDER_ICON, FOLDER_MARKER, FOLDER_COLOR),
            DesktopLauncher::Terminal => (TERMINAL_ICON, TERMINAL_MARKER, TERMINAL_COLOR),
            DesktopLauncher::Editor => (EDITOR_ICON, EDITOR_MARKER, SOURCE_COLOR),
        };

        if selected {
            frame.render_widget(Block::default().style(Style::default().bg(SELECTION)), cell);
        }

        let label_style = Style::default().fg(if selected { ACCENT } else { TEXT });

        if layout.compact {
            frame.render_widget(
                Paragraph::new(format!("{marker} {}", launcher.label())).style(label_style),
                cell,
            );
        } else {
            frame.render_widget(
                Paragraph::new(outline)
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(color)),
                Rect::new(cell.x, cell.y, cell.width, ICON_HEIGHT),
            );
            frame.render_widget(
                Paragraph::new(launcher.label())
                    .alignment(Alignment::Center)
                    .wrap(Wrap { trim: false })
                    .style(label_style),
                Rect::new(
                    cell.x,
                    cell.y + ICON_HEIGHT + DesktopIconLayout::LABEL_GAP,
                    cell.width,
                    DesktopIconLayout::LABEL_HEIGHT,
                ),
            );
        }
    }
}
