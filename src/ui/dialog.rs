use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Alignment, Rect},
    style::Style,
    widgets::{Block, BorderType, Borders, Clear, Paragraph, Widget, Wrap},
};

use crate::desktop::{Confirm, Dialog};

use super::file_dialog::{FileDialogLayout, render_file_dialog};
use super::{BAR, BLUE_LIGHT, BLUE_MUTED, MUTED, SELECTION, TEXT, accent, style};

pub const MODAL_BUTTON_WIDTH: u16 = 19;
pub const MODAL_BUTTON_HEIGHT: u16 = 3;
pub const MODAL_BUTTON_GAP: u16 = 3;
pub const MODAL_BORDER_WIDTH: u16 = 1;
pub const CONFIRM_DIALOG_SIZE: (u16, u16) = (66, 13);
const HELP_DIALOG_SIZE: (u16, u16) = (76, 33);
const PROMPT_DIALOG_SIZE: (u16, u16) = (68, 11);
const FILE_DIALOG_SIZE: (u16, u16) = (76, 24);
const MIN_FOOTER_HEIGHT: u16 = 7;
const MIN_BORDERED_BUTTON_SPACE: u16 = 6;
const MIN_BODY_PADDING_WIDTH: u16 = 10;
const DIALOG_HORIZONTAL_MARGIN: u16 = 4;
const DIALOG_VERTICAL_MARGIN: u16 = 2;
const CLOSE_LABEL: &str = "Close / Esc";
const CANCEL_LABEL: &str = "Cancel / Esc";
const EXIT_LABEL: &str = "Exit / Y";
const CONFIRM_LABEL: &str = "Confirm / Y";
const CREATE_LABEL: &str = "Create / Enter";
const CONTINUE_LABEL: &str = "Continue / Enter";
const CONFIRM_HINT: &str = "Tab / arrows to choose - Enter selects - Esc cancels";
const PROMPT_HINT: &str = "Ctrl+U clears - Enter continues - Esc cancels";
const HELP_HINT: &str = "Keyboard and mouse share the same actions";

/// Shared content and button geometry for native modal dialogs.
pub struct ModalLayout {
    pub rect: Rect,
    pub body: Rect,
    pub footer: Rect,
    pub buttons: Vec<Rect>,
}

impl ModalLayout {
    pub fn new(rect: Rect, button_count: u16, body: &str) -> Self {
        let inner = rect.inner(ratatui::layout::Margin::new(
            MODAL_BORDER_WIDTH,
            MODAL_BORDER_WIDTH,
        ));
        let footer_height = u16::from(inner.height >= MIN_FOOTER_HEIGHT);
        let available = inner.height.saturating_sub(footer_height);
        let count = button_count.min(inner.width);
        let button_height = if count == 0 {
            0
        } else if available >= MIN_BORDERED_BUTTON_SPACE {
            MODAL_BUTTON_HEIGHT
        } else {
            available.min(1)
        };

        let gap = u16::from(count > 0 && available > button_height + 1);
        let padding = u16::from(inner.width >= MIN_BODY_PADDING_WIDTH);
        let body_width = inner.width.saturating_sub(padding * 2);
        let capacity = available.saturating_sub(button_height + gap);

        // Measure with the same wrapping widget used to draw the message.
        let probe = Rect::new(0, 0, body_width, capacity);
        let mut buffer = Buffer::empty(probe);
        Paragraph::new(body)
            .wrap(Wrap { trim: false })
            .render(probe, &mut buffer);

        let body_height = (0..capacity)
            .rev()
            .find(|y| (0..body_width).any(|x| !buffer[(x, *y)].symbol().trim().is_empty()))
            .map_or(0, |y| y + 1);

        let total_height = body_height + gap + button_height;
        let top = inner.y + available.saturating_sub(total_height) / 2;
        let body = Rect::new(inner.x + padding, top, body_width, body_height);
        let button_row = Rect::new(inner.x, top + body_height + gap, inner.width, button_height);

        Self {
            rect,
            body,
            footer: Rect::new(
                inner.x,
                inner.bottom().saturating_sub(footer_height),
                inner.width,
                footer_height,
            ),
            buttons: modal_button_areas(button_row, count),
        }
    }
}

pub(super) fn modal_button_areas(row: Rect, count: u16) -> Vec<Rect> {
    let count = count.min(row.width);
    let gaps = count.saturating_sub(1);
    let gap = MODAL_BUTTON_GAP.min(row.width.saturating_sub(count) / gaps.max(1));
    let width = MODAL_BUTTON_WIDTH.min(row.width.saturating_sub(gap * gaps) / count.max(1));
    let left = row.x + row.width.saturating_sub(width * count + gap * gaps) / 2;

    (0..count)
        .map(|index| Rect::new(left + index * (width + gap), row.y, width, row.height))
        .collect()
}

pub fn render_modal_frame(
    frame: &mut Frame,
    layout: &ModalLayout,
    title: &str,
    body: &str,
    alignment: Alignment,
) {
    render_modal_border(frame, layout.rect, title);
    frame.render_widget(
        Paragraph::new(body)
            .style(style())
            .alignment(alignment)
            .wrap(Wrap { trim: false }),
        layout.body,
    );
}

pub(super) fn render_modal_border(frame: &mut Frame, rect: Rect, title: &str) {
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Double)
            .border_style(accent())
            .style(style())
            .title(format!(" {} ", title.trim())),
        rect,
    );
}

pub fn render_modal_button(frame: &mut Frame, area: Rect, label: &str, selected: bool) {
    let background = if selected { SELECTION } else { BAR };
    let foreground = if selected { BLUE_LIGHT } else { TEXT };
    let border = if selected { BLUE_LIGHT } else { BLUE_MUTED };
    let button = Block::default()
        .borders(if area.height >= MODAL_BUTTON_HEIGHT {
            Borders::ALL
        } else {
            Borders::NONE
        })
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(border))
        .style(style());
    let content = button.inner(area);

    frame.render_widget(button, area);

    frame.render_widget(
        Paragraph::new(label)
            .alignment(Alignment::Center)
            .style(Style::default().fg(foreground).bg(background).bold()),
        content,
    );
}

pub fn dialog_rect(area: Rect, dialog: &Dialog) -> Rect {
    let (width, height) = match dialog {
        Dialog::Help => HELP_DIALOG_SIZE,
        Dialog::Confirm { .. } => CONFIRM_DIALOG_SIZE,
        Dialog::Prompt { .. } => PROMPT_DIALOG_SIZE,
        Dialog::File(_) => FILE_DIALOG_SIZE,
    };

    let width = area
        .width
        .saturating_sub(DIALOG_HORIZONTAL_MARGIN)
        .min(width);
    let height = area
        .height
        .saturating_sub(DIALOG_VERTICAL_MARGIN)
        .min(height);

    Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    )
}

/// Visible button rectangles are also the complete mouse targets.
pub fn dialog_buttons(rect: Rect, dialog: &Dialog) -> Vec<(Rect, bool)> {
    if matches!(dialog, Dialog::File(_)) {
        return FileDialogLayout::new(rect).buttons;
    }

    let count = if matches!(dialog, Dialog::Help) { 1 } else { 2 };
    let (_, body) = dialog_content(dialog);

    ModalLayout::new(rect, count, &body)
        .buttons
        .into_iter()
        .enumerate()
        .map(|(index, rect)| (rect, index == 1))
        .collect()
}

fn dialog_content(dialog: &Dialog) -> (&str, String) {
    match dialog {
        Dialog::Help => (
            " GRIDLINE / CONTROLS ",
            concat!(
                "Ctrl+G, then one of these keys:\n\n",
                "T Terminal   F Files    E Editor    Tab Switch\n",
                "1 Commander  2 Editing  3 Dashboard  4 Floating  5 Grid\n",
                "R Resize     Z Maximize  N Minimize  W Close\n",
                "P Menus      Q Quit      ? Help\n\n",
                "Resize: arrows; Shift for 5 cells; Enter applies; Esc cancels.\n",
                "Move: top border, or Alt+left-drag anywhere in a window.\n",
                "Resize: sides/corners, Shift+top, or a tiled divider.\n",
                "Ctrl+G twice sends a literal Ctrl+G to the focused app.\n",
                "Desktop icons: arrows/Tab select; Enter or double-click opens.\n",
                "Files: arrows; Tab panels; Enter/double-click open; Q exit.\n",
                "Ctrl-click toggles; Shift-click/arrows select a range.\n",
                "Ctrl+A selects all; Ctrl+Space toggles focus; Esc clears.\n",
                "Files: drag/drop; Ctrl copies, Shift moves; Esc cancels.\n",
                "Right-click / Shift+F10: item actions. Executables run in a new window.\n",
                "F10/Alt+F/E/V/G menus; Ctrl+1 Details, Ctrl+2 Icons.\n",
                "Editor: Ctrl+S save, Ctrl+Z undo. F10 opens app actions.\n",
                "Terminal: drag selects; Shift+drag overrides app mouse.\n",
                "Ctrl+G C/V copies/pastes; right-click opens clipboard actions.\n",
                "Ctrl+Shift+C/V also works when forwarded by the host.\n",
                "Shift+PageUp/PageDown scrollback; Ctrl+C interrupts.\n",
                "Menu letters ignore case. Esc closes menus and dialogs.",
            )
            .to_owned(),
        ),

        Dialog::Confirm { message, action } => (
            if matches!(action, Confirm::Quit) {
                " Exit Gridline "
            } else {
                " Confirm action "
            },
            message.clone(),
        ),

        Dialog::Prompt { title, value, .. } => (title.as_str(), format!("{value}▏")),
        Dialog::File(_) => unreachable!("file dialogs have their own content"),
    }
}

pub(super) fn render_dialog(frame: &mut Frame, dialog: &Dialog, area: Rect, accept: bool) {
    let rect = dialog_rect(area, dialog);

    if let Dialog::File(browser) = dialog {
        render_file_dialog(frame, browser, rect);

        return;
    }

    let (title, body) = dialog_content(dialog);
    let count = if matches!(dialog, Dialog::Help) { 1 } else { 2 };
    let layout = ModalLayout::new(rect, count, &body);
    let alignment = if matches!(dialog, Dialog::Confirm { .. }) {
        Alignment::Center
    } else {
        Alignment::Left
    };

    render_modal_frame(frame, &layout, title, &body, alignment);

    for (index, area) in layout.buttons.iter().enumerate() {
        let is_accept = index == 1;
        let selected = matches!(dialog, Dialog::Confirm { .. }) && accept == is_accept;
        let label = match (dialog, is_accept) {
            (Dialog::Help, _) => CLOSE_LABEL,
            (
                Dialog::Confirm {
                    action: Confirm::Quit,
                    ..
                },
                true,
            ) => EXIT_LABEL,

            (Dialog::Confirm { .. }, true) => CONFIRM_LABEL,
            (
                Dialog::Prompt {
                    action: crate::desktop::Prompt::CreateFile { .. },
                    ..
                },
                true,
            ) => CREATE_LABEL,

            (Dialog::Prompt { .. }, true) => CONTINUE_LABEL,
            (Dialog::File(_), true) => unreachable!("file dialogs have their own buttons"),
            (_, false) => CANCEL_LABEL,
        };

        render_modal_button(frame, *area, label, selected);
    }

    let hint = match dialog {
        Dialog::Confirm { .. } => CONFIRM_HINT,
        Dialog::Prompt { .. } => PROMPT_HINT,
        Dialog::Help => HELP_HINT,
        Dialog::File(_) => unreachable!("file dialogs have their own hint"),
    };

    if layout.footer.height > 0 {
        frame.render_widget(
            Paragraph::new(hint)
                .alignment(Alignment::Center)
                .style(Style::default().fg(MUTED)),
            layout.footer,
        );
    }
}
