use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;

use super::{App, AppId, Command, Desktop};
use crate::{clipboard, geometry};

pub struct TerminalContextMenu {
    pub app: AppId,
    pub anchor: Position,
    pub selected: usize,
}

pub const TERMINAL_ACTIONS: &[(&str, Command)] = &[
    ("Copy       Ctrl+Shift+C", Command::TerminalCopy),
    ("Paste      Ctrl+Shift+V", Command::TerminalPaste),
];

impl Desktop {
    pub fn has_context_menu(&self) -> bool {
        self.context_menu.is_some() || self.terminal_menu.is_some()
    }

    pub fn selecting_terminal(&self) -> bool {
        self.focused_app().is_some_and(
            |id| matches!(&self.apps[&id], App::Terminal(terminal) if terminal.selecting()),
        )
    }

    pub fn open_terminal_context(&mut self, app: AppId, anchor: Position) {
        if !matches!(self.apps.get(&app), Some(App::Terminal(_))) {
            return;
        }

        self.menu = None;
        self.context_menu = None;
        self.prefix = false;
        self.terminal_menu = Some(TerminalContextMenu {
            app,
            anchor,
            selected: 0,
        });
    }

    pub(super) fn terminal_clipboard(&mut self, command: Command) {
        let Some(id) = self.focused_app() else { return };
        let Some(App::Terminal(terminal)) = self.apps.get(&id) else {
            return;
        };

        let result = if command == Command::TerminalCopy {
            let Some(text) = terminal.selected_text() else {
                self.notice =
                    "Drag across terminal text to select it; Shift+drag overrides app mouse input"
                        .into();

                return;
            };

            self.clipboard.copy(text)
        } else {
            self.clipboard.paste(id.0)
        };

        self.notice = match result {
            Ok(()) => "Clipboard action pending".into(),
            Err(error) => error.to_string(),
        };
    }

    pub(super) fn poll_clipboard(&mut self) -> bool {
        let Some(event) = self.clipboard.poll() else {
            return false;
        };

        match event {
            clipboard::Event::Copied { system } => {
                self.notice = if system {
                    "Copied to system clipboard"
                } else {
                    "Copied to Gridline clipboard"
                }
                .into();
            }

            clipboard::Event::Failed(error) => self.notice = error,
            clipboard::Event::Pasted { target, text } => {
                let id = AppId(target);

                if self.focused_app() != Some(id)
                    || self.dialog.is_some()
                    || self.menu.is_some()
                    || self.has_context_menu()
                    || self.is_resizing()
                    || self.prefix
                {
                    self.notice = "Paste cancelled after focus or input mode changed".into();
                } else if let Some(App::Terminal(terminal)) = self.apps.get_mut(&id) {
                    self.notice = match terminal.paste(&text) {
                        Ok(()) => "Pasted into terminal".into(),
                        Err(error) => error.to_string(),
                    };
                }
            }
        }

        true
    }

    pub(super) fn terminal_menu_key(&mut self, key: KeyEvent) -> bool {
        if self.terminal_menu.is_none() {
            return false;
        }

        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            self.terminal_menu = None;

            return false;
        }

        let menu = self.terminal_menu.as_mut().unwrap();
        let action = match key.code {
            KeyCode::Esc => {
                self.terminal_menu = None;

                None
            }

            KeyCode::Up | KeyCode::Down | KeyCode::Tab => {
                menu.selected = 1 - menu.selected;

                None
            }

            KeyCode::Enter => Some(TERMINAL_ACTIONS[menu.selected].1),
            KeyCode::Char('c' | 'C') => Some(Command::TerminalCopy),
            KeyCode::Char('p' | 'P' | 'v' | 'V') => Some(Command::TerminalPaste),
            _ => None,
        };

        if let Some(action) = action {
            self.command(action);
        }

        true
    }

    pub(super) fn terminal_menu_mouse(&mut self, mouse: MouseEvent) -> bool {
        let Some(menu) = &mut self.terminal_menu else {
            return false;
        };

        let rect = crate::ui::popup_rect(self.area, menu.anchor, TERMINAL_ACTIONS.len());
        let body = crate::ui::menu_body(rect);
        let point = Position::new(mouse.column, mouse.row);

        if !rect.contains(point) && matches!(mouse.kind, MouseEventKind::Down(_)) {
            self.terminal_menu = None;

            return mouse.kind != MouseEventKind::Down(MouseButton::Right);
        }

        let row = usize::from(mouse.row.saturating_sub(body.y));

        if body.contains(point) && row < TERMINAL_ACTIONS.len() {
            menu.selected = row;

            if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
                self.command(TERMINAL_ACTIONS[row].1);
            }
        }

        true
    }

    pub(super) fn terminal_selection_mouse(&mut self, mouse: MouseEvent) -> bool {
        let Some(id) = self.focused_app() else {
            return false;
        };

        let Some(App::Terminal(terminal)) = self.apps.get_mut(&id) else {
            return false;
        };

        if !terminal.selecting() {
            return false;
        }

        let window = self.windows.iter().find(|window| window.app == id).unwrap();
        let content = geometry::content(window.rect);
        let x = mouse
            .column
            .saturating_sub(content.x)
            .min(content.width.saturating_sub(1));

        let y = mouse
            .row
            .saturating_sub(content.y)
            .min(content.height.saturating_sub(1));

        terminal.selection_mouse(mouse, x, y)
    }
}
