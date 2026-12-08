use ratatui::{
    Frame,
    layout::{Alignment, Margin, Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Gauge, List, ListItem, Padding, Paragraph},
};
use tui_term::widget::{Cursor, PseudoTerminal};

use crate::{
    desktop::{
        App, Command, Desktop, EDITOR_EDIT_MENU, EDITOR_MENU, EDITOR_VIEW_MENU, FILES_EDIT_MENU,
        FILES_GO_MENU, FILES_MENU, FILES_VIEW_MENU, FileContextMenu, FileContextTarget, MENUS,
        Window, WindowId, app_menus, menu_items,
    },
    geometry,
};

mod background;
mod desktop_icons;
mod dialog;
mod editor;
mod file_dialog;
mod files;
mod icons;

use background::{blue_shade, render_background};
use desktop_icons::{DESKTOP_ICON_HINT, render_desktop_icons};
use dialog::render_dialog;
pub use dialog::{
    CONFIRM_DIALOG_SIZE, MODAL_BORDER_WIDTH, MODAL_BUTTON_GAP, MODAL_BUTTON_HEIGHT,
    MODAL_BUTTON_WIDTH, ModalLayout, dialog_buttons, dialog_rect, render_modal_button,
    render_modal_frame,
};

pub use editor::EditorSearchLayout;
use editor::render_editor;
pub(crate) use file_dialog::FileDialogLayout;
use files::render_files;
pub(crate) use icons::ICON_HEIGHT;

use crate::theme::{
    ACCENT, BACKGROUND, BAR, BLUE_LIGHT, BLUE_MUTED, BORDER, CLOCK, MUTED, PANEL, SELECTION, TEXT,
    TITLE_ACTIVE,
};

fn style() -> Style {
    Style::default().fg(TEXT).bg(PANEL)
}
fn accent() -> Style {
    Style::default().fg(ACCENT).bg(PANEL)
}

pub const APP_MENU_HEIGHT: u16 = 1;
pub const HEADER_TEXT_ROW: u16 = geometry::DESKTOP_BAR_HEIGHT / 2;
pub const HEADER_INFO_GAP: u16 = 2;
pub const HEADER_RIGHT_PADDING: u16 = 2;
const MENU_START: u16 = 16;
const MENU_CHECKMARK: char = '✓';
const PERCENTAGE_FIELD_WIDTH: usize = 3;
const FULL_PERCENTAGE: u8 = 100;

pub fn desktop_bar(area: Rect) -> Rect {
    Rect::new(
        area.x,
        area.y,
        area.width,
        geometry::DESKTOP_BAR_HEIGHT.min(area.height),
    )
}

pub fn menu_at(column: u16) -> Option<usize> {
    let mut x = MENU_START;

    for (index, name) in MENUS.iter().enumerate() {
        let width = name.len() as u16 + 4;

        if (x..x + width).contains(&column) {
            return Some(index);
        }

        x += width;
    }

    None
}

pub fn menu_body(rect: Rect) -> Rect {
    rect.inner(ratatui::layout::Margin::new(2, 2))
}

pub fn menu_first(selected: usize, rect: Rect) -> usize {
    selected.saturating_sub(usize::from(menu_body(rect).height).saturating_sub(1))
}

pub fn menu_rect(menu: usize, desktop: &Desktop) -> Rect {
    let area = geometry::workspace(desktop.area);
    let width = 37.min(area.width);
    let height = (menu_items(menu).len() as u16 + 4).min(area.height);
    let mut x = area.x
        + MENU_START
        + MENUS
            .iter()
            .take(menu)
            .map(|name| name.len() as u16 + 4)
            .sum::<u16>();

    let mut y = area.y;

    if menu >= MENUS.len()
        && let Some(window) = desktop
            .windows
            .iter()
            .find(|window| Some(window.id) == desktop.focused)
    {
        let content = geometry::content(window.rect);
        let root = desktop.apps[&window.app].action_menu().unwrap_or(menu);
        let strip = toolbar_area(content, root);
        x = toolbar_buttons(content, root)
            .into_iter()
            .find(|(_, _, action)| *action == ToolbarAction::Menu(menu))
            .map_or(content.x, |(rect, _, _)| rect.x);
        y = strip.bottom();
    }

    Rect::new(
        x.clamp(area.x, area.right().saturating_sub(width)),
        y.clamp(area.y, area.bottom().saturating_sub(height)),
        width,
        height,
    )
}

pub fn task_at(desktop: &Desktop, column: u16) -> Option<WindowId> {
    let mut x = 1;

    for window in &desktop.windows {
        let width = Line::from(task_label(desktop, window)).width() as u16;

        if (x..x + width).contains(&column) {
            return Some(window.id);
        }

        x += width;
    }

    None
}

fn task_label(desktop: &Desktop, window: &Window) -> String {
    let name = desktop.apps[&window.app].name();
    let suffix = if window.minimized { " _ " } else { "   " };

    format!(" {} {name}{suffix} ", window.id.0)
}

pub fn render(frame: &mut Frame, desktop: &mut Desktop) {
    let area = frame.area();

    // Ratatui may notice a new host size before Crossterm delivers its event.
    desktop.resize(area);

    frame.render_widget(
        Block::default().style(Style::default().bg(BACKGROUND).fg(TEXT)),
        area,
    );

    if area.width < 2 || area.height < 4 {
        frame.render_widget(Paragraph::new("Enlarge terminal").style(accent()), area);

        return;
    }

    render_background(frame, desktop);
    render_desktop_icons(frame, desktop);

    let visible = desktop.visible();
    let active_menu = desktop.menu.map(|(menu, _)| menu);
    let resize_hover = desktop.resize_hover();
    let overlay = desktop.dialog.is_some()
        || desktop.menu.is_some()
        || desktop.has_context_menu()
        || desktop.is_resizing();

    for window in &desktop.windows {
        if !visible.contains(&window.id) {
            continue;
        }

        let focused = desktop.focused == Some(window.id);
        let rect = window.rect.intersection(geometry::workspace(area));

        if rect.width < 3 || rect.height < 3 {
            continue;
        }

        frame.render_widget(Clear, rect);

        let drop_highlight = desktop.file_drag_highlight(window.app);

        let app = desktop
            .apps
            .get_mut(&window.app)
            .expect("window owns existing app");

        render_window_frame(frame, rect, app, focused);

        let content = geometry::content(rect);

        match app {
            App::Files(files) => {
                render_files(frame, content, files, focused, active_menu, !overlay);

                if !overlay && let Some(target) = drop_highlight {
                    frame.buffer_mut().set_style(
                        target.intersection(content),
                        Style::default().bg(TITLE_ACTIVE),
                    );
                }
            }

            App::Editor(editor) => {
                render_editor(frame, content, editor, focused, overlay, active_menu)
            }

            App::Terminal(terminal) => {
                let mut cursor = Cursor::default()
                    .style(
                        Style::default()
                            .fg(ACCENT)
                            .bg(PANEL)
                            .remove_modifier(Modifier::REVERSED),
                    )
                    .overlay_style(
                        Style::default()
                            .fg(BACKGROUND)
                            .bg(ACCENT)
                            .remove_modifier(Modifier::REVERSED),
                    );

                if !focused || overlay || terminal.exited || terminal.selection.is_some() {
                    cursor.hide();
                }

                frame.render_widget(
                    PseudoTerminal::new(terminal.parser.screen()).cursor(cursor),
                    content,
                );

                // Default terminal colors follow the native window palette;
                // explicit child colors (Vim themes, shell prompts) remain intact.
                for y in content.y..content.bottom() {
                    for x in content.x..content.right() {
                        let cell = &mut frame.buffer_mut()[(x, y)];

                        if cell.bg == Color::Reset {
                            cell.set_bg(PANEL);
                        }

                        if cell.fg == Color::Reset {
                            cell.set_fg(TEXT);
                        }

                        if terminal.selection.is_some_and(|selection| {
                            selection.contains(ratatui::layout::Position::new(
                                x - content.x,
                                y - content.y,
                            ))
                        }) {
                            cell.set_bg(SELECTION)
                                .set_fg(TEXT)
                                .set_style(Style::default().remove_modifier(Modifier::REVERSED));
                        }
                    }
                }
            }

            App::Dashboard => render_dashboard(frame, content, &desktop.metrics),
        }

        if let Some((id, edges)) = resize_hover
            && id == window.id
        {
            let mut highlight = |x, y| {
                let cell = &mut frame.buffer_mut()[(x, y)];

                if matches!(cell.symbol(), "─" | "│" | "┌" | "┐" | "└" | "┘") {
                    cell.set_fg(ACCENT);
                }
            };

            for x in rect.x..rect.right() {
                if edges.top {
                    highlight(x, rect.y);
                }

                if edges.bottom {
                    highlight(x, rect.bottom() - 1);
                }
            }

            for y in rect.y..rect.bottom() {
                if edges.left {
                    highlight(rect.x, y);
                }

                if edges.right {
                    highlight(rect.right() - 1, y);
                }
            }
        }
    }

    bars(frame, desktop);

    if let Some((menu, selected)) = desktop.menu {
        let rect = menu_rect(menu, desktop);
        frame.render_widget(Clear, rect);

        let items: Vec<_> = menu_items(menu)
            .into_iter()
            .enumerate()
            .skip(menu_first(selected, rect))
            .map(|(index, (label, command))| {
                let enabled = desktop.command_enabled(command);
                let key = command.menu_key().to_ascii_uppercase();
                let checked = match command {
                    Command::SetBackground(background) => Some(desktop.background == background),
                    Command::Arrange(layout) => Some(desktop.layout == layout),
                    _ => None,
                };

                let label = if command == Command::HiddenFiles {
                    let enabled = desktop.focused_app().is_some_and(|id| {
                        matches!(&desktop.apps[&id], App::Files(files) if files.panels[files.active].show_hidden)
                    });

                    format!("[{}] {label}", if enabled { 'x' } else { ' ' })
                } else if let Some(checked) = checked {
                    format!("{} {label}", if checked { MENU_CHECKMARK } else { ' ' })
                } else {
                    label.to_owned()
                };

                let line = Line::from(vec![
                    Span::styled(format!(" {key} "), if enabled {
                        accent().bold()
                    } else {
                        Style::default().fg(MUTED)
                    }),
                    Span::raw(label),
                ]);

                ListItem::new(line).style(if !enabled {
                    Style::default().fg(MUTED).bg(PANEL)
                } else if index == selected {
                    Style::default().bg(SELECTION).fg(TEXT).bold()
                } else {
                    style()
                })
            })
            .collect();

        frame.render_widget(
            List::new(items).block(
                Block::default()
                    .borders(Borders::ALL)
                    .padding(Padding::uniform(1))
                    .border_style(Style::default().fg(BORDER))
                    .title(Line::styled(
                        match menu {
                            FILES_MENU => " Files · File ",
                            FILES_EDIT_MENU => " Files · Edit ",
                            FILES_VIEW_MENU => " Files · View ",
                            FILES_GO_MENU => " Files · Go ",
                            EDITOR_MENU => " Editor · File ",
                            EDITOR_EDIT_MENU => " Editor · Edit ",
                            EDITOR_VIEW_MENU => " Editor · View ",
                            _ => "",
                        },
                        Style::default().fg(MUTED),
                    ))
                    .style(style()),
            ),
            rect,
        );
    }

    if let Some(context) = &desktop.context_menu {
        render_context(frame, area, context);
    }

    if let Some(context) = &desktop.terminal_menu {
        render_terminal_context(frame, area, context, desktop);
    }

    if let Some(dialog) = &desktop.dialog {
        render_dialog(frame, dialog, area, desktop.dialog_accept);
    }
}

pub fn window_buttons(rect: Rect) -> Vec<(Rect, Command, &'static str)> {
    if rect.width < 16 {
        return Vec::new();
    }

    let start = rect.right() - 13;

    [
        (Command::Minimize, " −  "),
        (Command::Maximize, " □  "),
        (Command::Close, " ×  "),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (command, label))| {
        (
            Rect::new(start + index as u16 * 4, rect.y, 4, rect.height.min(1)),
            command,
            label,
        )
    })
    .collect()
}

pub fn window_control_at(rect: Rect, point: Position) -> Option<Command> {
    window_buttons(rect)
        .into_iter()
        .find(|(area, _, _)| area.contains(point))
        .map(|(_, command, _)| command)
}

fn window_heading(rect: Rect, app: &App) -> String {
    let name = if matches!(app, App::Files(_)) {
        "Files".to_owned()
    } else {
        app.title()
    };

    let title = fit(&name, rect.width.saturating_sub(18) as usize);

    format!(" {title} ")
}

fn render_window_frame(frame: &mut Frame, rect: Rect, app: &App, focused: bool) {
    let title_style = Style::default()
        .fg(if focused { BLUE_LIGHT } else { BLUE_MUTED })
        .bg(PANEL)
        .bold();

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(Style::default().fg(if focused { BLUE_MUTED } else { BORDER }))
        .style(style())
        .title(Line::styled(window_heading(rect, app), title_style));

    frame.render_widget(block, rect);

    for (area, _, label) in window_buttons(rect) {
        frame.render_widget(
            Paragraph::new(label).style(Style::default().fg(MUTED).bg(PANEL)),
            Rect::new(area.x, area.y, area.width, 1),
        );
    }
}

fn bars(frame: &mut Frame, desktop: &Desktop) {
    let area = frame.area();
    let header = desktop_bar(area);
    frame.render_widget(Block::default().style(Style::default().bg(BAR)), header);

    let mut menu = vec![Span::styled(
        "  ◈ GRIDLINE    ",
        Style::default().fg(ACCENT).bold(),
    )];

    let mut menu_end = MENU_START;

    for (index, name) in MENUS.iter().enumerate() {
        let width = name.len() as u16 + 4;
        let selected = desktop.menu.is_some_and(|(menu, _)| menu == index);

        if selected {
            let selected_area = Rect::new(
                area.x + menu_end,
                area.y,
                width.min(area.width.saturating_sub(menu_end)),
                header.height,
            );

            frame.render_widget(
                Block::default().style(Style::default().bg(TITLE_ACTIVE)),
                selected_area,
            );
        }

        menu.push(Span::styled(
            format!("  {name}  "),
            Style::default().fg(if selected { BLUE_LIGHT } else { TEXT }),
        ));
        menu_end += width;
    }

    frame.render_widget(
        Paragraph::new(Line::from(menu)),
        Rect::new(area.x, area.y + HEADER_TEXT_ROW, area.width, 1),
    );

    let information_x = menu_end + HEADER_INFO_GAP;
    let available = area
        .width
        .saturating_sub(information_x + HEADER_RIGHT_PADDING);
    let info = system_line(desktop, available);

    if info.width() > 0 {
        frame.render_widget(
            Paragraph::new(info)
                .alignment(Alignment::Right)
                .style(Style::default().fg(MUTED)),
            Rect::new(
                area.x + information_x,
                area.y + HEADER_TEXT_ROW,
                available,
                1,
            ),
        );
    }

    let mut tasks = vec![Span::raw(" ")];

    for window in &desktop.windows {
        let focused = desktop.focused == Some(window.id);
        let label = task_label(desktop, window);
        tasks.push(Span::styled(
            label,
            if focused {
                Style::default().fg(ACCENT).bg(BAR).bold()
            } else {
                Style::default().fg(MUTED).bg(PANEL)
            },
        ));
    }

    frame.render_widget(
        Paragraph::new(Line::from(tasks)).style(style()),
        Rect::new(area.x, area.bottom() - 2, area.width, 1),
    );

    let status = if desktop.is_resizing() {
        " RESIZE · Arrows change size · Shift = 5 cells · Enter applies · Esc cancels".to_owned()
    } else if desktop.prefix {
        " Ctrl+G → [R] resize  [T] terminal  [F] files  [E] editor  [1–5] layout  [?] help"
            .to_owned()
    } else if desktop.focused_app().is_none() {
        format!(
            " {} │ {DESKTOP_ICON_HINT} │ {}",
            desktop.layout.name(),
            desktop.notice
        )
    } else if desktop
        .focused_app()
        .is_some_and(|id| matches!(&desktop.apps[&id], App::Terminal(_)))
    {
        format!(
            " {} │ Alt+drag move │ Ctrl+G C/V copy/paste │ {}",
            desktop.layout.name(),
            desktop.notice
        )
    } else {
        format!(
            " {} │ Alt+drag move │ {} │ Ctrl+G ? help",
            desktop.layout.name(),
            desktop.notice
        )
    };

    frame.render_widget(
        Paragraph::new(status).style(
            Style::default()
                .fg(if desktop.prefix { ACCENT } else { MUTED })
                .bg(BAR),
        ),
        Rect::new(area.x, area.bottom() - 1, area.width, 1),
    );
}

pub fn system_label(desktop: &Desktop, width: u16) -> String {
    system_line(desktop, width).to_string()
}

fn system_line(desktop: &Desktop, width: u16) -> Line<'static> {
    let metrics = &desktop.metrics;
    let clock = desktop.clock();
    let clock_width = Line::from(clock.as_str()).width();

    if clock_width > usize::from(width) {
        return Line::default();
    }

    let identity = if metrics.user.is_empty() {
        metrics.host.clone()
    } else {
        format!("{}@{}", metrics.user, metrics.host)
    };

    let cpu = if metrics.cpu.is_finite() {
        metrics.cpu.clamp(0.0, f32::from(FULL_PERCENTAGE)).round() as u8
    } else {
        0
    };
    let memory = (u128::from(metrics.memory) * u128::from(FULL_PERCENTAGE))
        .checked_div(u128::from(metrics.total))
        .unwrap_or_default()
        .min(u128::from(FULL_PERCENTAGE));
    let prefixes = if metrics.host.is_empty() {
        vec![String::new()]
    } else {
        vec![
            format!(
                "{identity}  {}  CPU {cpu:>width$}%  RAM {memory:>width$}%  ",
                metrics.os,
                width = PERCENTAGE_FIELD_WIDTH
            ),
            format!("{identity}  {}  ", metrics.os),
            format!("{identity}  "),
            String::new(),
        ]
    };
    let prefix = prefixes
        .into_iter()
        .find(|prefix| Line::from(prefix.as_str()).width() + clock_width <= usize::from(width))
        .unwrap_or_default();

    Line::from(vec![
        Span::raw(prefix),
        Span::styled(clock, Style::default().fg(CLOCK).bold()),
    ])
}

pub fn file_panels(area: Rect) -> [Rect; 2] {
    let left = area.width / 2;
    let offset = APP_MENU_HEIGHT.min(area.height);
    let top = area.y + offset;
    let height = area.height.saturating_sub(offset);

    [
        Rect::new(area.x, top, left, height),
        Rect::new(
            area.x + left + u16::from(area.width > 0),
            top,
            area.width.saturating_sub(left + 1),
            height,
        ),
    ]
}

pub fn file_entries(panel: Rect) -> Rect {
    Rect::new(
        panel.x,
        panel.y.saturating_add(2),
        panel.width,
        panel.height.saturating_sub(2),
    )
}

pub fn file_path_field(panel: Rect) -> Rect {
    let prefix = 3.min(panel.width);

    Rect::new(
        panel.x + prefix,
        panel.y,
        panel.width.saturating_sub(prefix + 1),
        panel.height.min(1),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarAction {
    Menu(usize),
    Command(Command),
}

pub fn editor_body(area: Rect) -> Rect {
    let offset = APP_MENU_HEIGHT.min(area.height);

    Rect::new(
        area.x,
        area.y.saturating_add(offset),
        area.width,
        area.height.saturating_sub(offset),
    )
}

pub fn toolbar_area(area: Rect, _menu: usize) -> Rect {
    let height = APP_MENU_HEIGHT.min(area.height);

    Rect::new(area.x, area.y, area.width, height)
}

/// Rendering and mouse activation share the complete padded button rectangles.
pub fn toolbar_buttons(area: Rect, menu: usize) -> Vec<(Rect, &'static str, ToolbarAction)> {
    let strip = toolbar_area(area, menu);

    if strip.height == 0 || strip.width <= 1 {
        return Vec::new();
    }

    let mut buttons = Vec::new();
    let mut x = strip.x + 1;

    for &(label, index) in app_menus(menu).unwrap_or_default() {
        let width = (label.len() as u16 + 4).min(strip.right().saturating_sub(x));

        if width == 0 {
            break;
        }

        buttons.push((
            Rect::new(x, strip.y, width, strip.height),
            label,
            ToolbarAction::Menu(index),
        ));
        x += width;
    }

    let commands = if menu == FILES_MENU {
        vec![
            ("F4 Edit", Command::EditFile),
            ("F5 Copy", Command::CopyFile),
            ("F6 Move", Command::MoveFile),
            ("F7 Mkdir", Command::Mkdir),
            ("F8 Delete", Command::Delete),
        ]
    } else {
        vec![
            ("Ctrl+S Save", Command::Save),
            ("Undo", Command::Undo),
            ("Redo", Command::Redo),
        ]
    };

    for (label, command) in commands {
        let width = label.len() as u16 + 4;

        if x + width > strip.right() {
            break;
        }

        buttons.push((
            Rect::new(x, strip.y, width, strip.height),
            label,
            ToolbarAction::Command(command),
        ));
        x += width;
    }

    buttons
}

fn render_toolbar(
    frame: &mut Frame,
    area: Rect,
    menu: usize,
    busy: bool,
    active_menu: Option<usize>,
) {
    let strip = toolbar_area(area, menu);
    frame.render_widget(Block::default().style(Style::default().bg(BAR)), strip);

    for (rect, label, action) in toolbar_buttons(area, menu) {
        let is_menu = matches!(action, ToolbarAction::Menu(_));
        let selected = matches!(action, ToolbarAction::Menu(index) if Some(index) == active_menu);
        let background = if selected { SELECTION } else { BAR };
        let color = if busy && !is_menu {
            MUTED
        } else if is_menu {
            ACCENT
        } else {
            TEXT
        };

        frame.render_widget(
            Block::default().style(Style::default().bg(background)),
            rect,
        );

        let y = rect.y + u16::from(rect.height >= 3);
        frame.render_widget(
            Paragraph::new(format!("  {label}  ")).style(Style::default().fg(color)),
            Rect::new(rect.x, y, rect.width, u16::from(rect.height > 0)),
        );
    }
}

fn render_dashboard(frame: &mut Frame, area: Rect, metrics: &crate::desktop::Metrics) {
    let horizontal = 2.min(area.width / 4);
    let vertical = u16::from(area.height >= 10 || (3..8).contains(&area.height));
    let body = area.inner(Margin::new(horizontal, vertical));

    if area.height < 8 || body.width < 12 {
        frame.render_widget(
            Paragraph::new(format!(
                "CPU {:.0}%  RAM {}",
                metrics.cpu,
                human_size(metrics.memory)
            ))
            .style(accent()),
            body,
        );

        return;
    }

    let roomy = body.height >= 10;
    let header_height = if roomy { 2 } else { 1 };
    let title = if roomy {
        format!(
            "{}\nLIVE SYSTEM TELEMETRY · uptime {}h {}m",
            metrics.host,
            metrics.uptime / 3600,
            metrics.uptime / 60 % 60
        )
    } else {
        format!(
            "{} · uptime {}h {}m",
            metrics.host,
            metrics.uptime / 3600,
            metrics.uptime / 60 % 60
        )
    };

    frame.render_widget(
        Paragraph::new(title).style(Style::default().fg(BLUE_LIGHT)),
        Rect::new(body.x, body.y, body.width, header_height),
    );

    for (index, label, ratio) in [
        (0, "CPU LOAD".to_owned(), metrics.cpu as f64 / 100.0),
        (
            1,
            if body.width >= 28 {
                format!(
                    "MEMORY · {} / {}",
                    human_size(metrics.memory),
                    human_size(metrics.total)
                )
            } else {
                "MEMORY".into()
            },
            if metrics.total > 0 {
                metrics.memory as f64 / metrics.total as f64
            } else {
                0.0
            },
        ),
    ] {
        frame.render_widget(
            Gauge::default()
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(BORDER))
                        .title_style(Style::default().fg(TEXT).bg(PANEL).bold())
                        .title(format!(" {label} ")),
                )
                .gauge_style(
                    Style::default()
                        .fg(if index == 0 { ACCENT } else { BLUE_LIGHT })
                        .bg(PANEL),
                )
                .ratio(ratio.clamp(0.0, 1.0)),
            Rect::new(
                body.x,
                body.y + header_height + 1 + index * (3 + u16::from(roomy)),
                body.width,
                3,
            ),
        );
    }
}

pub fn human_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1}G", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1}M", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1}K", bytes as f64 / 1024.0)
    } else {
        bytes.to_string()
    }
}

fn fit(text: &str, width: usize) -> String {
    let mut result = String::new();

    for character in text.chars() {
        if Line::from(format!("{result}{character}")).width() > width {
            break;
        }

        result.push(character);
    }

    result
}

pub fn context_menu_rect(area: Rect, context: &FileContextMenu) -> Rect {
    popup_rect(area, context.anchor, context.items.len())
}

pub fn popup_rect(area: Rect, anchor: ratatui::layout::Position, count: usize) -> Rect {
    let area = geometry::workspace(area);
    let width = 35.min(area.width);
    let height = (count as u16 + 4).min(area.height);

    Rect::new(
        anchor.x.clamp(area.x, area.right().saturating_sub(width)),
        anchor.y.clamp(area.y, area.bottom().saturating_sub(height)),
        width,
        height,
    )
}

pub fn context_first(context: &FileContextMenu, rect: Rect) -> usize {
    menu_first(context.selected, rect)
}

fn render_context(frame: &mut Frame, area: Rect, context: &FileContextMenu) {
    let rect = context_menu_rect(area, context);
    let first = context_first(context, rect);
    let title = if matches!(context.target, FileContextTarget::Drop(_)) {
        format!(
            " Drop {} {} ",
            context.targets.len(),
            if context.targets.len() == 1 {
                "item"
            } else {
                "items"
            }
        )
    } else if context.targets.len() > 1 {
        format!(" {} selected items ", context.targets.len())
    } else if matches!(context.target, FileContextTarget::Directory(_)) {
        " Folder actions ".to_owned()
    } else {
        " Item actions ".to_owned()
    };

    let items: Vec<_> = context
        .items
        .iter()
        .enumerate()
        .skip(first)
        .map(|(index, (label, command))| {
            ListItem::new(format!(
                " {}  {label}",
                command.menu_key().to_ascii_uppercase()
            ))
            .style(if index == context.selected {
                Style::default().fg(ACCENT).bg(SELECTION).bold()
            } else {
                style()
            })
        })
        .collect();

    frame.render_widget(Clear, rect);
    frame.render_widget(
        List::new(items).style(style()).block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Plain)
                .padding(Padding::uniform(1))
                .border_style(Style::default().fg(ACCENT))
                .title(title),
        ),
        rect,
    );
}

fn render_terminal_context(
    frame: &mut Frame,
    area: Rect,
    context: &crate::desktop::TerminalContextMenu,
    desktop: &Desktop,
) {
    let rect = popup_rect(area, context.anchor, crate::desktop::TERMINAL_ACTIONS.len());
    let items: Vec<_> = crate::desktop::TERMINAL_ACTIONS.iter().enumerate().map(|(index, (label, command))| {
        let copy = matches!(desktop.apps.get(&context.app), Some(App::Terminal(terminal)) if terminal.selection.is_some());
        let color = if *command == Command::TerminalCopy && !copy { MUTED } else { ACCENT };

        ListItem::new(format!(" {}  {label}", command.menu_key().to_ascii_uppercase())).style(
            Style::default().fg(color).bg(if index == context.selected { SELECTION } else { PANEL })
        )
    }).collect();

    frame.render_widget(Clear, rect);
    frame.render_widget(
        List::new(items)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .padding(Padding::uniform(1))
                    .border_style(Style::default().fg(ACCENT))
                    .title(" Terminal actions "),
            )
            .style(style()),
        rect,
    );
}
