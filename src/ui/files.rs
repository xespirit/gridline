use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph, Wrap},
};
use ratatui_textarea::TextArea;

use crate::{
    desktop::FILES_MENU,
    files::{Entry, FileView, Files, ItemLayout},
};

use super::{
    ACCENT, BACKGROUND, BAR, BLUE_MUTED, BORDER, MUTED, PANEL, SELECTION, TEXT, TITLE_ACTIVE,
    blue_shade, file_entries, file_panels, file_path_field, fit, icons::ICON_HEIGHT,
    render_toolbar, style,
};

mod details;
mod icons;

use details::{details_header, render_details};
use icons::{file_color, render_icon};

const FILE_CURSOR: &str = "› ";
const FILE_CURSOR_SPACING: &str = "  ";
const PANE_LABELS: [&str; 2] = [" L ", " R "];
const LOADING_INDICATOR: &str = "↻ ";

fn name(entry: &Entry) -> String {
    entry
        .name
        .to_string_lossy()
        .chars()
        .map(|character| {
            if character.is_control() {
                '�'
            } else {
                character
            }
        })
        .collect()
}

fn path_tail(path: &str, width: usize) -> String {
    if Line::from(path).width() <= width {
        return path.to_owned();
    }

    if width < 2 {
        return fit(path, width);
    }

    let mut tail = Vec::new();
    let mut used = 1;

    for character in path.chars().rev() {
        let size = Line::from(character.to_string()).width();

        if used + size > width {
            break;
        }

        tail.push(character);
        used += size;
    }

    format!("…{}", tail.into_iter().rev().collect::<String>())
}

fn render_icons(frame: &mut Frame, panel: &crate::files::Panel, active: bool, layout: &ItemLayout) {
    let offset = panel.selection.offset();
    let end = panel
        .entries
        .len()
        .min(offset + layout.columns * layout.rows());

    for index in offset..end {
        let Some(cell) = layout.cell(index, offset) else {
            continue;
        };

        let entry = &panel.entries[index];
        let selected = panel.selection_visible(active) && panel.is_selected(index);

        if selected {
            frame.render_widget(Block::default().style(Style::default().bg(SELECTION)), cell);
        }

        render_icon(frame, cell, entry);

        if active && !selected && panel.selection.selected() == Some(index) {
            frame.render_widget(
                Paragraph::new(FILE_CURSOR).style(Style::default().fg(ACCENT)),
                cell,
            );
        }

        let label = Rect::new(
            cell.x.saturating_add(1),
            cell.y + ICON_HEIGHT,
            cell.width.saturating_sub(2),
            2,
        );

        frame.render_widget(
            Paragraph::new(name(entry))
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: false })
                .style(Style::default().fg(file_color(entry.kind()))),
            label,
        );
    }
}

fn render_path_input(
    frame: &mut Frame,
    area: Rect,
    input: &mut TextArea<'_>,
    style: Style,
    focused: bool,
) {
    input.set_style(style);
    input.set_cursor_line_style(Style::default());
    input.set_cursor_style(if focused {
        Style::default().fg(BACKGROUND).bg(ACCENT)
    } else {
        style
    });
    input.set_selection_style(Style::default().fg(TEXT).bg(SELECTION));
    frame.render_widget(Clear, area);
    frame.render_widget(Block::default().style(style), area);
    frame.render_widget(&*input, area);

    // Starting inside a wide character can clip the caret at the opposite edge.
    let (_, offset) = input.scroll_offset();
    let mut column = 0;

    for character in input.lines()[0].chars() {
        let next = column + Line::from(character.to_string()).width();

        if column < usize::from(offset) && usize::from(offset) < next {
            input.scroll((0, (next - usize::from(offset)) as i16));
            frame.render_widget(Clear, area);
            frame.render_widget(Block::default().style(style), area);
            frame.render_widget(&*input, area);
            break;
        }

        if column >= usize::from(offset) {
            break;
        }

        column = next;
    }
}

pub(super) fn render_files(
    frame: &mut Frame,
    area: Rect,
    files: &mut Files,
    focused: bool,
    menu: Option<usize>,
    interactive: bool,
) {
    if area.height < super::APP_MENU_HEIGHT + 2 {
        frame.render_widget(
            Paragraph::new("Enlarge Files to show both panels").style(style()),
            area,
        );

        return;
    }

    let panels = file_panels(area);
    let divider = Rect::new(
        area.x + area.width / 2,
        area.y + super::APP_MENU_HEIGHT.min(area.height),
        u16::from(area.width > 0),
        area.height.saturating_sub(super::APP_MENU_HEIGHT),
    );

    frame.render_widget(
        Paragraph::new("│\n".repeat(divider.height as usize)).style(Style::default().fg(BORDER)),
        divider,
    );

    for (index, panel) in files.panels.iter_mut().enumerate() {
        let rect = panels[index];
        let active = files.active == index && focused;
        let background = if active { TITLE_ACTIVE } else { BAR };
        let path = panel.path.display().to_string();
        let count = panel.selection_count();
        let selected = if count > 1 {
            format!(" [{count} selected]")
        } else {
            String::new()
        };
        let label = PANE_LABELS[index];
        let loading = if panel.loading { LOADING_INDICATOR } else { "" };
        let reserved = Line::from(format!("{label}{loading}{selected}")).width() + 1;
        let heading = Line::from(vec![
            Span::styled(
                label,
                Style::default().fg(if active { ACCENT } else { MUTED }),
            ),
            Span::raw(loading),
            Span::raw(path_tail(
                &path,
                usize::from(rect.width).saturating_sub(reserved),
            )),
            Span::styled(selected, Style::default().fg(ACCENT)),
        ]);

        frame.render_widget(
            Paragraph::new(heading).style(
                Style::default()
                    .fg(if active { TEXT } else { MUTED })
                    .bg(background),
            ),
            Rect::new(rect.x, rect.y, rect.width, 1),
        );

        if let Some(input) = &mut panel.path_input {
            let field_style = Style::default().fg(TEXT).bg(background);
            render_path_input(
                frame,
                file_path_field(rect),
                input,
                field_style,
                active && interactive && !panel.loading,
            );
        }

        let rows = file_entries(rect);
        let layout = ItemLayout::for_entries(rows, panel.view, panel.entries.len());
        panel.ensure_visible(&layout);

        let info = if panel.view == FileView::Details {
            details_header(layout.area.width)
        } else {
            Line::from(format!(
                " {} items / {}",
                panel.entries.len(),
                panel.view.name()
            ))
        };

        frame.render_widget(
            Paragraph::new(info).style(Style::default().fg(MUTED).bg(PANEL)),
            Rect::new(rect.x, rect.y + 1, rect.width, 1),
        );

        for row in 0..rows.height {
            frame.render_widget(
                Block::default().style(Style::default().bg(blue_shade(row, rows.height))),
                Rect::new(rows.x, rows.y + row, rows.width, 1),
            );
        }

        if layout.cell_height > 1 {
            render_icons(frame, panel, active, &layout);
        } else {
            render_details(frame, layout.area, panel, active);
        }

        if let Some(scrollbar) = layout.scrollbar(panel.entries.len(), panel.selection.offset()) {
            let track = "│\n".repeat(usize::from(scrollbar.track.height));
            frame.render_widget(
                Paragraph::new(track).style(Style::default().fg(BORDER).bg(PANEL)),
                scrollbar.track,
            );

            let height = scrollbar.thumb.height;
            let thumb = (0..height)
                .map(|row| match (row, height) {
                    (_, 1) => "┃",
                    (0, _) => "╻",
                    (row, height) if row + 1 == height => "╹",
                    _ => "┃",
                })
                .collect::<Vec<_>>()
                .join("\n");
            frame.render_widget(
                Paragraph::new(thumb).style(
                    Style::default()
                        .fg(if active { ACCENT } else { BLUE_MUTED })
                        .bg(PANEL),
                ),
                scrollbar.thumb,
            );
        }
    }

    render_toolbar(frame, area, FILES_MENU, files.busy, menu);
}
