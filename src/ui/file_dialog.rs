use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin, Rect},
    style::Style,
    widgets::Paragraph,
};

use crate::desktop::FileDialog;

use super::{
    BAR, BLUE_LIGHT, MUTED, SELECTION, accent,
    dialog::{MODAL_BORDER_WIDTH, MODAL_BUTTON_HEIGHT, modal_button_areas, render_modal_border},
    render_modal_button, style,
};

const LABEL_WIDTH: u16 = 6;
const MIN_DIRECTORY_HEIGHT: u16 = 3;
const MIN_BUTTONS_HEIGHT: u16 = 5;
const MIN_STATUS_HEIGHT: u16 = 6;
const MIN_TALL_BUTTONS_HEIGHT: u16 = 8;

pub(crate) struct FileDialogLayout {
    directory: Rect,
    pub(crate) list: Rect,
    pub(crate) field: Rect,
    status: Rect,
    pub(crate) buttons: Vec<(Rect, bool)>,
}

impl FileDialogLayout {
    pub(crate) fn new(rect: Rect) -> Self {
        let inner = rect.inner(Margin::new(MODAL_BORDER_WIDTH, MODAL_BORDER_WIDTH));
        let button_height = match inner.height {
            MIN_TALL_BUTTONS_HEIGHT.. => MODAL_BUTTON_HEIGHT,
            MIN_BUTTONS_HEIGHT.. => 1,
            _ => 0,
        };

        let [directory, list, field, status, buttons] = Layout::vertical([
            Constraint::Length(u16::from(inner.height >= MIN_DIRECTORY_HEIGHT)),
            Constraint::Min(0),
            Constraint::Length(u16::from(inner.height > 1)),
            Constraint::Length(u16::from(inner.height >= MIN_STATUS_HEIGHT)),
            Constraint::Length(button_height),
        ])
        .areas(inner);

        Self {
            directory,
            list,
            field,
            status,
            buttons: modal_button_areas(buttons, if button_height == 0 { 0 } else { 2 })
                .into_iter()
                .enumerate()
                .map(|(index, area)| (area, index == 1))
                .collect(),
        }
    }
}

pub(super) fn render_file_dialog(frame: &mut Frame, dialog: &FileDialog, rect: Rect) {
    let layout = FileDialogLayout::new(rect);
    let (title, label, action) = if dialog.saving() {
        ("Save file as", "Name", "Save / Enter")
    } else {
        ("Open UTF-8 text file", "Path", "Open / Enter")
    };

    render_modal_border(frame, rect, title);
    frame.render_widget(
        Paragraph::new(display_text(&dialog.directory.to_string_lossy())).style(accent()),
        layout.directory,
    );

    let rows = usize::from(layout.list.height);
    let start = dialog.first_visible_row(rows);

    for (row, entry) in dialog.entries.iter().skip(start).take(rows).enumerate() {
        let area = Rect::new(
            layout.list.x,
            layout.list.y + row as u16,
            layout.list.width,
            1,
        );

        let suffix = if entry.directory { "/" } else { "" };
        let name = display_text(&entry.name.to_string_lossy());
        let selected = start + row == dialog.selected && !dialog.editing_path;
        let row_style = if selected {
            style().fg(BLUE_LIGHT).bg(SELECTION)
        } else if entry.directory {
            accent()
        } else {
            style()
        };

        frame.render_widget(
            Paragraph::new(format!(" {name}{suffix}")).style(row_style),
            area,
        );
    }

    if dialog.entries.is_empty() && !dialog.loading() && dialog.message.is_none() {
        frame.render_widget(
            Paragraph::new("No files here").style(style().fg(MUTED)),
            layout.list,
        );
    }

    let label_width = LABEL_WIDTH.min(layout.field.width);
    let field_label = Rect::new(
        layout.field.x,
        layout.field.y,
        label_width,
        layout.field.height,
    );

    let input = Rect::new(
        field_label.right(),
        layout.field.y,
        layout.field.width - label_width,
        layout.field.height,
    );

    frame.render_widget(
        Paragraph::new(format!("{label}:")).style(accent()),
        field_label,
    );

    if dialog.editing_path {
        frame.render_widget(&dialog.input, input);
    } else {
        let value = dialog.input.lines()[0].as_str();
        frame.render_widget(Paragraph::new(value).style(style().bg(BAR)), input);
    }

    let hint = if dialog.loading() {
        "Reading filesystem…"
    } else {
        dialog
            .message
            .as_deref()
            .unwrap_or("↑/↓ Select   Enter Choose   Tab List/Field   Esc Cancel")
    };
    let hint = display_text(hint);

    frame.render_widget(
        Paragraph::new(hint).style(Style::default().fg(MUTED)),
        layout.status,
    );

    for &(area, accept) in &layout.buttons {
        let label = if accept { action } else { "Cancel / Esc" };
        render_modal_button(frame, area, label, accept);
    }
}

fn display_text(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_control() {
                '�'
            } else {
                character
            }
        })
        .collect()
}
