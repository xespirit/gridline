use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    sync::mpsc::{self, Receiver, SyncSender, TrySendError},
    thread,
};

pub const PAGE_BYTES: usize = 64 * 1024;
const LINE_BYTES: usize = 4096;

enum Target {
    At(u64),
    Before(u64),
    End,
}

struct Request {
    generation: u64,
    target: Target,
}

struct Page {
    size: u64,
    start: u64,
    end: u64,
    lines: Vec<String>,
}

struct Reply {
    generation: u64,
    bottom: bool,
    page: io::Result<Page>,
}

pub struct PagedFile {
    pub size: u64,
    pub start: u64,
    pub end: u64,
    pub lines: Vec<String>,
    pub row: usize,
    pub column: u16,
    pub loading: bool,
    viewport: usize,
    generation: u64,
    sender: SyncSender<Request>,
    pending: Option<Request>,
    receiver: Receiver<Reply>,
    notice: Option<String>,
}

impl PagedFile {
    pub(super) fn new(mut file: File, size: u64) -> Self {
        let (sender, requests) = mpsc::sync_channel::<Request>(1);
        let (replies, receiver) = mpsc::sync_channel(1);
        thread::spawn(move || {
            while let Ok(mut request) = requests.recv() {
                // Keep only the latest jump if input outruns the disk.
                while let Ok(next) = requests.try_recv() {
                    request = next;
                }

                let bottom = matches!(request.target, Target::Before(_) | Target::End);
                let reply = Reply {
                    generation: request.generation,
                    bottom,
                    page: read_page(&mut file, request.target),
                };

                if replies.send(reply).is_err() {
                    break;
                }
            }
        });

        let mut reader = Self {
            size,
            start: 0,
            end: 0,
            lines: Vec::new(),
            row: 0,
            column: 0,
            loading: false,
            viewport: 20,
            generation: 0,
            sender,
            pending: None,
            receiver,
            notice: None,
        };

        reader.home();

        reader
    }

    fn request(&mut self, target: Target) {
        self.generation = self.generation.wrapping_add(1);
        self.loading = true;
        self.pending = Some(Request {
            generation: self.generation,
            target,
        });
        self.flush_request();
    }

    fn flush_request(&mut self) {
        if let Some(request) = self.pending.take() {
            match self.sender.try_send(request) {
                Ok(()) => {}
                Err(TrySendError::Full(request)) => self.pending = Some(request),
                Err(TrySendError::Disconnected(_)) => {
                    self.loading = false;
                    self.notice = Some("The file reader stopped".into());
                }
            }
        }
    }

    pub fn home(&mut self) {
        self.request(Target::At(0));
    }

    pub fn last(&mut self) {
        self.request(Target::End);
    }

    pub fn set_viewport(&mut self, rows: usize) {
        self.viewport = rows.max(1);
        self.row = self.row.min(self.lines.len().saturating_sub(self.viewport));
    }

    pub fn scroll(&mut self, delta: isize) {
        if self.loading {
            return;
        }

        let bottom = self.lines.len().saturating_sub(self.viewport);

        if delta > 0 && self.row == bottom && self.end < self.size {
            self.request(Target::At(self.end));
        } else if delta < 0 && self.row == 0 && self.start > 0 {
            self.request(Target::Before(self.start));
        } else {
            self.row = self.row.saturating_add_signed(delta).min(bottom);
        }
    }

    pub fn pan(&mut self, delta: i32) {
        self.column = i32::from(self.column)
            .saturating_add(delta)
            .clamp(0, i32::from(u16::MAX)) as u16;
    }

    pub fn poll(&mut self) -> (bool, Option<String>) {
        let mut notice = self.notice.take();
        let mut changed = notice.is_some();

        while let Ok(reply) = self.receiver.try_recv() {
            if reply.generation != self.generation {
                continue;
            }

            changed = true;
            self.loading = false;

            match reply.page {
                Ok(page) => {
                    self.size = page.size;
                    self.start = page.start;
                    self.end = page.end;
                    self.lines = page.lines;
                    self.row = if reply.bottom {
                        self.lines.len().saturating_sub(self.viewport)
                    } else {
                        0
                    };
                }

                Err(error) => notice = Some(format!("Cannot read file page: {error}")),
            }
        }

        self.flush_request();

        (changed, notice)
    }
}

fn read_page(file: &mut File, target: Target) -> io::Result<Page> {
    let size = file.metadata()?.len();
    let (start, limit) = match target {
        Target::At(offset) => (offset.min(size), size),
        Target::Before(offset) => {
            let end = offset.min(size);

            (end.saturating_sub(PAGE_BYTES as u64), end)
        }

        Target::End => (size.saturating_sub(PAGE_BYTES as u64), size),
    };

    file.seek(SeekFrom::Start(start))?;

    let mut bytes = Vec::with_capacity(PAGE_BYTES);
    file.take((PAGE_BYTES as u64).min(limit - start))
        .read_to_end(&mut bytes)?;

    let skip = if start > 0 {
        bytes
            .iter()
            .take(3)
            .take_while(|byte| **byte & 0xc0 == 0x80)
            .count()
    } else {
        0
    };

    let bytes = &bytes[skip..];
    let valid = match std::str::from_utf8(bytes) {
        Ok(text) => text,
        Err(error)
            if error.error_len().is_none() && start + skip as u64 + (bytes.len() as u64) < size =>
        {
            std::str::from_utf8(&bytes[..error.valid_up_to()]).map_err(io::Error::other)?
        }

        Err(error) => return Err(io::Error::new(io::ErrorKind::InvalidData, error)),
    };

    if valid.contains('\0') {
        return Err(io::Error::other(
            "Select a UTF-8 text file; this page contains NUL bytes",
        ));
    }

    let page_start = start + skip as u64;
    let end = page_start + valid.len() as u64;
    let mut lines = Vec::new();

    for line in valid.split('\n') {
        let line: String = line
            .strip_suffix('\r')
            .unwrap_or(line)
            .chars()
            .map(|c| {
                if c.is_control() && c != '\t' {
                    '�'
                } else {
                    c
                }
            })
            .collect();

        if line.is_empty() {
            lines.push(line);
            continue;
        }

        let mut remaining = line.as_str();

        while !remaining.is_empty() {
            let mut end = LINE_BYTES.min(remaining.len());

            while !remaining.is_char_boundary(end) {
                end -= 1;
            }

            lines.push(remaining[..end].to_owned());
            remaining = &remaining[end..];
        }
    }

    if end < size && valid.ends_with('\n') {
        lines.pop();
    }

    Ok(Page {
        size,
        start: page_start,
        end,
        lines,
    })
}
