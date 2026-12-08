use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Style},
    widgets::Paragraph,
};

use crate::{
    files::{Entry, FileKind},
    theme::{MUTED, TEXT},
    ui::icons::{
        DOCUMENT_ICON, FOLDER_COLOR, FOLDER_ICON, ICON_HEIGHT, SOURCE_COLOR, TERMINAL_COLOR,
        TERMINAL_ICON,
    },
};

pub(super) fn file_color(kind: FileKind) -> Color {
    match kind {
        FileKind::Parent => MUTED,
        FileKind::Directory => FOLDER_COLOR,
        FileKind::Executable => TERMINAL_COLOR,
        FileKind::Text => TEXT,
        FileKind::Code => SOURCE_COLOR,
        FileKind::Config => Color::Rgb(146, 157, 235),
        FileKind::Image => Color::Rgb(210, 153, 189),
        FileKind::Archive => Color::Rgb(211, 181, 126),
        FileKind::File => TEXT,
    }
}

pub(super) fn file_marker(entry: &Entry) -> &'static str {
    match entry.kind() {
        FileKind::Parent => "↰ ",
        FileKind::Directory => "▸ ",
        FileKind::Executable => ">_",
        FileKind::Text => "≡ ",
        FileKind::Config => "∷ ",
        FileKind::Image => "◇ ",
        FileKind::Archive => "╫ ",
        FileKind::File => "· ",
        FileKind::Code => {
            let extension = entry
                .path
                .extension()
                .and_then(|extension| extension.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();

            match extension.as_str() {
                "rs" => "rs",
                "py" => "py",
                "js" | "jsx" => "js",
                "ts" | "tsx" => "ts",
                "go" => "go",
                "c" | "h" => "c ",
                "cpp" | "hpp" => "c+",
                "java" => "jv",
                "sh" | "bash" | "zsh" => "sh",
                "html" => "<>",
                "css" => "##",
                "sql" => "db",
                "lua" => "lu",
                "rb" => "rb",
                _ => match entry.name.to_string_lossy().to_ascii_lowercase().as_str() {
                    "dockerfile" => "dk",
                    "makefile" => "mk",
                    _ => "{}",
                },
            }
        }
    }
}

pub(super) fn render_icon(frame: &mut Frame, cell: Rect, entry: &Entry) {
    let kind = entry.kind();
    let code = if kind == FileKind::Code {
        format!("╭───┬╮\n│   ╰┤\n│ {} │\n╰────╯", file_marker(entry))
    } else {
        String::new()
    };

    let outline = match kind {
        FileKind::Parent => "↰ up",
        FileKind::Directory => FOLDER_ICON,
        FileKind::Executable => TERMINAL_ICON,
        FileKind::Text => DOCUMENT_ICON,
        FileKind::Code => code.as_str(),
        FileKind::Config => "╭──────╮\n│ ─┼── │\n│ ──┼─ │\n╰──────╯",
        FileKind::Image => "╭──────╮\n│ ·  ○ │\n│ ╱╲╱╲ │\n╰──────╯",
        FileKind::Archive => "╭──┬──╮\n│  ╫  │\n├──╫──┤\n╰─────╯",
        FileKind::File => "╭───┬╮\n│   ╰┤\n│    │\n╰────╯",
    };

    let area = if kind == FileKind::Parent {
        Rect::new(cell.x, cell.y + 1, cell.width, 1)
    } else {
        Rect::new(cell.x, cell.y, cell.width, ICON_HEIGHT)
    };

    frame.render_widget(
        Paragraph::new(outline)
            .alignment(Alignment::Center)
            .style(Style::default().fg(file_color(kind))),
        area,
    );
}
