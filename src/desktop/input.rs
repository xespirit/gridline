use std::time::Instant;

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};

use super::{
    App, Command, Confirm, Desktop, Dialog, FILES_MENU, MENUS, Prompt, app_menus, menu_items,
};
use crate::{
    files::{ItemLayout, Operation},
    geometry::{self, Layout},
    ui::{FileDialogLayout, dialog_rect},
};

impl Desktop {
    pub fn event(&mut self, event: Event) {
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                self.file_scroll_drag = None;
                self.desktop_click = None;

                if self.file_drag.take().is_some() && key.code == KeyCode::Esc {
                    self.clear_clicks();
                    self.notice = "File drag cancelled.".into();

                    return;
                }

                self.key(key);
            }

            Event::Mouse(mouse) => {
                if self.dialog.is_some()
                    || self.menu.is_some()
                    || self.has_context_menu()
                    || self.is_resizing()
                    || matches!(
                        mouse.kind,
                        MouseEventKind::Drag(_)
                            | MouseEventKind::ScrollUp
                            | MouseEventKind::ScrollDown
                            | MouseEventKind::ScrollLeft
                            | MouseEventKind::ScrollRight
                            | MouseEventKind::Down(MouseButton::Right | MouseButton::Middle)
                    )
                {
                    self.desktop_click = None;
                }

                self.pointer = Some(Position::new(mouse.column, mouse.row));
                self.pointer_modifiers = mouse.modifiers;
                self.mouse(mouse);
            }

            Event::Paste(text) => {
                self.desktop_click = None;

                if let Some(Dialog::Prompt { value, .. }) = &mut self.dialog {
                    value.extend(
                        text.chars()
                            .filter(|character| !character.is_control())
                            .take(2048usize.saturating_sub(value.len())),
                    );
                } else if let Some(Dialog::File(dialog)) = &mut self.dialog {
                    dialog.paste(&text);
                } else if self.dialog.is_none()
                    && self.menu.is_none()
                    && !self.has_context_menu()
                    && !self.is_resizing()
                    && let Some(id) = self.focused_app()
                {
                    match self.apps.get_mut(&id) {
                        Some(App::Files(files)) => files.paste_path(&text),
                        Some(App::Editor(editor)) => editor.paste(&text),
                        Some(App::Terminal(terminal)) => {
                            if let Err(error) = terminal.paste(&text) {
                                self.notice = error.to_string();
                            }
                        }

                        _ => {}
                    }
                }
            }

            Event::Resize(width, height) => self.resize(Rect::new(0, 0, width, height)),
            Event::FocusLost => {
                self.clear_clicks();

                if let Some(Dialog::File(dialog)) = &mut self.dialog {
                    dialog.clear_click();
                }
            }
            _ => {}
        }
    }

    fn key(&mut self, key: KeyEvent) {
        if self.dialog.is_some() {
            self.dialog_key(key);

            return;
        }

        if self.context_key(key) || self.terminal_menu_key(key) {
            return;
        }

        if self.resize_key(key) {
            return;
        }

        let code = match key.code {
            KeyCode::Char(character) => KeyCode::Char(character.to_ascii_lowercase()),
            code => code,
        };

        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let prefix_key = code == KeyCode::Char('g') && control;

        if self.prefix {
            self.prefix = false;

            if !prefix_key {
                let command = match code {
                    KeyCode::Char('t') => Some(Command::Terminal),
                    KeyCode::Char('f') => Some(Command::Files),
                    KeyCode::Char('e') => Some(Command::Editor),
                    KeyCode::Char('c') => Some(Command::TerminalCopy),
                    KeyCode::Char('v') => Some(Command::TerminalPaste),
                    KeyCode::Char('1') => Some(Command::Arrange(Layout::Commander)),
                    KeyCode::Char('2') => Some(Command::Arrange(Layout::Editing)),
                    KeyCode::Char('3') => Some(Command::Arrange(Layout::Dashboard)),
                    KeyCode::Char('4') => Some(Command::Arrange(Layout::Floating)),
                    KeyCode::Char('5') => Some(Command::Arrange(Layout::Grid)),
                    KeyCode::Char('r') => Some(Command::Resize),
                    KeyCode::Char('z') => Some(Command::Maximize),
                    KeyCode::Char('n') => Some(Command::Minimize),
                    KeyCode::Char('w') => Some(Command::Close),
                    KeyCode::Char('q') => Some(Command::Quit),
                    KeyCode::Char('?') | KeyCode::F(1) => Some(Command::Help),
                    KeyCode::Tab => Some(Command::Next),
                    KeyCode::Char('p') => {
                        self.menu = Some((0, 0));

                        None
                    }

                    _ => None,
                };

                if let Some(command) = command {
                    self.command(command);
                }

                return;
            }
        } else if prefix_key {
            self.menu = None;
            self.prefix = true;

            return;
        }

        let files_focused = self
            .focused_app()
            .is_some_and(|id| matches!(self.apps[&id], App::Files(_)));

        if files_focused
            && (key.code == KeyCode::Menu
                || key.code == KeyCode::F(10) && key.modifiers.contains(KeyModifiers::SHIFT))
        {
            let id = self.focused_app().expect("focused Files");
            let window = self.windows.iter().find(|window| window.app == id).unwrap();

            if let App::Files(files) = &mut self.apps.get_mut(&id).unwrap() {
                let pane = files.active;
                let rows = crate::ui::file_entries(
                    crate::ui::file_panels(geometry::content(window.rect))[pane],
                );

                let panel = &mut files.panels[pane];
                let layout = ItemLayout::for_entries(rows, panel.view, panel.entries.len());
                panel.ensure_visible(&layout);

                let cell = panel
                    .selection
                    .selected()
                    .and_then(|index| layout.cell(index, panel.selection.offset()));

                if let Some(cell) = cell {
                    self.open_file_context(id, pane, Position::new(cell.x, cell.y + 1));
                } else {
                    self.open_directory_context(id, pane, Position::new(rows.x, rows.y));
                }
            }

            return;
        }

        if key.modifiers.contains(KeyModifiers::ALT)
            && let KeyCode::Char(character) = code
            && let Some(root) = self
                .focused_app()
                .and_then(|id| self.apps[&id].action_menu())
            && let Some(menus) = app_menus(root)
            && let Some((_, menu)) = menus
                .iter()
                .find(|(name, _)| name.to_ascii_lowercase().starts_with(character))
        {
            let menu = *menu;
            self.clear_clicks();
            self.menu = Some((menu, 0));

            return;
        }

        let focused = self.focused_app();

        if self.menu.is_none()
            && key.code != KeyCode::F(10)
            && let Some(App::Files(files)) = focused.and_then(|id| self.apps.get_mut(&id))
            && files.path_key(key)
        {
            return;
        }

        let desktop_context = self
            .focused_app()
            .is_none_or(|id| matches!(self.apps[&id], App::Files(_) | App::Dashboard));

        if desktop_context
            && code == KeyCode::Char('q')
            && !key.modifiers.contains(KeyModifiers::ALT)
        {
            self.command(Command::Quit);

            return;
        }

        if let Some((menu, selected)) = self.menu {
            self.menu_key(menu, selected, key);

            return;
        }

        let terminal_focused = self
            .focused_app()
            .is_some_and(|id| matches!(self.apps[&id], App::Terminal(_)));

        if key.code == KeyCode::F(10) && !terminal_focused {
            self.clear_clicks();

            let menu = self
                .focused_app()
                .and_then(|id| self.apps[&id].action_menu())
                .unwrap_or(0);

            self.menu = Some((menu, 0));

            return;
        }

        let Some(id) = self.focused_app() else {
            self.desktop_icon_key(key);

            return;
        };

        let window = self
            .windows
            .iter()
            .find(|window| window.app == id)
            .expect("focused app has a window");

        let panels = crate::ui::file_panels(geometry::content(window.rect));
        let mut command = None;
        let mut open = None;

        match self.apps.get_mut(&id) {
            Some(App::Terminal(terminal)) => {
                let copy = control
                    && (key.modifiers.contains(KeyModifiers::SHIFT) && code == KeyCode::Char('c')
                        || code == KeyCode::Insert);

                let paste = key.modifiers.contains(KeyModifiers::SHIFT)
                    && (control && code == KeyCode::Char('v') || code == KeyCode::Insert);

                if copy || paste {
                    command = Some(if copy {
                        Command::TerminalCopy
                    } else {
                        Command::TerminalPaste
                    });
                } else if key.code == KeyCode::Esc && terminal.selection.is_some() {
                    terminal.clear_selection();
                } else if let Err(error) = terminal.key(key) {
                    self.notice = error.to_string();
                }
            }

            Some(App::Editor(editor)) => {
                if editor.search_key(key) {
                    return;
                }

                if key.code == KeyCode::F(3) {
                    command = Some(if key.modifiers.contains(KeyModifiers::SHIFT) {
                        Command::FindPrevious
                    } else {
                        Command::FindNext
                    });
                }

                if key.modifiers.contains(KeyModifiers::CONTROL) {
                    command = match code {
                        KeyCode::Char('s') => {
                            Some(if key.modifiers.contains(KeyModifiers::SHIFT) {
                                Command::SaveAs
                            } else {
                                Command::Save
                            })
                        }

                        KeyCode::Char('n') => Some(Command::NewDocument),
                        KeyCode::Char('o') => Some(Command::Open),
                        KeyCode::Char('f') => Some(Command::Find),
                        KeyCode::Char('h') => Some(Command::Replace),
                        KeyCode::Char('z') => {
                            Some(if key.modifiers.contains(KeyModifiers::SHIFT) {
                                Command::Redo
                            } else {
                                Command::Undo
                            })
                        }

                        KeyCode::Char('y') => Some(Command::Redo),
                        KeyCode::Char('x') => Some(Command::Cut),
                        KeyCode::Char('c') => Some(Command::CopyText),
                        KeyCode::Char('v') => Some(Command::PasteText),
                        KeyCode::Home => Some(Command::EditorStart),
                        KeyCode::End => Some(Command::EditorEnd),
                        _ => None,
                    };
                }

                if command.is_none() {
                    editor.key(key);
                }
            }

            Some(App::Files(files)) => {
                files.clear_click();

                let rows = crate::ui::file_entries(panels[files.active]);

                if key.modifiers.contains(KeyModifiers::CONTROL) {
                    command = match code {
                        KeyCode::Char('1') => Some(Command::Details),
                        KeyCode::Char('2') => Some(Command::Icons),
                        KeyCode::Char('l') => Some(Command::GoLocation),
                        KeyCode::Char('n') => Some(Command::NewFile),
                        _ => None,
                    };
                }

                if command.is_none() && !files.panels[files.active].selection_key(key, rows) {
                    match key.code {
                        KeyCode::Tab | KeyCode::BackTab => files.active = 1 - files.active,
                        KeyCode::Enter => open = files.enter(),
                        KeyCode::Backspace => files.parent(),
                        KeyCode::F(2) => command = Some(Command::Refresh),
                        KeyCode::F(3) | KeyCode::F(4) => command = Some(Command::EditFile),
                        KeyCode::F(5) => command = Some(Command::CopyFile),
                        KeyCode::F(6) => command = Some(Command::MoveFile),
                        KeyCode::F(7) => command = Some(Command::Mkdir),
                        KeyCode::F(8) => command = Some(Command::Delete),
                        _ => {}
                    }
                }
            }

            _ => {}
        }

        if let Some(path) = open {
            self.open_file(path);
        }

        if let Some(command) = command {
            self.command(command);
        }
    }

    fn menu_key(&mut self, menu: usize, selected: usize, key: KeyEvent) {
        let items = menu_items(menu);

        if items.is_empty() {
            self.menu = None;

            return;
        }

        if let Some(command) = menu_command(menu, key) {
            if self.command_enabled(command) {
                self.command(command);
            }

            return;
        }

        match key.code {
            KeyCode::Esc | KeyCode::F(10) => self.menu = None,
            KeyCode::Up => self.menu = Some((menu, (selected + items.len() - 1) % items.len())),
            KeyCode::Down => self.menu = Some((menu, (selected + 1) % items.len())),
            KeyCode::Left if menu < MENUS.len() || app_menus(menu).is_some() => {
                self.menu = Some((neighbor_menu(menu, -1), 0))
            }

            KeyCode::Right if menu < MENUS.len() || app_menus(menu).is_some() => {
                self.menu = Some((neighbor_menu(menu, 1), 0))
            }

            KeyCode::Enter => {
                if let Some((_, command)) = items.get(selected)
                    && self.command_enabled(*command)
                {
                    self.command(*command);
                }
            }

            _ => {}
        }
    }

    fn dialog_key(&mut self, key: KeyEvent) {
        if matches!(key.code, KeyCode::Esc) {
            self.dialog = None;

            return;
        }

        let Some(dialog) = self.dialog.as_mut() else {
            return;
        };
        
        let rect = dialog_rect(self.area, dialog);

        match dialog {
            Dialog::Help => {
                if key.code == KeyCode::Enter {
                    self.dialog = None;
                }
            }

            Dialog::Confirm { .. } => match key.code {
                KeyCode::Char('y' | 'Y') => self.accept_dialog(),
                KeyCode::Char('n' | 'N') => self.dialog = None,
                KeyCode::Tab | KeyCode::BackTab => self.dialog_accept = !self.dialog_accept,
                KeyCode::Left => self.dialog_accept = false,
                KeyCode::Right => self.dialog_accept = true,
                KeyCode::Enter if self.dialog_accept => self.accept_dialog(),
                KeyCode::Enter => self.dialog = None,
                _ => {}
            },

            Dialog::Prompt { value, .. } => match key.code {
                KeyCode::Enter => self.accept_dialog(),
                KeyCode::Backspace => {
                    value.pop();
                }

                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    value.clear()
                }

                KeyCode::Char(character)
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                        && value.len() < 2048 =>
                {
                    value.push(character)
                }

                _ => {}
            },

            Dialog::File(dialog) => {
                let layout = FileDialogLayout::new(rect);
                dialog.key(key, usize::from(layout.list.height));
            }
        }
    }

    fn accept_dialog(&mut self) {
        if let Some(Dialog::File(dialog)) = &mut self.dialog {
            dialog.activate();

            return;
        }

        if let Some(Dialog::Prompt {
            value,
            action: Prompt::CreateFile { .. },
            ..
        }) = &self.dialog
        {
            let mut parts = std::path::Path::new(value).components();

            if value.trim().is_empty()
                || !matches!(parts.next(), Some(std::path::Component::Normal(_)))
                || parts.next().is_some()
                || value.contains('\0')
                || value.contains('/')
            {
                self.notice = "Enter a filename without directory separators".into();

                return;
            }
        }

        match self.dialog.take() {
            Some(Dialog::Confirm { action, .. }) => match action {
                Confirm::Quit => self.quit = true,
                Confirm::Close(id) => self.close(id),
                Confirm::Operation(id, operation) => {
                    if let Some(App::Files(files)) = self.apps.get_mut(&id) {
                        files.perform(operation);
                    }
                }

                Confirm::OverwriteEditor(id, path) => self.save_editor_to(id, path, true),
            },

            Some(Dialog::Prompt { value, action, .. }) if !value.trim().is_empty() => {
                match action {
                    Prompt::CreateFile {
                        app,
                        pane,
                        directory,
                    } => {
                        if let Some(App::Files(files)) = self.apps.get_mut(&app) {
                            files.active = pane;
                            files.perform(Operation::CreateFile(directory.join(value)));
                        }
                    }

                    Prompt::Directory(id) => {
                        if let Some(App::Files(files)) = self.apps.get_mut(&id) {
                            let path = files.panels[files.active].path.join(value);
                            files.navigate(files.active, path);
                        }
                    }

                    Prompt::Mkdir(id) => {
                        if let Some(App::Files(files)) = self.apps.get_mut(&id) {
                            let path = files.panels[files.active].path.join(value);
                            files.perform(Operation::Mkdir(path));
                        }
                    }
                }
            }

            _ => {}
        }
    }

    fn mouse(&mut self, mouse: MouseEvent) {
        let point = Position::new(mouse.column, mouse.row);
        let down = mouse.kind == MouseEventKind::Down(MouseButton::Left);
        let right = mouse.kind == MouseEventKind::Down(MouseButton::Right);

        if self.file_drag_mouse(mouse) {
            return;
        }

        if self.file_scroll_drag_mouse(mouse) {
            return;
        }

        if let Some(dialog) = &self.dialog {
            let rect = dialog_rect(self.area, dialog);

            if down {
                let buttons = crate::ui::dialog_buttons(rect, dialog);
                let button = buttons.into_iter().find(|(area, _)| area.contains(point));

                if let Some((_, accept)) = button {
                    if accept {
                        self.accept_dialog();
                    } else {
                        self.dialog = None;
                    }

                    return;
                }
            }

            if let Some(Dialog::File(dialog)) = &mut self.dialog {
                dialog.mouse(mouse, &FileDialogLayout::new(rect));
            }

            return;
        }

        if self.context_mouse(mouse) || self.terminal_menu_mouse(mouse) {
            return;
        }

        if self.is_resizing() || self.drag_mouse(mouse) {
            return;
        }

        if self.terminal_selection_mouse(mouse) {
            return;
        }

        if down && crate::ui::desktop_bar(self.area).contains(point) {
            self.clear_clicks();

            if let Some(index) = crate::ui::menu_at(mouse.column) {
                self.menu = if self.menu.map(|(menu, _)| menu) == Some(index) {
                    None
                } else {
                    Some((index, 0))
                };
            }

            return;
        }

        if let Some((menu, selected)) = self.menu {
            let rect = crate::ui::menu_rect(menu, self);

            if down {
                let body = crate::ui::menu_body(rect);

                if body.contains(point) {
                    let first = crate::ui::menu_first(selected, rect);
                    let index = first + usize::from(mouse.row - body.y);

                    if let Some((_, command)) = menu_items(menu).get(index)
                        && self.command_enabled(*command)
                    {
                        self.command(*command);
                    }
                } else {
                    self.menu = None;

                    let toolbar = self
                        .windows
                        .iter()
                        .find(|window| Some(window.id) == self.focused)
                        .and_then(|window| {
                            let content = geometry::content(window.rect);
                            let menu = self.apps[&window.app].action_menu()?;

                            crate::ui::toolbar_buttons(content, menu)
                                .into_iter()
                                .find(|(area, _, _)| area.contains(point))
                                .map(|(_, _, action)| action)
                        });

                    match toolbar {
                        Some(crate::ui::ToolbarAction::Menu(index)) if index != menu => {
                            self.menu = Some((index, 0));
                        }

                        Some(crate::ui::ToolbarAction::Command(command)) => self.command(command),
                        _ => {}
                    }
                }
            }

            return;
        }

        if down && mouse.row == self.area.bottom().saturating_sub(2) {
            self.clear_clicks();

            if let Some(id) = crate::ui::task_at(self, mouse.column) {
                self.focus(id);
            }

            return;
        }

        let visible = self.visible();
        let Some(id) = self
            .windows
            .iter()
            .rev()
            .find(|window| visible.contains(&window.id) && window.rect.contains(point))
            .map(|window| window.id)
        else {
            if down {
                self.desktop_icon_click(point, Instant::now());
            }

            return;
        };

        if down || right {
            self.focus(id);
        }

        let window = self
            .windows
            .iter()
            .find(|window| window.id == id)
            .expect("hit window");

        let rect = window.rect;
        let app_id = window.app;

        if down
            && !mouse.modifiers.contains(KeyModifiers::ALT)
            && mouse.row < rect.y + geometry::WINDOW_TITLE_HEIGHT
            && let Some(command) = crate::ui::window_control_at(rect, point)
        {
            self.command(command);

            return;
        }

        if down && self.begin_pointer_drag(id, point, mouse.modifiers) {
            if let Some(App::Files(files)) = self.apps.get_mut(&app_id) {
                files.clear_click();
            }

            return;
        }

        let content = geometry::content(rect);

        if !content.contains(point) {
            return;
        }

        if let Some(menu) = self.apps[&app_id].action_menu()
            && crate::ui::toolbar_area(content, menu).contains(point)
        {
            if down {
                if let Some(App::Files(files)) = self.apps.get_mut(&app_id) {
                    files.clear_click();
                }

                if let Some((_, _, action)) = crate::ui::toolbar_buttons(content, menu)
                    .into_iter()
                    .find(|(area, _, _)| area.contains(point))
                {
                    match action {
                        crate::ui::ToolbarAction::Command(command) => self.command(command),
                        crate::ui::ToolbarAction::Menu(index) => self.menu = Some((index, 0)),
                    }
                }
            }

            return;
        }

        if self.files_mouse(app_id, content, mouse) {
            return;
        }

        match self.apps.get_mut(&app_id) {
            Some(App::Terminal(terminal)) => {
                if terminal.local_mouse(mouse) {
                    if down {
                        terminal.begin_selection(mouse.column - content.x, mouse.row - content.y);

                        return;
                    }

                    if right {
                        self.open_terminal_context(app_id, point);

                        return;
                    }

                    if mouse.kind == MouseEventKind::Down(MouseButton::Middle) {
                        self.focus(id);
                        self.command(Command::TerminalPaste);

                        return;
                    }
                }

                let result = terminal.mouse(mouse, mouse.column - content.x, mouse.row - content.y);

                if let Err(error) = result {
                    self.notice = error.to_string();
                }
            }

            Some(App::Editor(editor)) if !editor.loading => {
                use ratatui_textarea::{CursorMove, Scrolling};

                if editor.read_only() {
                    match mouse.kind {
                        MouseEventKind::ScrollUp => editor.scroll(-3),
                        MouseEventKind::ScrollDown => editor.scroll(3),
                        _ => {}
                    }

                    return;
                }

                let search = crate::ui::EditorSearchLayout::new(content, &editor.search);

                if editor.search.visible {
                    if down && (search.query.contains(point) || search.replacement.contains(point))
                    {
                        editor.search.replacement_focused = search.replacement.contains(point);
                        editor.search.field_mut().select_all();

                        return;
                    }

                    if down
                        && let Some((_, _, action)) = search
                            .buttons
                            .iter()
                            .find(|(rect, _, _)| rect.contains(point))
                    {
                        editor.search_action(*action);

                        return;
                    }

                    if !search.text.contains(point) {
                        return;
                    }
                }

                if down {
                    editor.search_action(crate::editor::SearchAction::Close);
                    let body = search.text;
                    let (row, col) = editor.text.scroll_offset();
                    editor.text.move_cursor(CursorMove::Jump(
                        mouse.row.saturating_sub(body.y).saturating_add(row),
                        mouse.column.saturating_sub(body.x).saturating_add(col),
                    ));
                }

                if mouse.kind == MouseEventKind::ScrollUp {
                    editor.text.scroll(Scrolling::Delta { rows: -3, cols: 0 });
                }

                if mouse.kind == MouseEventKind::ScrollDown {
                    editor.text.scroll(Scrolling::Delta { rows: 3, cols: 0 });
                }
            }

            _ => {}
        }
    }
}

fn menu_command(menu: usize, key: KeyEvent) -> Option<Command> {
    use Command::*;

    let items = menu_items(menu);
    let native = app_menus(menu);
    let file_menu = native.is_some_and(|menus| menus[0].1 == FILES_MENU);
    let character = match key.code {
        KeyCode::Char(character) => Some(character.to_ascii_lowercase()),
        _ => None,
    };

    let shifted = key.modifiers.contains(KeyModifiers::SHIFT);
    let command = if key.modifiers.contains(KeyModifiers::CONTROL) {
        if key.modifiers.contains(KeyModifiers::ALT) {
            return None;
        }

        match key.code {
            KeyCode::Home => Some(EditorStart),
            KeyCode::End => Some(EditorEnd),
            _ => match character {
                Some('q') => Some(Quit),
                Some('n') => Some(if file_menu { NewFile } else { NewDocument }),
                Some('1') => Some(Details),
                Some('2') => Some(Icons),
                Some('l') => Some(GoLocation),
                Some('o') => Some(Open),
                Some('s') => Some(if shifted { SaveAs } else { Save }),
                Some('z') => Some(if shifted { Redo } else { Undo }),
                Some('y') => Some(Redo),
                Some('x') => Some(Cut),
                Some('c') => Some(CopyText),
                Some('v') => Some(PasteText),
                _ => None,
            },
        }
    } else {
        match key.code {
            KeyCode::Char('1') => Some(Arrange(Layout::Commander)),
            KeyCode::Char('2') => Some(Arrange(Layout::Editing)),
            KeyCode::Char('3') => Some(Arrange(Layout::Dashboard)),
            KeyCode::Char('4') => Some(Arrange(Layout::Floating)),
            KeyCode::Char('5') => Some(Arrange(Layout::Grid)),
            KeyCode::F(2) => Some(Refresh),
            KeyCode::Backspace => Some(GoParent),
            KeyCode::F(3) | KeyCode::F(4) => Some(if file_menu { EditFile } else { Open }),
            KeyCode::F(5) => Some(CopyFile),
            KeyCode::F(6) => Some(MoveFile),
            KeyCode::F(7) => Some(Mkdir),
            KeyCode::F(8) => Some(Delete),
            _ => items
                .iter()
                .find(|(_, command)| Some(command.menu_key()) == character)
                .map(|(_, command)| *command),
        }
    };

    command.filter(|command| {
        items.iter().any(|(_, item)| item == command)
            || native.is_some_and(|menus| {
                (!matches!(key.code, KeyCode::Char(_))
                    || key.modifiers.contains(KeyModifiers::CONTROL))
                    && menus
                        .iter()
                        .any(|(_, menu)| menu_items(*menu).iter().any(|(_, item)| item == command))
            })
    })
}

fn neighbor_menu(menu: usize, delta: isize) -> usize {
    let menus: Vec<_> = if let Some(menus) = app_menus(menu) {
        menus.iter().map(|(_, index)| *index).collect()
    } else {
        (0..MENUS.len()).collect()
    };

    let position = menus.iter().position(|index| *index == menu).unwrap_or(0);
    let next = (position as isize + delta).rem_euclid(menus.len() as isize) as usize;

    menus[next]
}
