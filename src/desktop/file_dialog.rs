use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::Instant,
};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{layout::Position, style::Style};
use ratatui_textarea::TextArea;

use super::{App, AppId, Confirm, Desktop, Dialog};
use crate::{
    DOUBLE_CLICK_INTERVAL,
    files::{Entry, list},
    ui::FileDialogLayout,
};

const DEFAULT_FILENAME: &str = "untitled.txt";

pub struct FileDialog {
    pub(crate) directory: PathBuf,
    pub(crate) entries: Vec<Entry>,
    pub(crate) selected: usize,
    pub(crate) input: TextArea<'static>,
    pub(crate) editing_path: bool,
    pub(crate) message: Option<String>,
    editor: Option<AppId>,
    offset: usize,
    last_click: Option<(usize, Instant)>,
    pending: Option<Pending>,
}

struct Pending {
    path: PathBuf,
    receiver: Receiver<io::Result<Destination>>,
}

enum Destination {
    Directory(PathBuf, Vec<Entry>),
    File { path: PathBuf, exists: bool },
}

impl FileDialog {
    pub(super) fn open(directory: PathBuf) -> Self {
        Self::new(directory, None, "")
    }

    pub(super) fn save_as(directory: PathBuf, editor: AppId, name: Option<&OsStr>) -> Self {
        let name = name
            .and_then(OsStr::to_str)
            .filter(|name| !name.chars().any(char::is_control))
            .unwrap_or(DEFAULT_FILENAME);

        Self::new(directory, Some(editor), name)
    }

    fn new(directory: PathBuf, editor: Option<AppId>, value: &str) -> Self {
        let mut input = TextArea::new(vec![value.to_owned()]);
        input.set_cursor_line_style(Style::default());
        input.select_all();

        let mut dialog = Self {
            directory: directory.clone(),
            entries: Vec::new(),
            selected: 0,
            input,
            editing_path: editor.is_some(),
            message: None,
            editor,
            offset: 0,
            last_click: None,
            pending: None,
        };
        dialog.request(directory, true);

        dialog
    }

    pub(crate) fn saving(&self) -> bool {
        self.editor.is_some()
    }

    pub(crate) fn loading(&self) -> bool {
        self.pending.is_some()
    }

    fn request(&mut self, path: PathBuf, directory: bool) {
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.path == path)
        {
            return;
        }

        let target = path.clone();
        let saving = self.saving();
        let (sender, receiver) = mpsc::channel();

        self.pending = Some(Pending { path, receiver });
        self.message = None;
        self.last_click = None;

        thread::spawn(move || {
            let result = if directory {
                list_directory(&target)
            } else {
                inspect_path(target, saving)
            };
            let _ = sender.send(result);
        });
    }

    pub(crate) fn first_visible_row(&self, rows: usize) -> usize {
        let rows = rows.max(1);
        self.offset.clamp(
            (self.selected + 1).saturating_sub(rows),
            self.selected.min(self.entries.len().saturating_sub(rows)),
        )
    }

    fn select(&mut self, index: usize, rows: usize) {
        self.offset = self.first_visible_row(rows);
        self.selected = index.min(self.entries.len().saturating_sub(1));
        self.offset = self.first_visible_row(rows);
        self.editing_path = false;
    }

    pub(super) fn activate(&mut self) {
        if self.editing_path {
            let value = &self.input.lines()[0];

            if value.is_empty() {
                self.message = Some("Enter a filename or path".into());
            } else {
                self.request(self.directory.join(value), false);
            }
        } else if let Some(entry) = self.entries.get(self.selected) {
            self.request(entry.path.clone(), entry.directory);
        }
    }

    pub(super) fn clear_click(&mut self) {
        self.last_click = None;
    }

    pub(super) fn key(&mut self, key: KeyEvent, rows: usize) {
        self.clear_click();

        let control = key.modifiers.contains(KeyModifiers::CONTROL);

        match key.code {
            KeyCode::Enter => self.activate(),
            KeyCode::Tab | KeyCode::BackTab => self.editing_path = !self.editing_path,
            KeyCode::Up | KeyCode::Down if self.editing_path => self.editing_path = false,
            KeyCode::Up => self.select(self.selected.saturating_sub(1), rows),
            KeyCode::Down => self.select(self.selected + 1, rows),
            KeyCode::PageUp => self.select(self.selected.saturating_sub(rows), rows),
            KeyCode::PageDown => self.select(self.selected + rows, rows),
            KeyCode::Home if !self.editing_path => self.select(0, rows),
            KeyCode::End if !self.editing_path => self.select(self.entries.len(), rows),
            KeyCode::Backspace if !self.editing_path => {
                if let Some(parent) = self.directory.parent() {
                    self.request(parent.to_owned(), true);
                }
            }

            KeyCode::Char('a' | 'u') if control => {
                self.editing_path = true;
                self.input.select_all();

                if key.code == KeyCode::Char('u') {
                    self.input.cut();
                }
            }

            KeyCode::Char(character)
                if !character.is_control()
                    && !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.editing_path = true;
                self.input.input(key);
            }

            KeyCode::Backspace
            | KeyCode::Delete
            | KeyCode::Left
            | KeyCode::Right
            | KeyCode::Home
            | KeyCode::End
                if self.editing_path =>
            {
                self.input.input(key);
            }

            _ => {}
        }
    }

    pub(super) fn paste(&mut self, text: &str) {
        self.clear_click();
        self.editing_path = true;

        let value: String = text
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .filter(|character| !character.is_control())
            .collect();
        self.input.insert_str(value);
    }

    pub(super) fn mouse(&mut self, mouse: MouseEvent, layout: &FileDialogLayout) {
        let point = Position::new(mouse.column, mouse.row);
        let rows = usize::from(layout.list.height);

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) if layout.list.contains(point) => {
                let index = self.first_visible_row(rows) + usize::from(point.y - layout.list.y);
                let now = Instant::now();
                let double_click = self.last_click.take().is_some_and(|(previous, time)| {
                    previous == index && now.duration_since(time) <= DOUBLE_CLICK_INTERVAL
                });

                if index < self.entries.len() {
                    self.select(index, rows);

                    if double_click {
                        self.activate();
                    } else {
                        self.last_click = Some((index, now));
                    }
                }
            }

            MouseEventKind::Down(MouseButton::Left) if layout.field.contains(point) => {
                self.clear_click();
                self.editing_path = true;
            }

            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
                if layout.list.contains(point) =>
            {
                self.clear_click();
                let index = if mouse.kind == MouseEventKind::ScrollUp {
                    self.selected.saturating_sub(1)
                } else {
                    self.selected + 1
                };
                self.select(index, rows);
            }

            MouseEventKind::Down(_) => self.clear_click(),
            _ => {}
        }
    }
}

fn list_directory(path: &Path) -> io::Result<Destination> {
    let directory = fs::canonicalize(path)?;
    let entries = list(&directory)?;

    Ok(Destination::Directory(directory, entries))
}

fn inspect_path(path: PathBuf, saving: bool) -> io::Result<Destination> {
    let metadata = match fs::metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if saving && error.kind() == io::ErrorKind::NotFound => {
            return Ok(Destination::File {
                path,
                exists: false,
            });
        }

        Err(error) => return Err(error),
    };

    if metadata.is_dir() {
        return list_directory(&path);
    }

    if !metadata.is_file() || (saving && fs::symlink_metadata(&path)?.is_symlink()) {
        return Err(io::Error::other(if saving {
            "Choose a regular file or enter a new filename"
        } else {
            "Choose a regular UTF-8 text file"
        }));
    }

    Ok(Destination::File { path, exists: true })
}

impl Desktop {
    pub(super) fn poll_file_dialog(&mut self) -> bool {
        
        let Some(Dialog::File(dialog)) = &mut self.dialog else {
            return false;
        };
        
        let Some(pending) = &dialog.pending else {
            return false;
        };
        
        let result = match pending.receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err(io::Error::other("File dialog worker stopped")),
        };
        
        let requested = pending.path.clone();
        dialog.pending = None;

        match result {
            Ok(Destination::Directory(path, entries)) => {
                dialog.directory = path;
                dialog.selected = usize::from(
                    entries.len() > 1 && entries.first().is_some_and(|entry| entry.parent),
                );
                dialog.offset = 0;
                dialog.entries = entries;
                dialog.clear_click();
            }

            Ok(Destination::File { path, exists }) => {
                if let Some(id) = dialog.editor {
                    if self.apps.iter().any(|(other, app)| {
                        *other != id && matches!(app, App::Editor(editor) if editor.path.as_ref() == Some(&path))
                    }) {
                        dialog.message = Some("This file is open in another editor".into());
                    } else if exists {
                        self.dialog_accept = false;
                        self.dialog = Some(Dialog::Confirm {
                            message: format!("Replace the existing file {}?", path.display()),
                            action: Confirm::OverwriteEditor(id, path),
                        });
                    } else {
                        self.dialog = None;
                        self.save_editor_to(id, path, false);
                    }
                } else {
                    self.dialog = None;
                    self.open_editor(path);
                }
            }

            Err(error) => dialog.message = Some(format!("{error}: {}", requested.display())),
        }

        true
    }

    pub(super) fn save_editor_to(&mut self, id: AppId, path: PathBuf, overwrite: bool) {
        if let Some(App::Editor(editor)) = self.apps.get_mut(&id) {
            editor.save_to(path, overwrite);
        }
    }
}
