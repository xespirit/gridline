use std::path::PathBuf;

use super::{
    App, Command, Confirm, Desktop, Dialog, FileDialog, Prompt, file_transfer::FILE_BUSY_NOTICE,
};

use crate::{
    editor::Editor,
    files::{FileView, Files, Operation},
    geometry::Layout,
    terminal::TerminalSession,
};

impl Desktop {
    pub fn command(&mut self, command: Command) {
        let enabled = self.command_enabled(command);
        self.menu = None;
        self.context_menu = None;
        self.terminal_menu = None;
        self.dialog_accept = false;
        self.prefix = false;
        self.drag = None;
        self.file_scroll_drag = None;
        self.file_drag = None;
        self.desktop_click = None;

        if !enabled {
            let message = match command {
                Command::Close if self.focused_app().is_some_and(|id| self.apps[&id].busy()) => {
                    "Wait for the current file operation to finish"
                }

                Command::Next
                | Command::Minimize
                | Command::MinimizeAll
                | Command::Restore
                | Command::Maximize
                | Command::Resize
                | Command::Close => "This window action is currently unavailable",

                _ => "Large files use read-only paging; editing and saving are disabled",
            };

            self.notice = message.into();

            return;
        }

        let focused = self.focused_app();

        if let Some(App::Files(files)) = focused.and_then(|id| self.apps.get_mut(&id)) {
            files.clear_click();
        }

        match command {
            Command::TerminalCopy | Command::TerminalPaste => self.terminal_clipboard(command),
            Command::Files => {
                let path = self.directory();
                self.add(App::Files(Box::new(Files::new(path))));
            }

            Command::Editor | Command::NewDocument => {
                self.add(App::Editor(Box::default()));
            }

            Command::Find | Command::Replace | Command::FindNext | Command::FindPrevious => {
                if let Some(App::Editor(editor)) = focused.and_then(|id| self.apps.get_mut(&id))
                    && !editor.loading
                {
                    match command {
                        Command::Find | Command::Replace => {
                            editor.open_search(command == Command::Replace);
                        }

                        _ if editor.search.query.lines()[0].is_empty() => editor.open_search(false),
                        _ => editor.search_action(if command == Command::FindPrevious {
                            crate::editor::SearchAction::Previous
                        } else {
                            crate::editor::SearchAction::Next
                        }),
                    }

                    self.notice.clone_from(&editor.search.status);
                }
            }

            Command::Terminal | Command::FloatingTerminal => {
                match TerminalSession::spawn(&self.directory()) {
                    Ok(terminal) => {
                        if command == Command::FloatingTerminal {
                            self.add_floating(App::Terminal(Box::new(terminal)));
                        } else {
                            self.add(App::Terminal(Box::new(terminal)));
                        }
                    }

                    Err(error) => self.notice = format!("Cannot start shell: {error:#}"),
                }
            }

            Command::TerminalHere | Command::FloatingTerminalHere => {
                let path = focused.and_then(|id| match &self.apps[&id] {
                    App::Files(files) => Some(
                        files.panels[files.active]
                            .selected()
                            .filter(|entry| entry.directory)
                            .map_or_else(
                                || files.panels[files.active].path.clone(),
                                |entry| entry.path.clone(),
                            ),
                    ),

                    _ => None,
                });

                if let Some(path) = path {
                    match TerminalSession::spawn(&path) {
                        Ok(terminal) => {
                            if command == Command::FloatingTerminalHere {
                                self.add_floating(App::Terminal(Box::new(terminal)));
                            } else {
                                self.add(App::Terminal(Box::new(terminal)));
                            }
                        }

                        Err(error) => self.notice = format!("Cannot start shell: {error:#}"),
                    }
                }
            }

            Command::Dashboard => {
                if let Some(id) = self
                    .windows
                    .iter()
                    .find(|window| matches!(self.apps[&window.app], App::Dashboard))
                    .map(|window| window.id)
                {
                    self.focus(id);
                } else {
                    self.add(App::Dashboard);
                }
            }

            Command::Arrange(layout) => {
                if layout == Layout::Dashboard {
                    self.command(Command::Dashboard);
                }

                if layout == Layout::Editing
                    && !self.apps.values().any(|app| matches!(app, App::Editor(_)))
                {
                    self.command(Command::Editor);
                }

                self.layout = layout;

                for window in &mut self.windows {
                    window.maximized = false;
                }

                self.reflow();
                self.notice = format!("{} layout · sessions preserved", layout.name());
            }

            Command::Next => {
                if !self.windows.is_empty() {
                    let index = self
                        .windows
                        .iter()
                        .position(|window| Some(window.id) == self.focused)
                        .unwrap_or(self.windows.len() - 1);

                    let id = self.windows[(index + 1) % self.windows.len()].id;
                    self.focus(id);
                }
            }

            Command::Minimize => {
                if let Some(id) = self.focused {
                    if let Some(window) = self.windows.iter_mut().find(|window| window.id == id) {
                        window.minimized = true;
                    }

                    self.focused = self
                        .windows
                        .iter()
                        .rev()
                        .find(|window| !window.minimized)
                        .map(|window| window.id);
                    self.reflow();
                }
            }

            Command::MinimizeAll => {
                for window in &mut self.windows {
                    window.minimized = true;
                }

                self.focused = None;
                self.reflow();
            }

            Command::Restore => {
                for window in &mut self.windows {
                    window.minimized = false;
                }

                if self.focused.is_none() {
                    self.focused = self.windows.first().map(|window| window.id);
                }

                self.reflow();
            }

            Command::Resize => self.begin_resize(),
            Command::Maximize => {
                if let Some(window) = self
                    .windows
                    .iter_mut()
                    .find(|window| Some(window.id) == self.focused)
                {
                    window.maximized = !window.maximized;
                }

                self.reflow();
            }

            Command::Close => {
                if let Some(id) = focused {
                    if self.apps[&id].dirty() {
                        self.dialog = Some(Dialog::Confirm {
                            message: "This editor has unsaved changes. Discard them and close?"
                                .into(),
                            action: Confirm::Close(self.focused.expect("focused app has window")),
                        });
                    } else {
                        self.close(self.focused.expect("focused app has window"));
                    }
                }
            }

            Command::Quit => {
                if self.apps.values().any(App::busy) {
                    self.notice = "Wait for file operations to finish before quitting".into();
                } else if self.apps.values().any(App::dirty) {
                    self.dialog = Some(Dialog::Confirm {
                        message: "Unsaved editor changes will be lost. Quit and discard them?"
                            .into(),
                        action: Confirm::Quit,
                    });
                } else {
                    self.dialog = Some(Dialog::Confirm {
                        message: "Exit Gridline? Running terminal sessions will be closed.".into(),
                        action: Confirm::Quit,
                    });
                }
            }

            Command::Help => self.dialog = Some(Dialog::Help),
            Command::SetBackground(background) => {
                self.background = background;
                self.notice = format!("Desktop background: {}", background.name());
            }

            Command::Refresh => {
                if let Some(App::Files(files)) = focused.and_then(|id| self.apps.get_mut(&id)) {
                    files.refresh();
                }
            }

            Command::OpenSelected => {
                let path = match focused.and_then(|id| self.apps.get_mut(&id)) {
                    Some(App::Files(files)) => files.enter(),
                    _ => None,
                };

                if let Some(path) = path {
                    self.open_file(path);
                }
            }

            Command::RunFile => {
                let path = focused.and_then(|id| match &self.apps[&id] {
                    App::Files(files) => files.panels[files.active]
                        .selected()
                        .filter(|entry| entry.executable)
                        .map(|entry| entry.path.clone()),

                    _ => None,
                });

                if let Some(path) = path {
                    self.run_file(path);
                }
            }

            Command::Icons | Command::Details => {
                if let Some(App::Files(files)) = focused.and_then(|id| self.apps.get_mut(&id)) {
                    files.set_view(if command == Command::Icons {
                        FileView::Icons
                    } else {
                        FileView::Details
                    });
                }
            }

            Command::HiddenFiles => {
                if let Some(App::Files(files)) = focused.and_then(|id| self.apps.get_mut(&id)) {
                    let pane = files.active;
                    files.panels[pane].show_hidden = !files.panels[pane].show_hidden;
                    files.navigate(pane, files.panels[pane].path.clone());
                }
            }

            Command::EditorStart | Command::EditorEnd => {
                if let Some(App::Editor(editor)) = focused.and_then(|id| self.apps.get_mut(&id)) {
                    if command == Command::EditorStart {
                        editor.home();
                    } else {
                        editor.last();
                    }
                }
            }

            Command::GoParent => {
                if let Some(App::Files(files)) = focused.and_then(|id| self.apps.get_mut(&id)) {
                    files.parent();
                }
            }

            Command::GoHome => {
                if let Some(App::Files(files)) = focused.and_then(|id| self.apps.get_mut(&id)) {
                    if let Some(home) = std::env::var_os("HOME") {
                        files.navigate(files.active, PathBuf::from(home));
                    } else {
                        self.notice = "Home directory is not configured".into();
                    }
                }
            }

            Command::GoLocation => {
                if let Some(id) = focused
                    && let App::Files(files) = &self.apps[&id]
                {
                    self.dialog = Some(Dialog::Prompt {
                        title: "Go to directory".into(),
                        value: files.panels[files.active].path.display().to_string(),
                        action: Prompt::Directory(id),
                    });
                }
            }

            Command::Save | Command::SaveAs => {
                let directory = self.directory();

                if let Some(id) = focused
                    && let Some(App::Editor(editor)) = self.apps.get_mut(&id)
                {
                    if command == Command::Save
                        && let Some(path) = editor.path.clone()
                    {
                        editor.save(path);
                    } else {
                        let name = editor.path.as_deref().and_then(std::path::Path::file_name);
                        let dialog = FileDialog::save_as(directory, id, name);
                        self.dialog = Some(Dialog::File(Box::new(dialog)));
                    }
                }
            }

            Command::Open | Command::EditFile => {
                let path = focused.and_then(|id| match &self.apps[&id] {
                    App::Files(files) => files.panels[files.active]
                        .selected()
                        .filter(|entry| !entry.directory)
                        .map(|entry| entry.path.clone()),

                    _ => None,
                });

                if let Some(path) = path {
                    self.open_editor(path);
                } else {
                    let dialog = FileDialog::open(self.directory());
                    self.dialog = Some(Dialog::File(Box::new(dialog)));
                }
            }

            Command::CancelDrop => {}

            Command::CopyFile | Command::MoveFile => {
                if let Some(id) = focused
                    && let App::Files(files) = &self.apps[&id]
                    && !files.panels.iter().any(|panel| panel.loading)
                {
                    let pane = files.active;
                    let sources = files.panels[pane]
                        .selected_entries()
                        .map(|entry| entry.path.clone())
                        .collect();
                    let destination = files.panels[1 - pane].path.clone();
                    self.request_file_transfer(
                        id,
                        pane,
                        sources,
                        destination,
                        command == Command::MoveFile,
                    );
                }
            }

            Command::NewFile | Command::Delete | Command::Mkdir => {
                if let Some(id) = focused
                    && let App::Files(files) = &self.apps[&id]
                {
                    if files.busy {
                        self.notice = FILE_BUSY_NOTICE.into();

                        return;
                    }

                    if command == Command::NewFile {
                        self.dialog = Some(Dialog::Prompt {
                            title: "Create file - filename".into(),
                            value: String::new(),
                            action: Prompt::CreateFile {
                                app: id,
                                pane: files.active,
                                directory: files.panels[files.active].path.clone(),
                            },
                        });
                    } else if command == Command::Mkdir {
                        self.dialog = Some(Dialog::Prompt {
                            title: "Create directory".into(),
                            value: String::new(),
                            action: Prompt::Mkdir(id),
                        });
                    } else if let Some(operation) = files.deletion() {
                        let message = match &operation {
                            Operation::Batch(operations) => format!(
                                "Permanently delete {} selected items, including folder contents?",
                                operations.len()
                            ),
                            Operation::Delete(path) => format!(
                                "Permanently delete {}, including folder contents?",
                                path.display()
                            ),
                            _ => unreachable!(),
                        };

                        self.dialog = Some(Dialog::Confirm {
                            message,
                            action: Confirm::Operation(id, operation),
                        });
                    }
                }
            }

            Command::Undo
            | Command::Redo
            | Command::Cut
            | Command::CopyText
            | Command::PasteText => {
                if let Some(App::Editor(editor)) = focused.and_then(|id| self.apps.get_mut(&id))
                    && !editor.loading
                {
                    let text = if editor.search.visible {
                        editor.search.field_mut()
                    } else {
                        &mut editor.text
                    };

                    match command {
                        Command::Undo => {
                            text.undo();
                        }

                        Command::Redo => {
                            text.redo();
                        }

                        Command::Cut => {
                            text.cut();
                        }

                        Command::CopyText => text.copy(),
                        Command::PasteText => {
                            text.paste();
                        }

                        _ => unreachable!(),
                    }
                }
            }
        }
    }

    pub fn open_file(&mut self, path: PathBuf) {
        let executable = self.focused_app().is_some_and(|id| {
            matches!(&self.apps[&id], App::Files(files) if files.panels[files.active]
                .selected().is_some_and(|entry| entry.path == path && entry.executable))
        });

        if executable {
            self.run_file(path);
        } else {
            self.open_editor(path);
        }
    }

    fn run_file(&mut self, path: PathBuf) {
        match TerminalSession::execute(&path, &self.directory()) {
            Ok(terminal) => {
                self.add(App::Terminal(Box::new(terminal)));
                self.notice = format!("Started {} in a new terminal", path.display());
            }

            Err(error) => self.notice = format!("Cannot execute {}: {error:#}", path.display()),
        }
    }

    pub fn open_editor(&mut self, path: PathBuf) {
        let existing = self
            .windows
            .iter()
            .find(|window| {
                matches!(&self.apps[&window.app], App::Editor(editor) if editor.path.as_ref() == Some(&path))
            })
            .map(|window| window.id);

        if let Some(id) = existing {
            self.focus(id);
        } else {
            self.add(App::Editor(Box::new(Editor::open(path))));
        }
    }
}
