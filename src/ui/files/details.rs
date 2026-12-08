use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::{List, ListItem},
};

use crate::files::{Entry, Panel};

use super::{
    FILE_CURSOR, FILE_CURSOR_SPACING, fit,
    icons::{file_color, file_marker},
    name,
};
use crate::ui::{ACCENT, MUTED, SELECTION, TEXT, human_size};

struct Columns {
    name: usize,
    size: usize,
    modified: usize,
    permissions: usize,
}

impl Columns {
    fn new(width: u16) -> Self {
        let width = usize::from(width.saturating_sub(2));
        let size = if width >= 18 { 8 } else { 0 };
        let modified = if width >= 40 { 18 } else { 0 };
        let permissions = if width >= 56 { 12 } else { 0 };

        Self {
            name: width - size - modified - permissions,
            size,
            modified,
            permissions,
        }
    }

    fn row(&self, entry: &Entry) -> Line<'static> {
        let kind = entry.kind();
        let marker = format!("{} ", file_marker(entry));

        let color = file_color(kind);
        let label = name(entry);
        let mut spans = vec![
            Span::styled(fit(&marker, self.name.min(3)), Style::default().fg(color)),
            field(&label, self.name.saturating_sub(3), color, false),
        ];

        let size = if entry.parent {
            "-".into()
        } else if entry.directory {
            "<DIR>".into()
        } else {
            human_size(entry.size)
        };

        spans.push(field(&size, self.size, MUTED, true));
        spans.push(field(&entry.modified, self.modified, MUTED, false));
        spans.push(field(&entry.permissions, self.permissions, MUTED, false));

        Line::from(spans)
    }
}

/// Each metadata field includes a two-cell gutter; names keep all remaining room.
fn field(value: &str, width: usize, color: Color, right: bool) -> Span<'static> {
    if width == 0 {
        return Span::raw("");
    }

    let content = fit(value, width.saturating_sub(2));
    let padding = width.saturating_sub(Line::from(content.as_str()).width());
    let text = if right {
        format!("{}{content}  ", " ".repeat(padding.saturating_sub(2)))
    } else {
        format!("{content}{}", " ".repeat(padding))
    };

    Span::styled(text, Style::default().fg(color))
}

pub(super) fn details_header(width: u16) -> Line<'static> {
    let columns = Columns::new(width);

    Line::from(vec![
        Span::raw("  "),
        field("Name", columns.name, TEXT, false),
        field("Size", columns.size, MUTED, true),
        field("Modified UTC", columns.modified, MUTED, false),
        field("Mode", columns.permissions, MUTED, false),
    ])
}

pub(super) fn render_details(frame: &mut Frame, area: Rect, panel: &mut Panel, active: bool) {
    let columns = Columns::new(area.width);
    let offset = panel.selection.offset();
    let entries: Vec<_> = panel
        .entries
        .iter()
        .enumerate()
        .skip(offset)
        .take(usize::from(area.height))
        .map(|(index, entry)| {
            let style = if panel.selection_visible(active) && panel.is_selected(index) {
                Style::default().bg(SELECTION)
            } else {
                Style::default()
            };

            ListItem::new(columns.row(entry)).style(style)
        })
        .collect();

    let list = List::new(entries)
        .style(Style::default().fg(TEXT))
        .highlight_spacing(ratatui::widgets::HighlightSpacing::Always)
        .highlight_symbol(if active {
            FILE_CURSOR
        } else {
            FILE_CURSOR_SPACING
        });

    let selected = panel
        .selection
        .selected()
        .and_then(|index| index.checked_sub(offset));
    let mut visible = ratatui::widgets::ListState::default()
        .with_selected(selected.filter(|index| *index < usize::from(area.height)));
    frame.render_stateful_widget(list, area, &mut visible);

    if active && let Some(index) = panel.selection.selected() {
        let offset = panel.selection.offset();

        if index >= offset && index - offset < usize::from(area.height) && area.width > 0 {
            let marker = (area.x, area.y + (index - offset) as u16);
            frame.buffer_mut()[marker].set_fg(ACCENT);
        }
    }
}
