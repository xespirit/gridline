use ratatui::{Frame, layout::Rect, style::Style, text::Line, widgets::Paragraph};

use crate::{
    desktop::EDITOR_MENU,
    editor::{Editor, Search, SearchAction},
};

use super::{
    ACCENT, BACKGROUND, BAR, BLUE_LIGHT, MUTED, PANEL, SELECTION, TEXT, accent, editor_body,
    human_size, render_toolbar, style,
};

/// One geometry source for document rendering, search fields, buttons, and mouse hits.
pub struct EditorSearchLayout {
    pub text: Rect,
    pub query: Rect,
    pub replacement: Rect,
    pub status: Rect,
    pub buttons: Vec<(Rect, &'static str, SearchAction)>,
}

impl EditorSearchLayout {
    pub fn new(area: Rect, search: &Search) -> Self {
        let body = editor_body(area);
        let height = if search.visible {
            (3 + u16::from(search.replacing)).min(body.height)
        } else {
            0
        };

        let text = Rect::new(body.x, body.y, body.width, body.height - height);
        let top = text.bottom();
        let label = body.width.min(9);
        let field = |row: u16| {
            Rect::new(
                body.x + label,
                top.saturating_add(row).min(body.bottom()),
                body.width - label,
                u16::from(row < height),
            )
        };

        let query = field(0);
        let replacement = if search.replacing {
            field(1)
        } else {
            Rect::default()
        };
        let controls = 1 + u16::from(search.replacing);
        let status = Rect::new(
            body.x,
            top.saturating_add(controls + 1).min(body.bottom()),
            body.width,
            u16::from(controls + 1 < height),
        );
        let mut buttons = Vec::new();
        let mut x = body.x;

        if controls < height {
            for (label, action) in [
                ("Next", SearchAction::Next),
                ("Prev", SearchAction::Previous),
                ("Replace", SearchAction::ReplaceOne),
                ("Replace all", SearchAction::ReplaceAll),
                ("Close", SearchAction::Close),
            ] {
                if !search.replacing
                    && matches!(action, SearchAction::ReplaceOne | SearchAction::ReplaceAll)
                {
                    continue;
                }

                let width = label.len() as u16 + 4;

                if x.saturating_add(width) > body.right() {
                    break;
                }

                buttons.push((Rect::new(x, top + controls, width, 1), label, action));
                x = x.saturating_add(width + 1);
            }
        }

        Self {
            text,
            query,
            replacement,
            status,
            buttons,
        }
    }
}

fn render_search(frame: &mut Frame, area: Rect, editor: &mut Editor, focused: bool, overlay: bool) {
    if !editor.search.visible {
        return;
    }

    let layout = EditorSearchLayout::new(area, &editor.search);

    for (rect, label, replacement) in [
        (layout.query, " Find:", false),
        (layout.replacement, " Replace:", true),
    ] {
        if rect.height == 0 {
            continue;
        }

        let body = editor_body(area);
        frame.render_widget(
            Paragraph::new(label).style(Style::default().fg(ACCENT).bg(BAR)),
            Rect::new(body.x, rect.y, rect.x - body.x, 1),
        );
        let active = focused && !overlay && editor.search.replacement_focused == replacement;
        let field = if replacement {
            &mut editor.search.replacement
        } else {
            &mut editor.search.query
        };

        field.set_style(Style::default().fg(TEXT).bg(BAR));
        field.set_cursor_line_style(Style::default());
        field.set_selection_style(Style::default().bg(SELECTION));
        field.set_cursor_style(if active {
            Style::default().fg(BACKGROUND).bg(ACCENT)
        } else {
            Style::default()
        });
        frame.render_widget(&*field, rect);
    }

    for (rect, label, _) in layout.buttons {
        frame.render_widget(Paragraph::new(format!("[ {label} ]")).style(accent()), rect);
    }

    frame.render_widget(
        Paragraph::new(editor.search.status.as_str()).style(Style::default().fg(MUTED)),
        layout.status,
    );
}

pub(super) fn render_editor(
    frame: &mut Frame,
    area: Rect,
    editor: &mut Editor,
    focused: bool,
    overlay: bool,
    menu: Option<usize>,
) {
    let body = EditorSearchLayout::new(area, &editor.search).text;
    let read_only = editor.read_only();
    editor.viewport_rows = usize::from(body.height.saturating_sub(u16::from(read_only))).max(1);
    editor.text.set_style(style());
    editor
        .text
        .set_cursor_line_style(Style::default().bg(if focused { BAR } else { PANEL }));
    editor
        .text
        .set_cursor_style(if focused && !overlay && !editor.search.visible {
            Style::default().bg(ACCENT).fg(BACKGROUND)
        } else {
            style()
        });
    editor
        .text
        .set_selection_style(Style::default().bg(SELECTION));
    editor
        .text
        .set_search_style(Style::default().fg(ACCENT).bg(SELECTION));

    if editor.loading {
        frame.render_widget(Paragraph::new(" Loading text…").style(accent()), body);
    } else if let Some(paged) = &mut editor.paged {
        paged.set_viewport(editor.viewport_rows);

        let percent = if paged.size == 0 {
            0
        } else {
            u128::from(paged.start) * 100 / u128::from(paged.size)
        };

        let status = format!(
            " READ ONLY | {} | {percent}% | Home/End | PageUp/PageDown{}",
            human_size(paged.size),
            if paged.loading { " | loading" } else { "" }
        );

        frame.render_widget(
            Paragraph::new(status).style(Style::default().fg(BLUE_LIGHT).bg(BAR)),
            Rect::new(body.x, body.y, body.width, body.height.min(1)),
        );

        let rows = body.height.saturating_sub(1);
        let lines: Vec<_> = paged
            .lines
            .iter()
            .skip(paged.row)
            .take(usize::from(rows))
            .map(|line| Line::from(line.as_str()))
            .collect();

        frame.render_widget(
            Paragraph::new(lines)
                .style(style())
                .scroll((0, paged.column)),
            Rect::new(body.x, body.y.saturating_add(1), body.width, rows),
        );
    } else {
        frame.render_widget(&editor.text, body);
    }

    render_search(frame, area, editor, focused, overlay);
    render_toolbar(frame, area, EDITOR_MENU, editor.saving || read_only, menu);
}
