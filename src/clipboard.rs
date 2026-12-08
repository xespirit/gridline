use std::{
    ffi::OsString,
    io::{self, Read, Write},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

pub const MAX_TEXT: usize = 1024 * 1024;

#[derive(Clone)]
struct Helper {
    program: OsString,
    args: Vec<&'static str>,
}

#[derive(Clone)]
struct Backend {
    copy: Helper,
    paste: Helper,
}

pub enum Event {
    Copied { system: bool },
    Pasted { target: u64, text: String },
    Failed(String),
}

pub struct Clipboard {
    local: Option<String>,
    backends: Vec<Backend>,
    sender: Sender<Event>,
    receiver: Receiver<Event>,
    busy: bool,
}

impl Default for Clipboard {
    fn default() -> Self {
        let mut clipboard = Self::local();

        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            clipboard.backends.push(Backend {
                copy: helper("wl-copy", &["--type", "text/plain;charset=utf-8"]),
                paste: helper("wl-paste", &["--no-newline", "--type", "text"]),
            });
        }

        if std::env::var_os("DISPLAY").is_some() {
            clipboard.backends.push(Backend {
                copy: helper("xclip", &["-selection", "clipboard", "-in"]),
                paste: helper("xclip", &["-selection", "clipboard", "-out"]),
            });
            clipboard.backends.push(Backend {
                copy: helper("xsel", &["--clipboard", "--input"]),
                paste: helper("xsel", &["--clipboard", "--output"]),
            });
        }

        clipboard
    }
}

impl Clipboard {
    /// An internal clipboard for headless sessions and isolated tests.
    pub fn local() -> Self {
        let (sender, receiver) = mpsc::channel();

        Self {
            local: None,
            backends: Vec::new(),
            sender,
            receiver,
            busy: false,
        }
    }

    fn begin(&mut self) -> io::Result<()> {
        if self.busy {
            return Err(io::Error::other(
                "Clipboard is busy; retry when the current action finishes",
            ));
        }

        self.busy = true;

        Ok(())
    }

    pub fn copy(&mut self, text: String) -> io::Result<()> {
        if text.len() > MAX_TEXT {
            return Err(io::Error::other("Clipboard text is limited to 1 MiB"));
        }

        self.begin()?;
        self.local = Some(text.clone());

        let backends = self.backends.clone();
        let sender = self.sender.clone();

        thread::spawn(move || {
            let event = match system(&backends, Some(&text)) {
                Ok(result) => Event::Copied {
                    system: result.is_some(),
                },

                Err(error) => Event::Failed(format!("Cannot copy to system clipboard: {error}")),
            };

            let _ = sender.send(event);
        });

        Ok(())
    }

    pub fn paste(&mut self, target: u64) -> io::Result<()> {
        self.begin()?;

        let local = self.local.clone();
        let backends = self.backends.clone();
        let sender = self.sender.clone();

        thread::spawn(move || {
            let result = system(&backends, None).and_then(|system| {
                system.or(local).ok_or_else(|| {
                    io::Error::other(
                        "No clipboard text; paste from your host terminal or copy text first",
                    )
                })
            });

            let event = match result {
                Ok(text) => Event::Pasted { target, text },
                Err(error) => Event::Failed(format!("Cannot paste clipboard: {error}")),
            };

            let _ = sender.send(event);
        });

        Ok(())
    }

    pub fn poll(&mut self) -> Option<Event> {
        let event = self.receiver.try_recv().ok()?;
        self.busy = false;

        Some(event)
    }
}

fn helper(program: &str, args: &[&'static str]) -> Helper {
    Helper {
        program: program.into(),
        args: args.to_vec(),
    }
}

fn system(backends: &[Backend], text: Option<&str>) -> io::Result<Option<String>> {
    let mut failure = None;

    for backend in backends {
        let helper = if text.is_some() {
            &backend.copy
        } else {
            &backend.paste
        };

        match run(helper, text, Duration::from_secs(3)) {
            Ok(bytes) => return String::from_utf8(bytes).map(Some).map_err(io::Error::other),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => failure = Some(error),
        }
    }

    match failure {
        Some(error) => Err(error),
        None => Ok(None),
    }
}

fn run(helper: &Helper, text: Option<&str>, timeout: Duration) -> io::Result<Vec<u8>> {
    let mut command = Command::new(&helper.program);
    command.args(&helper.args).stderr(Stdio::null());

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }

    let mut child = command
        .stdin(if text.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(if text.is_none() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .spawn()?;

    let input = text.map(str::to_owned);
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let (sender, receiver) = mpsc::sync_channel(1);

    thread::spawn(move || {
        let result = if let Some(text) = input {
            stdin
                .unwrap()
                .write_all(text.as_bytes())
                .map(|()| Vec::new())
        } else {
            let mut bytes = Vec::new();

            stdout
                .unwrap()
                .take(MAX_TEXT as u64 + 1)
                .read_to_end(&mut bytes)
                .map(|_| bytes)
        };

        let _ = sender.send(result);
    });

    let deadline = Instant::now() + timeout;
    let mut data = None;
    let result = loop {
        if data.is_none()
            && let Ok(result) = receiver.try_recv()
        {
            match result {
                Ok(bytes) if bytes.len() <= MAX_TEXT => data = Some(bytes),
                Ok(_) => break Err(io::Error::other("Clipboard text is limited to 1 MiB")),
                Err(error) => break Err(error),
            }
        }

        match child.try_wait() {
            Ok(Some(status)) if !status.success() => {
                break Err(io::Error::other(format!(
                    "{} exited with {status}",
                    helper.program.to_string_lossy()
                )));
            }

            Ok(Some(_)) if data.is_some() => break Ok(data.take().unwrap()),
            Ok(_) => {}
            Err(error) => break Err(error),
        }

        if Instant::now() >= deadline {
            break Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Clipboard helper timed out",
            ));
        }

        thread::sleep(Duration::from_millis(5));
    };

    if result.is_err() {
        #[cfg(unix)]
        unsafe {
            libc::kill(-(child.id() as i32), libc::SIGKILL);
        }

        let _ = child.kill();
    }

    let _ = child.wait();

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(clipboard: &mut Clipboard) -> Event {
        let deadline = Instant::now() + Duration::from_secs(8);

        loop {
            if let Some(event) = clipboard.poll() {
                return event;
            }

            assert!(Instant::now() < deadline, "clipboard worker timed out");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn local_clipboard_round_trips_unicode_preserves_targets_and_rejects_overlapping_actions() {
        let mut clipboard = Clipboard::local();
        clipboard.copy("text 資料\nnext line".into()).unwrap();
        assert!(clipboard.paste(99).is_err());
        assert!(matches!(
            next(&mut clipboard),
            Event::Copied { system: false }
        ));
        clipboard.paste(99).unwrap();
        assert!(
            matches!(next(&mut clipboard), Event::Pasted { target: 99, text } if text == "text 資料\nnext line")
        );
        assert!(clipboard.poll().is_none());
        assert!(clipboard.copy("x".repeat(MAX_TEXT + 1)).is_err());

        let mut empty = Clipboard::local();
        empty.paste(1).unwrap();
        assert!(
            matches!(next(&mut empty), Event::Failed(error) if error.contains("No clipboard text"))
        );

        let _ = Clipboard::default(); // Discovery alone never reads the desktop clipboard.
    }

    #[test]
    fn helpers_use_stdin_for_literal_text_and_preserve_pasted_newlines() {
        let copy = helper(
            "/bin/sh",
            &["-c", "input=$(cat); test \"$input\" = '資料 & $(literal)'"],
        );

        assert_eq!(
            run(&copy, Some("資料 & $(literal)"), Duration::from_secs(2)).unwrap(),
            b""
        );

        let paste = helper("/bin/sh", &["-c", "printf '資料\\nline\\n'"]);
        assert_eq!(
            run(&paste, None, Duration::from_secs(2)).unwrap(),
            "資料\nline\n".as_bytes()
        );

        let backend = Backend { copy, paste };
        let mut clipboard = Clipboard::local();
        clipboard.backends.push(backend);
        clipboard.copy("資料 & $(literal)".into()).unwrap();
        assert!(matches!(
            next(&mut clipboard),
            Event::Copied { system: true }
        ));
        clipboard.paste(42).unwrap();
        assert!(
            matches!(next(&mut clipboard), Event::Pasted { target: 42, text } if text == "資料\nline\n")
        );
    }

    #[test]
    fn missing_helpers_fall_back_but_native_errors_do_not_paste_old_cached_text() {
        let missing = helper("/gridline-no-such-clipboard-helper", &[]);
        let mut clipboard = Clipboard::local();
        clipboard.backends.push(Backend {
            copy: missing.clone(),
            paste: missing,
        });
        clipboard.copy("cached".into()).unwrap();
        assert!(matches!(
            next(&mut clipboard),
            Event::Copied { system: false }
        ));
        clipboard.paste(1).unwrap();
        assert!(matches!(next(&mut clipboard), Event::Pasted { text, .. } if text == "cached"));

        let failure = helper("/bin/sh", &["-c", "exit 7"]);
        clipboard.backends.push(Backend {
            copy: failure.clone(),
            paste: failure,
        });
        clipboard.paste(2).unwrap();
        assert!(matches!(next(&mut clipboard), Event::Failed(error) if error.contains("exited")));
        clipboard.copy("cached again".into()).unwrap();
        assert!(
            matches!(next(&mut clipboard), Event::Failed(error) if error.contains("Cannot copy"))
        );

        let invalid = helper("/bin/sh", &["-c", "printf '\\377'"]);
        assert!(
            system(
                &[Backend {
                    copy: invalid.clone(),
                    paste: invalid
                }],
                None
            )
            .is_err()
        );
    }

    #[test]
    fn clipboard_helpers_have_bounded_output_and_timeout_with_process_cleanup() {
        let excess = helper("/bin/sh", &["-c", "head -c 1048578 /dev/zero"]);
        assert!(
            run(&excess, None, Duration::from_secs(2))
                .unwrap_err()
                .to_string()
                .contains("1 MiB")
        );

        let stalled = helper("/bin/sh", &["-c", "sleep 5"]);
        assert_eq!(
            run(&stalled, None, Duration::from_millis(25))
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
        assert!(
            run(
                &helper("/bin/sh", &["-c", "exit 4"]),
                Some(&"x".repeat(MAX_TEXT)),
                Duration::from_secs(2)
            )
            .is_err()
        );
    }
}
