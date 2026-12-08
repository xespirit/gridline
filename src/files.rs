use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs::{self, OpenOptions},
    io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Instant,
};

use crossterm::event::KeyModifiers;
use ratatui::widgets::ListState;
use ratatui_textarea::TextArea;

use crate::DOUBLE_CLICK_INTERVAL;

mod batch;
mod kind;
mod metadata;
mod path;
mod scroll;
mod selection;
mod transfer;
mod view;

pub use kind::FileKind;
pub use scroll::FileScrollbar;
pub(crate) use transfer::SAME_DIRECTORY_MOVE_NOTICE;
pub use view::{FileView, ItemLayout};

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: OsString,
    pub path: PathBuf,
    pub directory: bool,
    pub parent: bool,
    pub size: u64,
    pub executable: bool,
    pub modified: String,
    pub permissions: String,
}

pub struct Panel {
    pub path: PathBuf,
    pub entries: Vec<Entry>,
    pub selection: ListState,
    pub loading: bool,
    pub view: FileView,
    pub show_hidden: bool,
    pub path_input: Option<TextArea<'static>>,
    generation: u64,
    path_submission: Option<u64>,
    refresh_pending: bool,
    manual_scroll: bool,
    // None follows the cursor; Some(empty) explicitly selects nothing while retaining focus.
    selected_paths: Option<BTreeSet<PathBuf>>,
    selection_anchor: Option<PathBuf>,
}

impl Panel {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            entries: Vec::new(),
            selection: ListState::default(),
            loading: false,
            view: FileView::default(),
            show_hidden: false,
            path_input: None,
            generation: 0,
            path_submission: None,
            refresh_pending: false,
            manual_scroll: false,
            selected_paths: None,
            selection_anchor: None,
        }
    }

    pub fn selected(&self) -> Option<&Entry> {
        self.entries.get(self.selection.selected()?)
    }

    pub fn select(&mut self, delta: isize) {
        self.manual_scroll = false;

        if !self.entries.is_empty() {
            let next = self
                .selection
                .selected()
                .unwrap_or(0)
                .saturating_add_signed(delta)
                .min(self.entries.len() - 1);

            self.select_index(Some(next), KeyModifiers::NONE);
        }
    }
}

enum Event {
    Listing {
        pane: usize,
        generation: u64,
        path: PathBuf,
        result: io::Result<Vec<Entry>>,
    },
    Operation {
        result: io::Result<String>,
        created: Option<(usize, PathBuf)>,
    },
}

#[derive(Clone, Debug)]
pub enum Operation {
    CreateFile(PathBuf),
    Copy {
        source: PathBuf,
        destination: PathBuf,
    },
    Move {
        source: PathBuf,
        destination: PathBuf,
    },
    Delete(PathBuf),
    Mkdir(PathBuf),
    Batch(Vec<Operation>),
}

pub struct Files {
    pub panels: [Panel; 2],
    pub active: usize,
    pub busy: bool,
    sender: Sender<Event>,
    receiver: Receiver<Event>,
    last_click: Option<(usize, PathBuf, Instant)>,
    select_created: Option<(usize, PathBuf)>,
    written: Option<PathBuf>,
}

impl Files {
    pub fn new(path: PathBuf) -> Self {
        let (sender, receiver) = mpsc::channel();
        let mut files = Self {
            panels: [Panel::new(path.clone()), Panel::new(path)],
            active: 0,
            busy: false,
            sender,
            receiver,
            last_click: None,
            select_created: None,
            written: None,
        };

        files.panels[1].set_view(FileView::Details);
        files.refresh();

        files
    }

    pub fn navigate(&mut self, pane: usize, path: PathBuf) {
        self.last_click = None;

        let panel = &mut self.panels[pane];
        panel.path_input = None;
        panel.path_submission = None;
        panel.generation += 1;
        panel.loading = true;

        let generation = panel.generation;
        let show_hidden = panel.show_hidden;
        let sender = self.sender.clone();

        thread::spawn(move || {
            let (path, result) = match fs::canonicalize(&path) {
                Ok(resolved) => {
                    let result = list(&resolved).map(|mut entries| {
                        entries.retain(|entry| {
                            entry.parent
                                || show_hidden
                                || !entry.name.as_encoded_bytes().starts_with(b".")
                        });

                        entries
                    });

                    (resolved, result)
                }

                Err(error) => (path, Err(error)),
            };

            let _ = sender.send(Event::Listing {
                pane,
                generation,
                path,
                result,
            });
        });
    }

    pub fn refresh(&mut self) {
        for pane in 0..2 {
            self.navigate(pane, self.panels[pane].path.clone());
        }
    }

    pub fn refresh_directory(&mut self, directory: &Path) {
        for panel in &mut self.panels {
            if panel.path == directory || panel.loading {
                panel.refresh_pending = true;
            }
        }

        self.refresh_pending();
    }

    pub fn take_written_path(&mut self) -> Option<PathBuf> {
        self.written.take()
    }

    pub fn enter(&mut self) -> Option<PathBuf> {
        if self.panels[self.active].loading {
            return None;
        }

        self.last_click = None;

        let entry = self.panels[self.active].selected()?.clone();

        if entry.directory {
            self.navigate(self.active, entry.path);

            None
        } else {
            Some(entry.path)
        }
    }

    pub fn clear_click(&mut self) {
        self.last_click = None;
    }

    pub fn click(&mut self, pane: usize, index: Option<usize>, now: Instant) -> Option<PathBuf> {
        self.click_with_modifiers(pane, index, KeyModifiers::NONE, now)
    }

    pub fn click_with_modifiers(
        &mut self,
        pane: usize,
        index: Option<usize>,
        modifiers: KeyModifiers,
        now: Instant,
    ) -> Option<PathBuf> {
        self.active = pane;

        let panel = &mut self.panels[pane];

        if panel.loading {
            self.last_click = None;

            return None;
        }

        panel.select_index(index, modifiers);

        let Some(entry) = panel.selected() else {
            self.last_click = None;

            return None;
        };

        if modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::SHIFT) {
            self.last_click = None;

            return None;
        }

        let double = self
            .last_click
            .as_ref()
            .is_some_and(|(last_pane, path, previous)| {
                *last_pane == pane
                    && path == &entry.path
                    && now.saturating_duration_since(*previous) <= DOUBLE_CLICK_INTERVAL
            });

        self.last_click = Some((pane, entry.path.clone(), now));

        if double { self.enter() } else { None }
    }

    pub fn set_view(&mut self, view: FileView) {
        self.last_click = None;
        self.panels[self.active].set_view(view);
    }

    pub fn parent(&mut self) {
        if let Some(path) = self.panels[self.active].path.parent() {
            self.navigate(self.active, path.to_owned());
        }
    }

    pub fn transfer(&self, moving: bool) -> Option<Operation> {
        if self.panels.iter().any(|panel| panel.loading) {
            return None;
        }

        let sources = self.panels[self.active]
            .selected_entries()
            .map(|entry| entry.path.clone())
            .collect();

        Operation::transfer(sources, &self.panels[1 - self.active].path, moving)
    }

    pub fn deletion(&self) -> Option<Operation> {
        if self.panels[self.active].loading {
            return None;
        }

        let operations = self.panels[self.active]
            .selected_entries()
            .map(|entry| Operation::Delete(entry.path.clone()))
            .collect();

        Operation::group(operations)
    }

    pub fn perform(&mut self, operation: Operation) {
        if self.busy {
            return;
        }

        self.busy = true;

        let sender = self.sender.clone();
        let created = match &operation {
            Operation::CreateFile(path) => Some((self.active, path.clone())),
            _ => None,
        };

        thread::spawn(move || {
            let _ = sender.send(Event::Operation {
                result: operate(&operation),
                created,
            });
        });
    }

    pub fn poll(&mut self) -> (bool, Option<String>) {
        let mut changed = false;
        let mut notice = None;

        while let Ok(event) = self.receiver.try_recv() {
            changed = true;

            match event {
                Event::Listing {
                    pane,
                    generation,
                    path,
                    result,
                } => {
                    let panel = &mut self.panels[pane];

                    if generation != panel.generation {
                        continue;
                    }

                    panel.loading = false;

                    match result {
                        Ok(entries) => {
                            if panel.path_submission.take().is_some() {
                                panel.path_input = None;
                            }

                            let destination = self.select_created.as_ref();
                            let created = destination.filter(|(target, created)| {
                                *target == pane && created.parent() == Some(path.as_path())
                            });

                            let selected = created
                                .map(|(_, path)| path.clone())
                                .or_else(|| panel.selected().map(|entry| entry.path.clone()));

                            let same_path = panel.path == path;
                            let index = if same_path {
                                entries
                                    .iter()
                                    .position(|entry| Some(&entry.path) == selected.as_ref())
                            } else {
                                None
                            };

                            let offset = if same_path && created.is_none() && panel.manual_scroll {
                                panel.selection.offset()
                            } else {
                                panel.manual_scroll = false;

                                0
                            };

                            panel.path = path;
                            panel.entries = entries;

                            let selected = index.or_else(|| panel.default_selection());
                            panel.selection = ListState::default().with_selected(selected);
                            *panel.selection.offset_mut() = offset;
                            panel.restore_selection(same_path, created.is_some());

                            if created.is_some() {
                                self.select_created = None;
                            }
                        }

                        Err(error) => {
                            panel.path_submission = None;

                            notice = Some(format!("Cannot read {}: {error}", path.display()))
                        }
                    }
                }

                Event::Operation { result, created } => {
                    self.busy = false;
                    notice = Some(match result {
                        Ok(message) => {
                            self.written = created.as_ref().map(|(_, path)| path.clone());
                            self.select_created = created;

                            message
                        }

                        Err(error) => format!("File operation failed: {error}"),
                    });
                    self.refresh();
                }
            }
        }

        changed |= self.refresh_pending();

        (changed, notice)
    }

    fn refresh_pending(&mut self) -> bool {
        let mut changed = false;

        for pane in 0..2 {
            let panel = &mut self.panels[pane];

            // Finish navigation before reloading its destination.
            if panel.refresh_pending && !panel.loading {
                panel.refresh_pending = false;

                let input = panel.path_input.take();
                let path = panel.path.clone();
                self.navigate(pane, path);
                self.panels[pane].path_input = input;
                changed = true;
            }
        }

        changed
    }
}

pub fn list(path: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();

    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let metadata = entry.metadata()?;
        let modified = metadata::modified(&metadata);
        let permissions = metadata::permissions(&metadata);
        let target = metadata
            .file_type()
            .is_symlink()
            .then(|| fs::metadata(entry.path()).ok())
            .flatten();

        let metadata = target.as_ref().unwrap_or(&metadata);
        entries.push(Entry {
            name: entry.file_name(),
            path: entry.path(),
            directory: metadata.is_dir(),
            parent: false,
            size: metadata.len(),
            executable: executable(metadata),
            modified,
            permissions,
        });
    }

    entries.sort_by(|a, b| {
        b.directory
            .cmp(&a.directory)
            .then_with(|| a.name.cmp(&b.name))
    });

    if let Some(parent) = path.parent() {
        entries.insert(
            0,
            Entry {
                name: "..".into(),
                path: parent.to_owned(),
                directory: true,
                parent: true,
                size: 0,
                executable: false,
                modified: "-".into(),
                permissions: "-".into(),
            },
        );
    }

    Ok(entries)
}

fn executable(metadata: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }

    #[cfg(not(unix))]
    {
        let _ = metadata;

        false
    }
}

pub fn operate(operation: &Operation) -> io::Result<String> {
    let Some(operation) = transfer::prepare(operation, &mut BTreeSet::new())? else {
        return Ok(SAME_DIRECTORY_MOVE_NOTICE.into());
    };

    operate_prepared(&operation)
}

fn operate_prepared(operation: &Operation) -> io::Result<String> {
    match operation {
        Operation::Batch(operations) => batch::operate_batch(operations),

        Operation::CreateFile(path) => {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)?
                .sync_all()?;

            Ok(format!("Created {}", path.display()))
        }

        Operation::Mkdir(path) => {
            fs::create_dir(path)?;

            Ok(format!("Created {}", path.display()))
        }

        Operation::Delete(path) => {
            transfer::remove_entry(path)?;

            Ok(format!("Deleted {}", path.display()))
        }

        Operation::Copy {
            source,
            destination,
        }
        | Operation::Move {
            source,
            destination,
        } => {
            transfer::copy_entry(source, destination)?;

            if matches!(operation, Operation::Move { .. }) {
                transfer::remove_entry(source).map_err(|error| {
                    io::Error::new(
                        error.kind(),
                        format!(
                            "Copied to {}, but could not remove {}: {error}",
                            destination.display(),
                            source.display()
                        ),
                    )
                })?;
            }

            Ok(format!(
                "{} {} → {}",
                if matches!(operation, Operation::Move { .. }) {
                    "Moved"
                } else {
                    "Copied"
                },
                source.display(),
                destination.display()
            ))
        }
    }
}
