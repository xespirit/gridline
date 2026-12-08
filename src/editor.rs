use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui_textarea::{CursorMove, TextArea};

mod paged;
mod search;
pub use paged::{PAGE_BYTES, PagedFile};
pub use search::{Search, SearchAction};

const MAX_FILE: u64 = 2 * 1024 * 1024;
static NEXT_SAVE: AtomicU64 = AtomicU64::new(0);

enum Event {
    Loaded(io::Result<Document>),
    Saved {
        path: PathBuf,
        snapshot: String,
        result: io::Result<()>,
    },
}

enum Document {
    Editable {
        text: Box<TextArea<'static>>,
        saved: Vec<String>,
        crlf: bool,
    },
    Paged(PagedFile),
}

pub struct Editor {
    pub path: Option<PathBuf>,
    pub text: TextArea<'static>,
    pub loading: bool,
    pub saving: bool,
    pub paged: Option<PagedFile>,
    pub viewport_rows: usize,
    pub search: Search,
    saved: Vec<String>,
    crlf: bool,
    written: Option<PathBuf>,
    sender: Sender<Event>,
    receiver: Receiver<Event>,
}

impl Default for Editor {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();

        Self {
            path: None,
            text: TextArea::default(),
            loading: false,
            saving: false,
            paged: None,
            viewport_rows: 20,
            search: Search::default(),
            saved: vec![String::new()],
            crlf: false,
            written: None,
            sender,
            receiver,
        }
    }
}

impl Editor {
    pub fn open(path: PathBuf) -> Self {
        let editor = Self {
            path: Some(path.clone()),
            loading: true,
            ..Self::default()
        };

        let sender = editor.sender.clone();

        thread::spawn(move || {
            let _ = sender.send(Event::Loaded(load_document(&path)));
        });

        editor
    }

    /// Returns the editable buffer; paged documents are read through `paged`.
    pub fn contents(&self) -> String {
        self.text.lines().join("\n")
    }

    pub fn dirty(&self) -> bool {
        !self.read_only() && self.text.lines() != self.saved
    }

    pub fn read_only(&self) -> bool {
        self.paged.is_some()
    }

    pub fn take_written_path(&mut self) -> Option<PathBuf> {
        self.written.take()
    }

    pub fn home(&mut self) {
        if let Some(paged) = &mut self.paged {
            paged.home();
        } else {
            self.text.move_cursor(CursorMove::Top);
            self.text.move_cursor(CursorMove::Head);
        }
    }

    pub fn last(&mut self) {
        if let Some(paged) = &mut self.paged {
            paged.last();
        } else {
            self.text.move_cursor(CursorMove::Bottom);
            self.text.move_cursor(CursorMove::End);
        }
    }

    pub fn scroll(&mut self, delta: isize) {
        if let Some(paged) = &mut self.paged {
            paged.scroll(delta);
        }
    }

    pub fn key(&mut self, key: KeyEvent) {
        if let Some(paged) = &mut self.paged {
            let page = self.viewport_rows.max(1) as isize;
            let step = if key.modifiers.contains(KeyModifiers::SHIFT) {
                20
            } else {
                1
            };

            match key.code {
                KeyCode::Up => paged.scroll(-1),
                KeyCode::Down => paged.scroll(1),
                KeyCode::PageUp => paged.scroll(-page),
                KeyCode::PageDown => paged.scroll(page),
                KeyCode::Home => paged.home(),
                KeyCode::End => paged.last(),
                KeyCode::Left => paged.pan(-step),
                KeyCode::Right => paged.pan(step),
                _ => {}
            }
        } else if !self.loading {
            self.text.input(key);
        }
    }

    pub fn paste(&mut self, text: &str) {
        if self.search.visible {
            self.search.paste(text);
        } else if !self.loading && !self.read_only() {
            self.text.insert_str(text.replace("\r\n", "\n"));
        }
    }

    pub fn save(&mut self, path: PathBuf) {
        let overwrite = self.path.as_ref() == Some(&path);
        self.save_to(path, overwrite);
    }

    pub(crate) fn save_to(&mut self, path: PathBuf, overwrite: bool) {
        if self.loading || self.saving || self.read_only() {
            return;
        }

        self.saving = true;

        let snapshot = self.contents();
        let bytes = if self.crlf {
            snapshot.replace('\n', "\r\n")
        } else {
            snapshot.clone()
        };

        let sender = self.sender.clone();

        thread::spawn(move || {
            let result = atomic_write(&path, bytes.as_bytes(), overwrite);
            let _ = sender.send(Event::Saved {
                path,
                snapshot,
                result,
            });
        });
    }

    pub fn poll(&mut self) -> (bool, Option<String>) {
        let mut changed = false;
        let mut notice = None;

        while let Ok(event) = self.receiver.try_recv() {
            changed = true;

            match event {
                Event::Loaded(result) => {
                    self.loading = false;

                    match result {
                        Ok(Document::Editable { text, saved, crlf }) => {
                            self.text = *text;
                            self.saved = saved;
                            self.crlf = crlf;
                        }

                        Ok(Document::Paged(paged)) => self.paged = Some(paged),
                        Err(error) => {
                            self.path = None;
                            notice = Some(format!("Cannot open file: {error}"));
                        }
                    }
                }

                Event::Saved {
                    path,
                    snapshot,
                    result,
                } => {
                    self.saving = false;

                    match result {
                        Ok(()) => {
                            notice = Some(format!("Saved {}", path.display()));
                            self.written = Some(path.clone());
                            self.path = Some(path);
                            self.saved = snapshot.split('\n').map(str::to_owned).collect();
                        }

                        Err(error) => {
                            notice = Some(format!("Cannot save {}: {error}", path.display()))
                        }
                    }
                }
            }
        }

        if let Some(paged) = &mut self.paged {
            let (page_changed, page_notice) = paged.poll();
            changed |= page_changed;
            notice = page_notice.or(notice);
        }

        (changed, notice)
    }
}

fn open_regular(path: &Path) -> io::Result<fs::File> {
    let mut options = OpenOptions::new();
    options.read(true);

    // A FIFO must not leave an editor worker waiting forever for a writer.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;

        options.custom_flags(libc::O_NONBLOCK);
    }

    let file = options.open(path)?;

    if !file.metadata()?.is_file() {
        return Err(io::Error::other("Select a regular UTF-8 text file"));
    }

    Ok(file)
}

fn load_document(path: &Path) -> io::Result<Document> {
    let file = open_regular(path)?;
    let size = file.metadata()?.len();

    if size > MAX_FILE {
        return Ok(Document::Paged(PagedFile::new(file, size)));
    }

    let content = read_small(file)?;
    let crlf = content.contains("\r\n");
    let saved: Vec<String> = content
        .replace("\r\n", "\n")
        .split('\n')
        .map(str::to_owned)
        .collect();

    let text = Box::new(TextArea::new(saved.clone()));

    Ok(Document::Editable { text, saved, crlf })
}

pub fn read_text(path: &Path) -> io::Result<String> {
    read_small(open_regular(path)?)
}

fn read_small(file: fs::File) -> io::Result<String> {
    let mut text = String::new();
    file.take(MAX_FILE + 1).read_to_string(&mut text)?;

    if text.len() as u64 > MAX_FILE || text.contains('\0') {
        return Err(io::Error::other(
            "Editor supports UTF-8 text files up to 2 MiB",
        ));
    }

    Ok(text)
}

pub fn atomic_write(path: &Path, bytes: &[u8], overwrite: bool) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    let permissions = match fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.is_file() => {
            return Err(io::Error::other(
                "Refusing to replace a directory or symlink",
            ));
        }

        Ok(_) if !overwrite => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Destination already exists; choose it to confirm replacement",
            ));
        }

        Ok(metadata) => Some(metadata.permissions()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };

    let temporary = parent.join(format!(
        ".gridline-save-{}-{}",
        std::process::id(),
        NEXT_SAVE.fetch_add(1, Ordering::Relaxed)
    ));

    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;

    let result = (|| {
        file.write_all(bytes)?;

        if let Some(permissions) = permissions {
            file.set_permissions(permissions)?;
        }

        file.sync_all()?;

        if overwrite {
            fs::rename(&temporary, path)
        } else {
            fs::hard_link(&temporary, path)?;

            fs::remove_file(&temporary)
        }
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }

    result
}
