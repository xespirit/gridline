use std::{
    io::{Read, Write},
    path::Path,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
};

use anyhow::{Context, Result};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

mod selection;
pub use selection::Selection;

#[derive(Default)]
pub struct Responses(Vec<u8>);

impl vt100::Callbacks for Responses {
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        i1: Option<u8>,
        i2: Option<u8>,
        params: &[&[u16]],
        command: char,
    ) {
        if i2.is_some() {
            return;
        }

        let parameter = params.first().and_then(|p| p.first()).copied().unwrap_or(0);
        let answer = match (i1, command, parameter) {
            (None, 'n', 5) => "\x1b[0n".to_owned(),
            (None, 'n', 6) => {
                let (row, col) = screen.cursor_position();

                format!("\x1b[{};{}R", row + 1, col + 1)
            }

            (None, 'c', 0) => "\x1b[?1;0c".to_owned(),
            _ => return,
        };

        self.0.extend_from_slice(answer.as_bytes());
    }
}

pub struct TerminalSession {
    pub parser: vt100::Parser<Responses>,
    pub selection: Option<Selection>,
    selection_anchor: Option<ratatui::layout::Position>,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    input: SyncSender<Vec<u8>>,
    output: Receiver<std::io::Result<Vec<u8>>>,
    pub exited: bool,
    pub status: String,
    pub label: String,
}

impl TerminalSession {
    pub fn spawn(path: &Path) -> Result<Self> {
        let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into());

        Self::command(path, CommandBuilder::new(shell))
    }

    pub fn execute(path: &Path, directory: &Path) -> Result<Self> {
        let mut terminal = Self::command(directory, CommandBuilder::new(path.as_os_str()))?;
        terminal.label = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();

        Ok(terminal)
    }

    pub fn command(path: &Path, mut command: CommandBuilder) -> Result<Self> {
        let pair = native_pty_system().openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })?;

        command.cwd(path);
        command.env("TERM", "screen-256color");
        command.env("COLORTERM", "truecolor");

        let mut reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;
        let child = pair
            .slave
            .spawn_command(command)
            .context("start terminal process")?;

        drop(pair.slave);

        // At most 512 KiB per session in transit. Backpressure never drops bytes.
        let (tx, output) = mpsc::sync_channel(64);
        let (input, incoming) = mpsc::sync_channel::<Vec<u8>>(64);
        let errors = tx.clone();

        thread::spawn(move || {
            while let Ok(bytes) = incoming.recv() {
                if let Err(error) = writer.write_all(&bytes).and_then(|()| writer.flush()) {
                    let _ = errors.send(Err(error));
                    break;
                }
            }
        });

        thread::spawn(move || {
            let mut buffer = [0; 8192];

            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => {
                        if tx.send(Ok(buffer[..n].to_vec())).is_err() {
                            break;
                        }
                    }

                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(error) => {
                        let _ = tx.send(Err(error));
                        break;
                    }
                }
            }
        });

        Ok(Self {
            parser: vt100::Parser::new_with_callbacks(24, 80, 5000, Responses::default()),
            selection: None,
            selection_anchor: None,
            master: pair.master,
            child,
            input,
            output,
            exited: false,
            status: "running".into(),
            label: "Terminal".into(),
        })
    }

    pub fn poll(&mut self) -> Result<bool> {
        let mut changed = false;

        // Limit work per session so a noisy shell cannot starve input or peers.
        for _ in 0..64 {
            match self.output.try_recv() {
                Ok(Ok(bytes)) => {
                    self.clear_selection();
                    self.parser.process(&bytes);

                    let responses = std::mem::take(&mut self.parser.callbacks_mut().0);

                    if !responses.is_empty() {
                        self.write(&responses)?;
                    }

                    changed = true;
                }

                Ok(Err(error)) => {
                    self.status = format!("PTY: {error}");
                    changed = true;
                    break;
                }

                Err(_) => break,
            }
        }

        if !self.exited
            && let Some(status) = self.child.try_wait()?
        {
            self.exited = true;
            self.status = format!("exited {}", status.exit_code());
            changed = true;
        }

        Ok(changed)
    }

    pub fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        if rows == 0 || cols == 0 || self.parser.screen().size() == (rows, cols) {
            return Ok(());
        }

        self.master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        self.clear_selection();
        self.parser.screen_mut().set_size(rows, cols);

        Ok(())
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        if !self.exited {
            anyhow::ensure!(
                bytes.len() <= 1024 * 1024,
                "Terminal input is limited to 1 MiB per paste"
            );
            self.input
                .try_send(bytes.to_vec())
                .context("Terminal input queue is full or closed; retry after the child resumes")?;
        }

        Ok(())
    }

    pub fn key(&mut self, key: KeyEvent) -> Result<()> {
        self.clear_selection();

        if key.modifiers.contains(KeyModifiers::SHIFT)
            && matches!(key.code, KeyCode::PageUp | KeyCode::PageDown)
        {
            let current = self.parser.screen().scrollback();
            self.parser
                .screen_mut()
                .set_scrollback(if key.code == KeyCode::PageUp {
                    current.saturating_add(10)
                } else {
                    current.saturating_sub(10)
                });

            return Ok(());
        }

        self.parser.screen_mut().set_scrollback(0);

        let bytes = encode_key(key, self.parser.screen().application_cursor());

        self.write(&bytes)
    }

    pub fn paste(&mut self, text: &str) -> Result<()> {
        self.clear_selection();
        self.parser.screen_mut().set_scrollback(0);

        let text = text.replace('\x1b', "");

        if self.parser.screen().bracketed_paste() {
            self.write(format!("\x1b[200~{text}\x1b[201~").as_bytes())
        } else {
            self.write(text.as_bytes())
        }
    }

    pub fn mouse(&mut self, event: MouseEvent, x: u16, y: u16) -> Result<()> {
        let screen = self.parser.screen();
        let bytes = encode_mouse(
            event,
            x,
            y,
            screen.mouse_protocol_mode(),
            screen.mouse_protocol_encoding(),
        );

        if bytes.is_empty() {
            let offset = screen.scrollback();

            if let MouseEventKind::ScrollUp | MouseEventKind::ScrollDown = event.kind {
                self.clear_selection();
                self.parser.screen_mut().set_scrollback(
                    if event.kind == MouseEventKind::ScrollUp {
                        offset.saturating_add(3)
                    } else {
                        offset.saturating_sub(3)
                    },
                );
            }
        }

        self.write(&bytes)
    }

    pub fn process_id(&self) -> Option<u32> {
        self.child.process_id()
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        if !self.exited {
            #[cfg(unix)]
            let foreground = self.master.process_group_leader();

            #[cfg(unix)]
            if let Some(group) = foreground {
                // The PTY has its own session; never signal our host's group.
                unsafe {
                    if group > 0 && group != libc::getpgrp() {
                        libc::kill(-group, libc::SIGHUP);
                    }
                }
            }

            let _ = self.child.kill();
            let _ = self.child.wait();

            #[cfg(unix)]
            if let Some(group) = foreground {
                unsafe {
                    if group > 0 && group != libc::getpgrp() {
                        libc::kill(-group, libc::SIGKILL);
                    }
                }
            }
        }
    }
}

pub fn encode_key(key: KeyEvent, application_cursor: bool) -> Vec<u8> {
    use KeyCode::*;

    let modifiers = key.modifiers;
    let parameter = 1
        + u8::from(modifiers.contains(KeyModifiers::SHIFT))
        + 2 * u8::from(modifiers.contains(KeyModifiers::ALT))
        + 4 * u8::from(modifiers.contains(KeyModifiers::CONTROL));

    let cursor = match key.code {
        Up => Some('A'),
        Down => Some('B'),
        Right => Some('C'),
        Left => Some('D'),
        Home => Some('H'),
        End => Some('F'),
        _ => None,
    };

    if let Some(code) = cursor {
        return if parameter > 1 {
            format!("\x1b[1;{parameter}{code}")
        } else if application_cursor {
            format!("\x1bO{code}")
        } else {
            format!("\x1b[{code}")
        }
        .into_bytes();
    }

    let mut text = match key.code {
        Char(character) if modifiers.contains(KeyModifiers::CONTROL) && character.is_ascii() => {
            vec![(character.to_ascii_uppercase() as u8) & 0x1f]
        }

        Char(character) => character.to_string().into_bytes(),
        Enter => vec![b'\r'],
        Tab => vec![b'\t'],
        BackTab => b"\x1b[Z".to_vec(),
        Backspace => vec![127],
        Esc => vec![27],
        F(n @ 1..=4) if parameter == 1 => format!("\x1bO{}", (b'P' + n - 1) as char).into_bytes(),
        Insert | Delete | PageUp | PageDown | F(1..=12) => {
            let number = match key.code {
                Insert => 2,
                Delete => 3,
                PageUp => 5,
                PageDown => 6,
                F(n) => [11, 12, 13, 14, 15, 17, 18, 19, 20, 21, 23, 24][n as usize - 1],
                _ => unreachable!(),
            };

            return if parameter > 1 {
                format!("\x1b[{number};{parameter}~")
            } else {
                format!("\x1b[{number}~")
            }
            .into_bytes();
        }

        _ => Vec::new(),
    };

    if modifiers.contains(KeyModifiers::ALT) && !text.is_empty() {
        text.insert(0, 27);
    }

    text
}

pub fn encode_mouse(
    event: MouseEvent,
    x: u16,
    y: u16,
    mode: vt100::MouseProtocolMode,
    encoding: vt100::MouseProtocolEncoding,
) -> Vec<u8> {
    use vt100::{MouseProtocolEncoding as Encoding, MouseProtocolMode as Mode};

    if mode == Mode::None {
        return Vec::new();
    }

    let button = |button| match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    };

    let mut code = match event.kind {
        MouseEventKind::Down(b) => button(b),
        MouseEventKind::Up(b) if mode != Mode::Press => button(b),
        MouseEventKind::Drag(b) if matches!(mode, Mode::ButtonMotion | Mode::AnyMotion) => {
            button(b) + 32
        }

        MouseEventKind::Moved if mode == Mode::AnyMotion => 35,
        MouseEventKind::ScrollUp => 64,
        MouseEventKind::ScrollDown => 65,
        _ => return Vec::new(),
    };

    if event.modifiers.contains(KeyModifiers::SHIFT) {
        code += 4;
    }

    if event.modifiers.contains(KeyModifiers::ALT) {
        code += 8;
    }

    if event.modifiers.contains(KeyModifiers::CONTROL) {
        code += 16;
    }

    let released = matches!(event.kind, MouseEventKind::Up(_));

    if encoding == Encoding::Sgr {
        return format!(
            "\x1b[<{code};{};{}{}",
            x + 1,
            y + 1,
            if released { 'm' } else { 'M' }
        )
        .into_bytes();
    }

    if x > 222 || y > 222 {
        return Vec::new();
    }

    if released {
        code = 3;
    }

    vec![27, b'[', b'M', code + 32, (x + 33) as u8, (y + 33) as u8]
}

#[cfg(test)]
mod tests {
    use super::Responses;

    #[test]
    fn terminal_queries_receive_only_supported_responses() {
        let mut parser = vt100::Parser::new_with_callbacks(24, 80, 0, Responses::default());
        parser.process(b"hello\x1b[5n\x1b[6n\x1b[c");

        assert_eq!(parser.callbacks().0, b"\x1b[0n\x1b[1;6R\x1b[?1;0c");

        let mut responses = Responses::default();
        let screen = parser.screen_mut();
        vt100::Callbacks::unhandled_csi(&mut responses, screen, None, Some(b'$'), &[&[5]], 'n');
        vt100::Callbacks::unhandled_csi(&mut responses, screen, Some(b'>'), None, &[&[0]], 'c');

        assert!(responses.0.is_empty());
    }
}
