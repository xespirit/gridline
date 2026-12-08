#[path = "support/commander.rs"]
mod commander;
#[path = "support/header.rs"]
mod header;
#[path = "support/launch.rs"]
mod launch;
mod support;

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use gridline::{
    clipboard::Clipboard,
    desktop::{App, AppId, Command, Desktop, PointerShape},
    geometry,
    terminal::TerminalSession,
    theme, ui,
};
use portable_pty::CommandBuilder;
use ratatui::{Terminal, backend::TestBackend, layout::Rect};

use header::wait_for_header_clock;
use support::{TempDirectory, wait_until};

const RAW_CHILD: &str = "import os,tty\ntty.setraw(0)\nos.write(1,'\\x1b[2J\\x1b[Hcopy 資料 now\\r\\nsecond line\\r\\nREADY'.encode())\nreceived=b''\nwhile True:\n data=os.read(0,8192)\n if not data: break\n received+=data\n os.write(1,('\\r\\nINPUT='+received.hex()+'\\r\\n').encode())\n";

fn fixture(floating: bool) -> (TempDirectory, Desktop, AppId, Rect) {
    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(directory.0.clone(), false, Rect::new(0, 0, 180, 60));
    desktop.clipboard = Clipboard::local();

    let mut command = CommandBuilder::new("python3");
    command.args(["-u", "-c", RAW_CHILD]);

    let terminal = App::Terminal(Box::new(
        TerminalSession::command(&directory.0, command).unwrap(),
    ));

    let window = if floating {
        desktop.add_floating(terminal)
    } else {
        desktop.add(terminal)
    };

    let id = desktop.focused_app().unwrap();
    wait_until(|| {
        desktop.poll();

        terminal_mut(&mut desktop, id)
            .parser
            .screen()
            .contents()
            .contains("READY")
    });

    let body = geometry::content(
        desktop
            .windows
            .iter()
            .find(|item| item.id == window)
            .unwrap()
            .rect,
    );

    (directory, desktop, id, body)
}

fn terminal_mut(desktop: &mut Desktop, id: AppId) -> &mut TerminalSession {
    let App::Terminal(terminal) = desktop.apps.get_mut(&id).unwrap() else {
        panic!("terminal")
    };

    terminal
}

fn mouse(desktop: &mut Desktop, kind: MouseEventKind, x: u16, y: u16, modifiers: KeyModifiers) {
    desktop.event(Event::Mouse(MouseEvent {
        kind,
        column: x,
        row: y,
        modifiers,
    }));
}

fn select(
    desktop: &mut Desktop,
    body: Rect,
    start: (u16, u16),
    end: (u16, u16),
    modifiers: KeyModifiers,
) {
    mouse(
        desktop,
        MouseEventKind::Down(MouseButton::Left),
        body.x + start.0,
        body.y + start.1,
        modifiers,
    );
    mouse(
        desktop,
        MouseEventKind::Drag(MouseButton::Left),
        body.x + end.0,
        body.y + end.1,
        modifiers,
    );
    mouse(
        desktop,
        MouseEventKind::Up(MouseButton::Left),
        body.x + end.0,
        body.y + end.1,
        modifiers,
    );
}

fn key(desktop: &mut Desktop, code: KeyCode, modifiers: KeyModifiers) {
    desktop.event(Event::Key(KeyEvent::new(code, modifiers)));
}

fn prefix(desktop: &mut Desktop, character: char) {
    key(desktop, KeyCode::Char('g'), KeyModifiers::CONTROL);
    key(desktop, KeyCode::Char(character), KeyModifiers::NONE);
}

fn wait_notice(desktop: &mut Desktop, notice: &str) {
    wait_until(|| {
        desktop.poll();

        desktop.notice.contains(notice)
    });
}

fn wait_host(
    host: &mut TerminalSession,
    stage: &str,
    mut ready: impl FnMut(&TerminalSession) -> bool,
) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);

    loop {
        host.poll().unwrap();
        if ready(host) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "Host stage {stage} timed out ({}):\n{}",
            host.status,
            host.parser.screen().contents()
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn dragging_selects_only_terminal_text_in_tiled_and_floating_windows_and_highlights_wide_cells() {
    for floating in [false, true] {
        let (_directory, mut desktop, id, body) = fixture(floating);
        select(&mut desktop, body, (8, 0), (5, 0), KeyModifiers::NONE);
        assert_eq!(
            terminal_mut(&mut desktop, id).selected_text().as_deref(),
            Some("資料")
        );

        let mut screen = Terminal::new(TestBackend::new(180, 60)).unwrap();
        screen
            .draw(|frame| {
                ui::render(frame, &mut desktop);

                for x in 5..=8 {
                    assert_eq!(
                        frame.buffer_mut()[(body.x + x, body.y)].bg,
                        theme::SELECTION
                    );
                }
            })
            .unwrap();

        for x in [5, 7] {
            assert_eq!(
                screen.backend().buffer()[(body.x + x, body.y)].bg,
                theme::SELECTION
            );
        }

        assert_ne!(
            screen.backend().buffer()[(body.x - 1, body.y)].bg,
            theme::SELECTION
        );
        assert_ne!(
            screen.backend().buffer()[(body.x + 9, body.y)].bg,
            theme::SELECTION
        );
        prefix(&mut desktop, 'c');
        wait_notice(&mut desktop, "Copied");
        prefix(&mut desktop, 'v');
        wait_until(|| {
            desktop.poll();

            terminal_mut(&mut desktop, id)
                .parser
                .screen()
                .contents()
                .contains("INPUT=e8b387e69699")
        });
        assert!(terminal_mut(&mut desktop, id).selection.is_none());
    }
}

#[test]
fn right_click_copy_and_paste_are_modal_and_plain_click_does_not_select_a_character() {
    let (_directory, mut desktop, id, body) = fixture(true);
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        body.x,
        body.y,
        KeyModifiers::NONE,
    );
    mouse(
        &mut desktop,
        MouseEventKind::Up(MouseButton::Left),
        body.x,
        body.y,
        KeyModifiers::NONE,
    );
    assert!(terminal_mut(&mut desktop, id).selection.is_none());
    select(&mut desktop, body, (0, 0), (3, 0), KeyModifiers::NONE);
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Right),
        body.x + 3,
        body.y + 2,
        KeyModifiers::NONE,
    );
    assert!(desktop.terminal_menu.is_some());
    assert_eq!(desktop.pointer_shape(), PointerShape::Default);

    let mut screen = Terminal::new(TestBackend::new(180, 60)).unwrap();
    screen
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let text: String = screen
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();

    assert!(text.contains("Terminal actions"));
    key(&mut desktop, KeyCode::Char('c'), KeyModifiers::NONE);
    wait_notice(&mut desktop, "Copied");
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Right),
        body.x + 3,
        body.y + 2,
        KeyModifiers::NONE,
    );

    let menu = desktop.terminal_menu.as_ref().unwrap();
    let rect = ui::popup_rect(desktop.area, menu.anchor, 2);
    let area = ui::menu_body(rect);
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        area.x + 3,
        area.y + 1,
        KeyModifiers::NONE,
    );
    wait_until(|| {
        desktop.poll();

        terminal_mut(&mut desktop, id)
            .parser
            .screen()
            .contents()
            .contains("INPUT=636f7079")
    });
}

#[test]
fn clipboard_shortcuts_do_not_steal_ctrl_c_or_ctrl_v_from_the_child_and_paste_returns_to_live_output()
 {
    let (_directory, mut desktop, id, body) = fixture(false);
    select(&mut desktop, body, (0, 0), (3, 0), KeyModifiers::NONE);
    key(
        &mut desktop,
        KeyCode::Char('C'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    wait_notice(&mut desktop, "Copied");
    key(
        &mut desktop,
        KeyCode::Char('v'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    wait_until(|| {
        desktop.poll();

        terminal_mut(&mut desktop, id)
            .parser
            .screen()
            .contents()
            .contains("INPUT=636f7079")
    });
    key(&mut desktop, KeyCode::Char('c'), KeyModifiers::CONTROL);
    key(&mut desktop, KeyCode::Char('v'), KeyModifiers::CONTROL);
    wait_until(|| {
        desktop.poll();

        terminal_mut(&mut desktop, id)
            .parser
            .screen()
            .contents()
            .contains("636f70790316")
    });
    terminal_mut(&mut desktop, id)
        .parser
        .process(b"\r\n1\r\n2\r\n3");
    terminal_mut(&mut desktop, id)
        .parser
        .screen_mut()
        .set_scrollback(3);
    desktop.event(Event::Paste("paste 資料".into()));
    assert_eq!(
        terminal_mut(&mut desktop, id).parser.screen().scrollback(),
        0
    );
}

#[test]
fn applications_keep_mouse_reports_while_shift_drag_selects_locally_and_alt_drag_moves_the_window()
{
    let (_directory, mut desktop, id, body) = fixture(true);
    terminal_mut(&mut desktop, id)
        .parser
        .process(b"\x1b[?1000h\x1b[?1006h");
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        body.x,
        body.y,
        KeyModifiers::NONE,
    );
    assert!(terminal_mut(&mut desktop, id).selection.is_none());
    wait_until(|| {
        desktop.poll();

        terminal_mut(&mut desktop, id)
            .parser
            .screen()
            .contents()
            .contains("INPUT=")
    });
    terminal_mut(&mut desktop, id)
        .parser
        .process(b"\x1b[2J\x1b[Hcopy text");
    select(&mut desktop, body, (0, 0), (3, 0), KeyModifiers::SHIFT);
    assert_eq!(
        terminal_mut(&mut desktop, id).selected_text().as_deref(),
        Some("copy")
    );

    let bounds = desktop.windows.last().unwrap().rect;
    select(&mut desktop, body, (1, 2), (4, 3), KeyModifiers::ALT);
    assert_eq!(desktop.windows.last().unwrap().rect.x, bounds.x + 3);
    assert_eq!(desktop.windows.last().unwrap().rect.y, bounds.y + 1);
}

#[test]
fn paste_results_are_cancelled_when_focus_changes_or_a_dialog_opens() {
    for dialog in [false, true] {
        let (_directory, mut desktop, id, body) = fixture(true);
        select(&mut desktop, body, (0, 0), (3, 0), KeyModifiers::NONE);
        desktop.command(Command::TerminalCopy);
        wait_notice(&mut desktop, "Copied");
        desktop.command(Command::TerminalPaste);

        if dialog {
            desktop.command(Command::Help);
        } else {
            desktop.command(Command::Editor);
        }

        wait_notice(&mut desktop, "Paste cancelled");
        assert!(
            !terminal_mut(&mut desktop, id)
                .parser
                .screen()
                .contents()
                .contains("INPUT=")
        );
    }
}

#[test]
fn multiline_selection_respects_soft_wraps_scrollback_and_clear_on_resize() {
    let (_directory, mut desktop, id, body) = fixture(true);
    let terminal = terminal_mut(&mut desktop, id);
    terminal
        .parser
        .process(b"\x1b[2J\x1b[Hfirst line\r\nsecond line");
    select(&mut desktop, body, (0, 0), (5, 1), KeyModifiers::NONE);
    assert_eq!(
        terminal_mut(&mut desktop, id).selected_text().as_deref(),
        Some("first line\nsecond")
    );
    key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
    assert!(terminal_mut(&mut desktop, id).selection.is_none());

    let terminal = terminal_mut(&mut desktop, id);
    terminal.resize(4, 10).unwrap();
    terminal.parser.process(b"\x1b[2J\x1b[H0123456789ABC");
    terminal.begin_selection(0, 0);
    terminal.extend_selection(2, 1);
    assert_eq!(terminal.selected_text().as_deref(), Some("0123456789ABC"));
    terminal.resize(5, 11).unwrap();
    assert!(terminal.selection.is_none());
    terminal.parser =
        vt100::Parser::new_with_callbacks(5, 11, 5000, gridline::terminal::Responses::default());
    terminal
        .parser
        .process(b"old0\r\nold1\r\nold2\r\nold3\r\nold4\r\nnew\r\n");
    terminal.parser.screen_mut().set_scrollback(1);
    assert_eq!(terminal.parser.screen().scrollback(), 1);
    terminal.begin_selection(0, 0);
    terminal.extend_selection(10, 0);
    assert_eq!(terminal.selected_text().as_deref(), Some("old1"));
}

#[test]
fn insert_shortcuts_and_middle_click_use_the_selected_terminal_and_capture_drag_outside_its_border()
{
    let (_directory, mut desktop, id, body) = fixture(true);
    select(&mut desktop, body, (0, 0), (3, 0), KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Insert, KeyModifiers::CONTROL);
    wait_notice(&mut desktop, "Copied");
    key(&mut desktop, KeyCode::Insert, KeyModifiers::SHIFT);
    wait_notice(&mut desktop, "Pasted");

    let files = desktop.windows[0].id;
    desktop.focus(files);
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Middle),
        body.x + 4,
        body.y + 2,
        KeyModifiers::NONE,
    );
    assert_eq!(desktop.focused_app(), Some(id));
    wait_until(|| {
        desktop.poll();

        terminal_mut(&mut desktop, id)
            .parser
            .screen()
            .contents()
            .contains("INPUT=636f7079636f7079")
    });
    terminal_mut(&mut desktop, id)
        .parser
        .process(b"\x1b[2J\x1b[Hcopy text");
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        body.x + 4,
        body.y,
        KeyModifiers::NONE,
    );
    mouse(
        &mut desktop,
        MouseEventKind::Drag(MouseButton::Left),
        body.x - 3,
        body.y,
        KeyModifiers::NONE,
    );
    assert_eq!(desktop.pointer_shape(), PointerShape::Default);
    mouse(
        &mut desktop,
        MouseEventKind::Up(MouseButton::Left),
        body.x - 3,
        body.y,
        KeyModifiers::NONE,
    );
    assert_eq!(
        terminal_mut(&mut desktop, id).selected_text().as_deref(),
        Some("copy ")
    );

    for (width, height) in [(25, 10), (8, 5), (1, 1)] {
        desktop.open_terminal_context(id, ratatui::layout::Position::new(170, 50));
        desktop.resize(Rect::new(0, 0, width, height));
        desktop.open_terminal_context(id, ratatui::layout::Position::new(170, 50));

        let mut screen = Terminal::new(TestBackend::new(width, height)).unwrap();
        screen
            .draw(|frame| ui::render(frame, &mut desktop))
            .unwrap();
    }
}

#[cfg(unix)]
#[test]
fn real_host_mouse_copy_paste_uses_isolated_system_clipboard_helpers() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    let directory = TempDirectory::new();
    let shell = directory.0.join("test-shell");
    fs::write(&shell, format!("#!/usr/bin/python3\n{RAW_CHILD}")).unwrap();

    let clipboard = directory.0.join("clipboard.txt");

    for (name, body) in [
        ("wl-copy", "#!/bin/sh\ncat > \"$GRIDLINE_TEST_CLIPBOARD\"\n"),
        ("wl-paste", "#!/bin/sh\ncat \"$GRIDLINE_TEST_CLIPBOARD\"\n"),
    ] {
        let path = directory.0.join(name);
        fs::write(&path, body).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fs::set_permissions(&shell, fs::Permissions::from_mode(0o755)).unwrap();

    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_gridline"));
    command.env("SHELL", &shell);
    command.env("PATH", format!("{}:/usr/bin:/bin", directory.0.display()));
    command.env("WAYLAND_DISPLAY", "gridline-test-isolated");
    command.env("GRIDLINE_TEST_CLIPBOARD", &clipboard);

    let mut host = TerminalSession::command(&directory.0, command).unwrap();
    host.resize(40, 120).unwrap();
    wait_for_header_clock(&mut host, 120);
    launch::commander(&mut host);
    wait_host(&mut host, "startup frame", |host| {
        let screen = host.parser.screen();

        // Wait for the resized frame and the first child's complete startup output.
        screen
            .cell(4, 73)
            .is_some_and(|cell| cell.contents() == "c")
            && screen
                .cell(6, 77)
                .is_some_and(|cell| cell.contents() == "Y")
    });
    host.write(b"\x1b[<0;74;5M\x1b[<32;77;5M\x1b[<0;77;5m\x07c")
        .unwrap();
    wait_host(&mut host, "clipboard copy", |host| {
        fs::read(&clipboard).is_ok_and(|bytes| bytes == b"copy")
            && host
                .parser
                .screen()
                .contents()
                .contains("Copied to system clipboard")
    });
    host.write(b"\x07v").unwrap();
    wait_host(&mut host, "clipboard paste", |host| {
        host.parser.screen().contents().contains("INPUT=636f7079")
    });
    host.write(b"\x07qy").unwrap();
    wait_host(&mut host, "exit", |host| host.exited);
    assert_eq!(host.status, "exited 0");
}
