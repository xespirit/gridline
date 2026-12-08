#[path = "support/commander.rs"]
mod commander;
#[path = "support/header.rs"]
mod header;
#[path = "support/launch.rs"]
mod launch;
mod support;

use std::{fs, path::Path};

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use gridline::{
    desktop::{App, Command},
    geometry::Layout,
    terminal::{TerminalSession, encode_key, encode_mouse},
};
use portable_pty::CommandBuilder;

use header::wait_for_header_clock as wait_desktop_width;
use support::{TempDirectory, wait_until};

fn bash(path: &Path) -> TerminalSession {
    let mut command = CommandBuilder::new("/bin/bash");
    command.args(["--noprofile", "--norc"]);
    command.env("HISTFILE", "/dev/null");

    TerminalSession::command(path, command).expect("allocate a real shell PTY")
}

fn wait_screen(terminal: &mut TerminalSession, text: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);

    loop {
        terminal.poll().unwrap();

        let screen = terminal.parser.screen().contents();

        if screen.contains(text) {
            return;
        }

        assert!(
            std::time::Instant::now() < deadline,
            "Expected {text:?} in terminal:\n{screen}"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn key_encoding_preserves_shell_shortcuts_unicode_and_application_cursor_modes() {
    for (code, expected) in [
        (KeyCode::Enter, "\r"),
        (KeyCode::Tab, "\t"),
        (KeyCode::BackTab, "\x1b[Z"),
        (KeyCode::Backspace, "\x7f"),
        (KeyCode::Esc, "\x1b"),
        (KeyCode::Char('界'), "界"),
        (KeyCode::Up, "\x1b[A"),
        (KeyCode::Down, "\x1b[B"),
        (KeyCode::Left, "\x1b[D"),
        (KeyCode::Right, "\x1b[C"),
        (KeyCode::Home, "\x1b[H"),
        (KeyCode::End, "\x1b[F"),
        (KeyCode::Insert, "\x1b[2~"),
        (KeyCode::Delete, "\x1b[3~"),
        (KeyCode::PageUp, "\x1b[5~"),
        (KeyCode::PageDown, "\x1b[6~"),
        (KeyCode::F(1), "\x1bOP"),
        (KeyCode::F(4), "\x1bOS"),
        (KeyCode::F(5), "\x1b[15~"),
        (KeyCode::F(12), "\x1b[24~"),
    ] {
        assert_eq!(
            encode_key(KeyEvent::new(code, KeyModifiers::NONE), false),
            expected.as_bytes()
        );
    }

    assert_eq!(
        encode_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE), true),
        b"\x1bOA"
    );
    assert_eq!(
        encode_key(
            KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
            false
        ),
        [3]
    );
    assert_eq!(
        encode_key(
            KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL),
            false
        ),
        [7]
    );
    assert_eq!(
        encode_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::ALT), false),
        b"\x1bx"
    );
    assert_eq!(
        encode_key(KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL), false),
        b"\x1b[1;5D"
    );
    assert_eq!(
        encode_key(KeyEvent::new(KeyCode::Delete, KeyModifiers::SHIFT), false),
        b"\x1b[3;2~"
    );
    assert!(encode_key(KeyEvent::new(KeyCode::Null, KeyModifiers::NONE), false).is_empty());
}

#[test]
fn mouse_reporting_respects_requested_modes_coordinates_and_modifiers() {
    use vt100::{MouseProtocolEncoding as Encoding, MouseProtocolMode as Mode};

    let mut event = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 100,
        row: 50,
        modifiers: KeyModifiers::NONE,
    };

    assert!(encode_mouse(event, 2, 3, Mode::None, Encoding::Sgr).is_empty());
    assert_eq!(
        encode_mouse(event, 2, 3, Mode::PressRelease, Encoding::Sgr),
        b"\x1b[<0;3;4M"
    );
    event.kind = MouseEventKind::Up(MouseButton::Left);
    assert_eq!(
        encode_mouse(event, 2, 3, Mode::PressRelease, Encoding::Sgr),
        b"\x1b[<0;3;4m"
    );
    assert!(encode_mouse(event, 2, 3, Mode::Press, Encoding::Sgr).is_empty());
    assert_eq!(
        encode_mouse(event, 2, 3, Mode::PressRelease, Encoding::Default),
        [27, b'[', b'M', 35, 35, 36]
    );

    event.kind = MouseEventKind::Drag(MouseButton::Right);
    assert!(encode_mouse(event, 2, 3, Mode::PressRelease, Encoding::Sgr).is_empty());
    event.modifiers = KeyModifiers::SHIFT | KeyModifiers::ALT | KeyModifiers::CONTROL;
    assert_eq!(
        encode_mouse(event, 2, 3, Mode::ButtonMotion, Encoding::Sgr),
        b"\x1b[<62;3;4M"
    );
    event.kind = MouseEventKind::Moved;
    assert!(!encode_mouse(event, 2, 3, Mode::AnyMotion, Encoding::Sgr).is_empty());
    event.kind = MouseEventKind::ScrollUp;
    assert!(!encode_mouse(event, 2, 3, Mode::PressRelease, Encoding::Sgr).is_empty());
    event.kind = MouseEventKind::ScrollDown;
    assert!(!encode_mouse(event, 2, 3, Mode::PressRelease, Encoding::Sgr).is_empty());
    event.kind = MouseEventKind::Down(MouseButton::Middle);
    assert!(encode_mouse(event, 250, 0, Mode::PressRelease, Encoding::Default).is_empty());
    assert!(encode_mouse(event, 0, 250, Mode::PressRelease, Encoding::Default).is_empty());
}

#[test]
fn two_real_shells_keep_processes_and_environment_through_window_changes() {
    let directory = TempDirectory::new();
    let mut first = bash(&directory.0);
    let mut second = bash(&directory.0);
    first
        .write(b"export GRIDLINE_TEST=one; printf 'VALUE_%s\\n' \"$GRIDLINE_TEST\"\n")
        .unwrap();
    second
        .write(b"export GRIDLINE_TEST=two; printf 'VALUE_%s\\n' \"$GRIDLINE_TEST\"\n")
        .unwrap();
    wait_screen(&mut first, "VALUE_one");
    wait_screen(&mut second, "VALUE_two");
    first.resize(17, 61).unwrap();
    first.resize(0, 0).unwrap();
    assert_eq!(first.parser.screen().size(), (17, 61));
    first.write(b"stty size\n").unwrap();
    wait_screen(&mut first, "17 61");

    let first_pid = first.process_id();
    let second_pid = second.process_id();
    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    desktop.add(App::Terminal(Box::new(first)));

    let second_window = desktop.add(App::Terminal(Box::new(second)));
    let terminal_ids: Vec<_> = desktop
        .apps
        .iter()
        .filter_map(|(id, app)| matches!(app, App::Terminal(_)).then_some(*id))
        .collect();

    for layout in [
        Layout::Commander,
        Layout::Editing,
        Layout::Floating,
        Layout::Dashboard,
        Layout::Grid,
    ] {
        desktop.command(Command::Arrange(layout));
        desktop.resize(ratatui::layout::Rect::new(0, 0, 110, 36));
        desktop.poll();
    }

    desktop.focus(second_window);
    desktop.command(Command::Minimize);

    if let App::Terminal(terminal) = desktop.apps.get_mut(&terminal_ids[1]).unwrap() {
        terminal
            .write(b"printf 'HIDDEN_%s\\n' \"$GRIDLINE_TEST\"\n")
            .unwrap();
    }

    wait_until(|| {
        desktop.poll();

        matches!(&desktop.apps[&terminal_ids[1]], App::Terminal(terminal) if terminal.parser.screen().contents().contains("HIDDEN_two"))
    });

    desktop.command(Command::Restore);

    for (id, pid, token) in [
        (terminal_ids[0], first_pid, "one"),
        (terminal_ids[1], second_pid, "two"),
    ] {
        let App::Terminal(terminal) = desktop.apps.get_mut(&id).unwrap() else {
            panic!();
        };

        assert_eq!(terminal.process_id(), pid);
        terminal
            .write(b"printf 'PRESERVED_%s\\n' \"$GRIDLINE_TEST\"\n")
            .unwrap();
        wait_screen(terminal, &format!("PRESERVED_{token}"));
        terminal
            .key(KeyEvent::new(KeyCode::PageUp, KeyModifiers::SHIFT))
            .unwrap();
        terminal
            .key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::SHIFT))
            .unwrap();
        terminal
            .mouse(
                MouseEvent {
                    kind: MouseEventKind::ScrollUp,
                    column: 1,
                    row: 1,
                    modifiers: KeyModifiers::NONE,
                },
                1,
                1,
            )
            .unwrap();
        terminal
            .mouse(
                MouseEvent {
                    kind: MouseEventKind::ScrollDown,
                    column: 1,
                    row: 1,
                    modifiers: KeyModifiers::NONE,
                },
                1,
                1,
            )
            .unwrap();
        terminal.paste("printf 'PASTE_%s\\n' ok\n").unwrap();
        terminal
            .key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .unwrap();
        wait_screen(terminal, "PASTE_ok");
    }
}

#[test]
fn window_resizing_updates_real_ptys_without_restarting_shell_processes() {
    let directory = TempDirectory::new();
    let mut first = bash(&directory.0);
    let mut second = bash(&directory.0);
    first
        .write(b"export RESIZE_TEST=one; printf 'READY_%s\\n' \"$RESIZE_TEST\"\n")
        .unwrap();
    second
        .write(b"export RESIZE_TEST=two; printf 'READY_%s\\n' \"$RESIZE_TEST\"\n")
        .unwrap();
    wait_screen(&mut first, "READY_one");
    wait_screen(&mut second, "READY_two");

    let first_pid = first.process_id();
    let second_pid = second.process_id();
    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        ratatui::layout::Rect::new(0, 0, 160, 60),
    );

    let first_window = desktop.add(App::Terminal(Box::new(first)));
    let first_app = desktop.focused_app().unwrap();
    let second_window = desktop.add(App::Terminal(Box::new(second)));
    let second_app = desktop.focused_app().unwrap();

    for (kind, column, row) in [
        (MouseEventKind::Down(MouseButton::Left), 95, 10),
        (MouseEventKind::Drag(MouseButton::Left), 105, 10),
        (MouseEventKind::Up(MouseButton::Left), 105, 10),
        (MouseEventKind::Down(MouseButton::Left), 120, 28),
        (MouseEventKind::Drag(MouseButton::Left), 120, 31),
        (MouseEventKind::Up(MouseButton::Left), 120, 31),
    ] {
        desktop.event(Event::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }));
    }

    assert_eq!(desktop.layout, Layout::Commander);

    for (window_id, app_id, pid, token) in [
        (first_window, first_app, first_pid, "one"),
        (second_window, second_app, second_pid, "two"),
    ] {
        let window = desktop
            .windows
            .iter()
            .find(|window| window.id == window_id)
            .unwrap();

        let content = gridline::geometry::content(window.rect);
        let App::Terminal(terminal) = desktop.apps.get_mut(&app_id).unwrap() else {
            panic!();
        };

        assert_eq!(terminal.process_id(), pid);
        assert_eq!(
            terminal.parser.screen().size(),
            (content.height, content.width)
        );
        terminal
            .write(b"printf 'RESIZED_%s\\n' \"$RESIZE_TEST\"\n")
            .unwrap();
        wait_screen(terminal, &format!("RESIZED_{token}"));
        terminal.write(b"stty size\n").unwrap();
        wait_screen(terminal, &format!("{} {}", content.height, content.width));
    }

    desktop.focus(second_window);
    desktop.event(Event::Key(KeyEvent::new(
        KeyCode::Char('g'),
        KeyModifiers::CONTROL,
    )));
    desktop.event(Event::Key(KeyEvent::new(
        KeyCode::Char('r'),
        KeyModifiers::NONE,
    )));
    desktop.event(Event::Paste("MUST_NOT_REACH_THE_SHELL".into()));
    desktop.event(Event::Key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE)));
    desktop.event(Event::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)));
    desktop.event(Event::Key(KeyEvent::new(
        KeyCode::Enter,
        KeyModifiers::NONE,
    )));
    assert!(!desktop.is_resizing());

    let App::Terminal(terminal) = desktop.apps.get_mut(&second_app).unwrap() else {
        panic!();
    };

    assert_eq!(terminal.process_id(), second_pid);
    terminal
        .write(b"printf 'KEYBOARD_%s\\n' \"$RESIZE_TEST\"\n")
        .unwrap();
    wait_screen(terminal, "KEYBOARD_two");

    for edge in 0..4 {
        let before = desktop
            .windows
            .iter()
            .find(|window| window.id == second_window)
            .unwrap()
            .rect;

        let middle = (before.x + before.width / 2, before.y + before.height / 2);
        let (from, to) = match edge {
            0 => ((middle.0, before.y), (middle.0, before.y + 3)),
            1 => ((before.x, middle.1), (before.x + 3, middle.1)),
            2 => (
                (before.right() - 1, middle.1),
                (before.right() - 4, middle.1),
            ),

            _ => (
                (middle.0, before.bottom() - 1),
                (middle.0, before.bottom() - 4),
            ),
        };

        for (kind, (column, row)) in [
            (MouseEventKind::Down(MouseButton::Left), from),
            (MouseEventKind::Drag(MouseButton::Left), to),
            (MouseEventKind::Up(MouseButton::Left), to),
        ] {
            desktop.event(Event::Mouse(MouseEvent {
                kind,
                column,
                row,
                modifiers: if edge == 0 {
                    KeyModifiers::SHIFT
                } else {
                    KeyModifiers::NONE
                },
            }));
        }

        let after = desktop
            .windows
            .iter()
            .find(|window| window.id == second_window)
            .unwrap()
            .rect;

        assert_eq!(
            after.width,
            before.width - if edge == 1 || edge == 2 { 3 } else { 0 }
        );
        assert_eq!(
            after.height,
            before.height - if edge == 0 || edge == 3 { 3 } else { 0 }
        );

        let content = gridline::geometry::content(after);
        let App::Terminal(terminal) = desktop.apps.get_mut(&second_app).unwrap() else {
            panic!()
        };

        assert_eq!(terminal.process_id(), second_pid);
        assert_eq!(
            terminal.parser.screen().size(),
            (content.height, content.width)
        );
        terminal.write(b"stty size\n").unwrap();
        wait_screen(terminal, &format!("{} {}", content.height, content.width));
    }
}

#[test]
fn alt_drag_moves_a_terminal_without_forwarding_mouse_packets_or_restarting_its_child() {
    use gridline::geometry;
    use ratatui::layout::Rect;

    let directory = TempDirectory::new();
    let mut command = CommandBuilder::new("python3");
    command.args([
        "-u",
        "-c",
        concat!(
            "import os,tty; tty.setraw(0); ",
            "print('\\x1b[?1003h\\x1b[?1006hMOUSE_READY',flush=True); ",
            "data=b''\n",
            "while b'!' not in data: data+=os.read(0,4096)\n",
            "print('INPUT='+data.hex(),flush=True)"
        ),
    ]);

    let mut child = TerminalSession::command(&directory.0, command).unwrap();
    wait_screen(&mut child, "MOUSE_READY");

    let pid = child.process_id();
    let mut desktop = commander::with_area(directory.0.clone(), false, Rect::new(0, 0, 160, 60));
    let id = desktop.add(App::Terminal(Box::new(child)));
    let app = desktop.focused_app().unwrap();
    desktop.command(Command::Arrange(Layout::Floating));

    let before = desktop
        .windows
        .iter()
        .find(|window| window.id == id)
        .unwrap()
        .rect;

    let content = geometry::content(before);
    let from = (content.x + 5, content.y + 3);

    for (kind, column, row, modifiers) in [
        (
            MouseEventKind::Down(MouseButton::Left),
            from.0,
            from.1,
            KeyModifiers::ALT,
        ),
        (
            MouseEventKind::Drag(MouseButton::Left),
            from.0 + 5,
            from.1 + 2,
            KeyModifiers::NONE,
        ),
        (
            MouseEventKind::Up(MouseButton::Left),
            from.0 + 5,
            from.1 + 2,
            KeyModifiers::NONE,
        ),
    ] {
        desktop.event(Event::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers,
        }));
    }

    let after = desktop
        .windows
        .iter()
        .find(|window| window.id == id)
        .unwrap()
        .rect;

    assert_eq!(
        after,
        Rect::new(before.x + 5, before.y + 2, before.width, before.height)
    );

    let App::Terminal(child) = &desktop.apps[&app] else {
        panic!()
    };

    assert_eq!(child.process_id(), pid);
    desktop.event(Event::Key(KeyEvent::new(
        KeyCode::Char('!'),
        KeyModifiers::NONE,
    )));
    wait_until(|| {
        desktop.poll();

        matches!(&desktop.apps[&app], App::Terminal(child) if child.exited && child.parser.screen().contents().contains("INPUT=21"))
    });
}

#[test]
fn bracketed_paste_is_encoded_and_escape_delimiters_cannot_be_injected() {
    let directory = TempDirectory::new();
    let mut command = CommandBuilder::new("python3");
    command.args(["-u", "-c", "import os,tty; tty.setraw(0); print('READY',flush=True); print(os.read(0,4096).hex(),flush=True)"]);

    let mut terminal = TerminalSession::command(&directory.0, command).unwrap();
    wait_screen(&mut terminal, "READY");
    terminal.parser.process(b"\x1b[?2004h");
    terminal.paste("a\x1bb").unwrap();
    wait_screen(&mut terminal, "1b5b3230307e61621b5b3230317e");

    wait_until(|| {
        terminal.poll().unwrap();

        terminal.exited
    });

    terminal.write(b"ignored after exit").unwrap();
    assert!(terminal.status.contains("exited 0"));
}

#[test]
fn desktop_forwards_f10_to_terminal_apps_and_keeps_its_prefix_available() {
    let directory = TempDirectory::new();
    let mut command = CommandBuilder::new("python3");
    command.args(["-u", "-c", "import os,tty; tty.setraw(0); print('READY',flush=True); print(os.read(0,4096).hex(),flush=True)"]);

    let mut terminal = TerminalSession::command(&directory.0, command).unwrap();
    wait_screen(&mut terminal, "READY");

    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    desktop.add(App::Terminal(Box::new(terminal)));

    let id = desktop.focused_app().unwrap();
    desktop.event(Event::Key(KeyEvent::new(
        KeyCode::F(10),
        KeyModifiers::NONE,
    )));

    wait_until(|| {
        desktop.poll();

        matches!(&desktop.apps[&id], App::Terminal(terminal) if terminal.parser.screen().contents().contains("1b5b32317e"))
    });

    assert!(desktop.menu.is_none());
    desktop.event(Event::Key(KeyEvent::new(
        KeyCode::Char('g'),
        KeyModifiers::CONTROL,
    )));
    desktop.event(Event::Key(KeyEvent::new(
        KeyCode::Char('p'),
        KeyModifiers::NONE,
    )));
    assert_eq!(desktop.menu, Some((0, 0)));
}

#[test]
fn vim_edits_and_saves_a_real_file_across_resize_and_alternate_screen() {
    let directory = TempDirectory::new();
    let path = directory.0.join("vim.txt");
    fs::write(&path, "VIM_ORIGINAL\n").unwrap();

    let mut command = CommandBuilder::new("vim");
    command.args(["-Nu", "NONE", "-n", "-i", "NONE"]);
    command.arg(&path);

    let mut terminal = TerminalSession::command(&directory.0, command).unwrap();
    wait_screen(&mut terminal, "VIM_ORIGINAL");
    assert!(terminal.parser.screen().alternate_screen());
    terminal.resize(19, 67).unwrap();
    terminal.write(b"GoADDED_IN_GRIDLINE").unwrap();
    terminal
        .key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
        .unwrap();
    terminal.write(b":wq\r").unwrap();

    wait_until(|| {
        terminal.poll().unwrap();

        terminal.exited && !terminal.parser.screen().alternate_screen()
    });

    assert!(
        fs::read_to_string(path)
            .unwrap()
            .contains("ADDED_IN_GRIDLINE")
    );
    assert!(terminal.status.contains("exited 0"));
}

#[test]
fn less_scrolls_and_exits_after_resize() {
    let directory = TempDirectory::new();
    let path = directory.0.join("long.txt");
    fs::write(
        &path,
        (0..200)
            .map(|line| format!("LESS_LINE_{line:03}\n"))
            .collect::<String>(),
    )
    .unwrap();

    let mut command = CommandBuilder::new("less");
    command.env("LESSHISTFILE", "-");
    command.arg(&path);

    let mut terminal = TerminalSession::command(&directory.0, command).unwrap();
    wait_screen(&mut terminal, "LESS_LINE_000");
    terminal.resize(16, 60).unwrap();
    terminal
        .key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE))
        .unwrap();
    wait_until(|| {
        terminal.poll().unwrap();

        terminal.parser.screen().contents().lines().any(|line| {
            line.trim()
                .strip_prefix("LESS_LINE_")
                .and_then(|number| number.parse::<u16>().ok())
                .is_some_and(|number| number >= 10)
        })
    });
    terminal.write(b"q").unwrap();

    wait_until(|| {
        terminal.poll().unwrap();

        terminal.exited
    });

    assert!(terminal.status.contains("exited 0"));
}

#[test]
fn complete_desktop_handles_real_input_resize_drag_and_terminal_cleanup() {
    let directory = TempDirectory::new();
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_gridline"));
    command.env("SHELL", "/bin/sh");
    command.env("HISTFILE", "/dev/null");

    let mut host = TerminalSession::command(&directory.0, command).unwrap();
    launch::commander(&mut host);
    wait_screen(&mut host, "GRIDLINE");
    assert!(host.parser.screen().alternate_screen());
    host.resize(35, 120).unwrap();
    wait_desktop_width(&mut host, 120);

    for (kind, column, row) in [
        (MouseEventKind::Down(MouseButton::Left), 71, 5),
        (MouseEventKind::Drag(MouseButton::Left), 80, 5),
        (MouseEventKind::Up(MouseButton::Left), 80, 5),
    ] {
        host.mouse(
            MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            },
            column,
            row,
        )
        .unwrap();
    }

    wait_screen(&mut host, "Layout resized");
    host.write(b"\x07r").unwrap();
    wait_screen(&mut host, "RESIZE");
    host.write(b"\x1b[C\r").unwrap();
    wait_screen(&mut host, "Window resized");

    for (kind, column, row) in [
        (MouseEventKind::Down(MouseButton::Left), 5, 3),
        (MouseEventKind::Drag(MouseButton::Left), 8, 5),
        (MouseEventKind::Up(MouseButton::Left), 8, 5),
    ] {
        host.mouse(
            MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            },
            column,
            row,
        )
        .unwrap();
    }

    wait_screen(&mut host, "DESKTOP");
    host.write(b"\x07t").unwrap();
    host.write(b"printf 'INNER_%s\\n' WORKS\r").unwrap();
    wait_screen(&mut host, "INNER_WORKS");
    host.write(b"\x07pQ").unwrap();
    wait_screen(&mut host, "Exit Gridline");
    host.write(b"y").unwrap();

    wait_until(|| {
        host.poll().unwrap();

        host.exited && !host.parser.screen().alternate_screen()
    });

    assert!(!host.parser.screen().bracketed_paste());
    assert_eq!(
        host.parser.screen().mouse_protocol_mode(),
        vt100::MouseProtocolMode::None
    );
    assert!(!host.parser.screen().hide_cursor());
    assert!(host.status.contains("exited 0"));
}

#[test]
fn complete_desktop_supports_mouse_folder_navigation_file_views_and_bare_q_confirmation() {
    let directory = TempDirectory::new();
    fs::create_dir(directory.0.join("alpha")).unwrap();
    fs::write(directory.0.join("alpha/inside.txt"), "inside").unwrap();
    fs::write(directory.0.join("note.txt"), "note").unwrap();

    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_gridline"));
    command.env("SHELL", "/bin/sh");

    let mut host = TerminalSession::command(&directory.0, command).unwrap();
    launch::commander(&mut host);
    host.resize(50, 160).unwrap();
    wait_desktop_width(&mut host, 160);
    wait_screen(&mut host, "Icons");
    wait_screen(&mut host, "alpha");

    // The second tile is alpha, after the parent-directory tile.
    for _ in 0..2 {
        for kind in [
            MouseEventKind::Down(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            host.mouse(
                MouseEvent {
                    kind,
                    column: 20,
                    row: 12,
                    modifiers: KeyModifiers::NONE,
                },
                20,
                12,
            )
            .unwrap();
        }
    }

    wait_screen(&mut host, "inside.txt");
    host.write(b"\x7f").unwrap();
    wait_screen(&mut host, "note.txt");
    host.write(b"\x1bv").unwrap();
    wait_screen(&mut host, "Files · View");
    host.write(b"D").unwrap();
    wait_screen(&mut host, "Size");
    host.write(b"\x1bv").unwrap();
    wait_screen(&mut host, "Files · View");
    host.write(b"I").unwrap();
    wait_until(|| {
        host.poll().unwrap();

        let screen = host.parser.screen().contents();

        screen.contains("Icons") && !screen.contains("Files · View")
    });

    host.write(b"Q").unwrap();
    wait_screen(&mut host, "Exit Gridline");
    host.write(b"n").unwrap();
    wait_until(|| {
        host.poll().unwrap();

        !host.parser.screen().contents().contains("Exit Gridline")
    });
    assert!(!host.exited);
    host.write(b"q").unwrap();
    wait_screen(&mut host, "Exit Gridline");
    host.write(b"y").unwrap();

    wait_until(|| {
        host.poll().unwrap();

        host.exited && !host.parser.screen().alternate_screen()
    });
    assert!(host.status.contains("exited 0"));
}

#[test]
fn full_desktop_runs_the_clock_from_a_right_click_menu_in_a_new_resizable_window() {
    let directory = TempDirectory::new();
    fs::create_dir(directory.0.join("alpha")).unwrap();
    fs::copy(
        env!("CARGO_BIN_EXE_gridline-clock"),
        directory.0.join("gridline-clock"),
    )
    .unwrap();

    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_gridline"));
    command.env("SHELL", "/bin/sh");

    let mut host = TerminalSession::command(&directory.0, command).unwrap();
    launch::commander(&mut host);
    host.resize(50, 160).unwrap();
    wait_desktop_width(&mut host, 160);
    wait_screen(&mut host, "gridline-clock");
    // Third tile: parent, alpha, gridline-clock.
    host.mouse(
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: 38,
            row: 12,
            modifiers: KeyModifiers::NONE,
        },
        38,
        12,
    )
    .unwrap();
    wait_screen(&mut host, "Item actions");
    wait_screen(&mut host, "Run in new window");
    host.write(b"R").unwrap();
    wait_screen(&mut host, "GRIDLINE CLOCK");
    assert!(host.parser.screen().contents().contains("Files"));
    host.resize(40, 140).unwrap();
    wait_desktop_width(&mut host, 140);
    host.write(b"\x07r").unwrap();
    wait_screen(&mut host, "RESIZE");
    host.write(b"\x1b[C\r").unwrap();
    wait_screen(&mut host, "Window resized");
    host.write(b"a").unwrap();
    wait_until(|| {
        host.poll().unwrap();

        host.parser
            .screen()
            .contents()
            .lines()
            .any(|line| line.contains(':') && line.contains(" UTC"))
    });
    host.write(b"q").unwrap();
    wait_screen(&mut host, "gridline-clock · exited 0");
    assert!(!host.exited);
    host.write(b"\x07q").unwrap();
    wait_screen(&mut host, "Exit Gridline");
    wait_screen(&mut host, "Cancel / Esc");
    host.write(b"\t\r").unwrap();
    wait_until(|| {
        host.poll().unwrap();

        host.exited && !host.parser.screen().alternate_screen()
    });
    assert!(host.status.contains("exited 0"));
}

#[test]
fn focused_terminal_cursor_is_visible_and_yields_to_focus_overlays_and_child_visibility() {
    use gridline::{geometry, theme, ui};
    use ratatui::{Terminal, backend::TestBackend, layout::Rect, style::Modifier};

    let directory = TempDirectory::new();
    let mut child = bash(&directory.0);
    child.write(b"printf 'CURSOR_%s\\n' ready\n").unwrap();
    wait_screen(&mut child, "CURSOR_ready");

    let mut desktop = commander::with_area(directory.0.clone(), false, Rect::new(0, 0, 160, 50));
    let files = desktop.windows[0].id;
    let id = desktop.add(App::Terminal(Box::new(child)));
    let app = desktop.focused_app().unwrap();
    let App::Terminal(child) = desktop.apps.get_mut(&app).unwrap() else {
        panic!()
    };

    child.parser.process(b"\x1b[?25h\x1b[H\x1b[2K");

    let content = geometry::content(
        desktop
            .windows
            .iter()
            .find(|window| window.id == id)
            .unwrap()
            .rect,
    );

    let point = (content.x, content.y);
    let mut terminal = Terminal::new(TestBackend::new(160, 50)).unwrap();
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let cursor = &terminal.backend().buffer()[point];
    assert_eq!(cursor.symbol(), "█");
    assert_eq!(cursor.fg, theme::ACCENT);
    assert_eq!(cursor.bg, theme::PANEL);

    desktop.focus(files);
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();
    assert_eq!(terminal.backend().buffer()[point].symbol(), " ");
    desktop.focus(id);
    desktop.menu = Some((0, 0));
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();
    assert_eq!(terminal.backend().buffer()[point].symbol(), " ");
    desktop.menu = None;

    let App::Terminal(child) = desktop.apps.get_mut(&app).unwrap() else {
        panic!()
    };

    child.parser.process(b"\x1b[?25l");
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();
    assert_eq!(terminal.backend().buffer()[point].symbol(), " ");

    let App::Terminal(child) = desktop.apps.get_mut(&app).unwrap() else {
        panic!()
    };

    child.parser.process(b"\x1b[?25h\x1b[7mX\x1b[0m\x1b[H");
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let cursor = &terminal.backend().buffer()[point];
    assert_eq!(cursor.symbol(), "X");
    assert_eq!(cursor.fg, theme::BACKGROUND);
    assert_eq!(cursor.bg, theme::ACCENT);
    assert!(!cursor.modifier.contains(Modifier::REVERSED));

    let App::Terminal(child) = desktop.apps.get_mut(&app).unwrap() else {
        panic!()
    };

    child.exited = true;
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();
    assert_ne!(terminal.backend().buffer()[point].bg, theme::ACCENT);
}

#[test]
fn complete_desktop_edits_the_path_by_mouse_and_shows_the_focused_shell_cursor() {
    use gridline::{geometry, ui};

    let directory = TempDirectory::new();
    fs::create_dir(directory.0.join("Queue 資料")).unwrap();
    fs::write(directory.0.join("Queue 資料/inside.txt"), "inside").unwrap();

    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_gridline"));
    command.env("SHELL", "/bin/sh");
    command.env_remove("NO_COLOR");

    let mut host = TerminalSession::command(&directory.0, command).unwrap();
    launch::commander(&mut host);
    host.resize(50, 160).unwrap();
    wait_desktop_width(&mut host, 160);
    wait_screen(&mut host, "Queue 資料");

    let workspace = geometry::workspace(ratatui::layout::Rect::new(0, 0, 160, 50));
    let files = geometry::tiled(workspace, Layout::Commander, 3)[0];
    let panel = ui::file_panels(geometry::content(files))[0];
    let field = ui::file_path_field(panel);

    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        host.mouse(
            MouseEvent {
                kind,
                column: field.x + 1,
                row: field.y,
                modifiers: KeyModifiers::NONE,
            },
            field.x + 1,
            field.y,
        )
        .unwrap();
    }

    host.write("Queue 資料\r".as_bytes()).unwrap();
    wait_screen(&mut host, "inside.txt");
    assert!(!host.parser.screen().contents().contains("Exit Gridline"));
    host.write(b"\x07t").unwrap();
    wait_screen(&mut host, "█");

    let cursors: Vec<_> = (0..50)
        .flat_map(|row| (0..160).map(move |column| (row, column)))
        .filter_map(|(row, column)| host.parser.screen().cell(row, column))
        .filter(|cell| cell.contents() == "█")
        .map(|cell| (cell.fgcolor(), cell.bgcolor()))
        .collect();

    assert!(
        cursors
            .iter()
            .any(|(fg, _)| *fg == vt100::Color::Rgb(102, 158, 237)),
        "cursor colors: {cursors:?}"
    );
    host.write(b"printf 'VISIBLE_%s\\n' cursor\r").unwrap();
    wait_screen(&mut host, "VISIBLE_cursor");
    host.write(b"\x07qy").unwrap();
    wait_until(|| {
        host.poll().unwrap();

        host.exited && !host.parser.screen().alternate_screen()
    });
    assert_eq!(host.status, "exited 0");
}

#[test]
fn terminal_default_colors_follow_the_black_theme_and_explicit_child_colors_are_preserved() {
    use gridline::{geometry, theme, ui};
    use ratatui::{Terminal, backend::TestBackend, layout::Rect, style::Color};

    let directory = TempDirectory::new();
    let mut command = CommandBuilder::new("/bin/sh");
    command.args(["-c", r"printf '\033[0mDEFAULT\033[31;44mCOLORED\033[0mEND'"]);

    let mut child = TerminalSession::command(&directory.0, command).unwrap();
    wait_screen(&mut child, "DEFAULTCOLOREDEND");

    let mut desktop = commander::with_area(directory.0.clone(), false, Rect::new(0, 0, 120, 40));
    let id = desktop.add(App::Terminal(Box::new(child)));
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let window = desktop
        .windows
        .iter()
        .find(|window| window.id == id)
        .unwrap();

    let content = geometry::content(window.rect);
    let buffer = terminal.backend().buffer();
    let normal = &buffer[(content.x, content.y)];
    assert_eq!(normal.symbol(), "D");
    assert_eq!(normal.fg, theme::TEXT);
    assert_eq!(normal.bg, theme::PANEL);

    let colored = &buffer[(content.x + 7, content.y)];
    assert_eq!(colored.symbol(), "C");
    assert_eq!(colored.fg, Color::Indexed(1));
    assert_eq!(colored.bg, Color::Indexed(4));
}

#[cfg(unix)]
#[test]
fn desktop_header_resolves_the_local_username_when_login_environment_is_missing() {
    const TEST_TIMEZONE: &str = "NPT-5:45";
    const TEST_ZONE_LABEL: &str = "NPT";
    const TEST_UTC_OFFSET_SECONDS: u64 = 20_700;
    const SECONDS_PER_MINUTE: u64 = 60;
    const MINUTES_PER_HOUR: u64 = 60;
    const HOURS_PER_DAY: u64 = 24;
    const SECONDS_PER_HOUR: u64 = SECONDS_PER_MINUTE * MINUTES_PER_HOUR;

    let directory = TempDirectory::new();
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_gridline"));
    command.env("SHELL", "/bin/sh");
    command.env_remove("USER");
    command.env_remove("LOGNAME");
    command.env("TZ", TEST_TIMEZONE);
    let seconds = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    };
    let local_clock = |seconds: u64| {
        let local = seconds + TEST_UTC_OFFSET_SECONDS;
        format!(
            "{:02}:{:02} {TEST_ZONE_LABEL}",
            local / SECONDS_PER_HOUR % HOURS_PER_DAY,
            local / SECONDS_PER_MINUTE % MINUTES_PER_HOUR
        )
    };
    let before = local_clock(seconds());

    let mut host = TerminalSession::command(&directory.0, command).unwrap();
    host.resize(50, 220).unwrap();
    wait_desktop_width(&mut host, 220);
    wait_screen(&mut host, "RAM");

    let header: String = (0..220)
        .filter_map(|column| host.parser.screen().cell(1, column))
        .map(|cell| cell.contents())
        .collect();

    assert!(header.contains('@'));
    assert!(!header.contains("unknown@"));
    assert!(header.contains(&before) || header.contains(&local_clock(seconds())));
    assert!(!header.contains("kernel"));
    host.write(b"\x07qy").unwrap();
    wait_until(|| {
        host.poll().unwrap();

        host.exited
    });
    assert_eq!(host.status, "exited 0");
}
