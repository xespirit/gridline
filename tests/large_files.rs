#[path = "support/commander.rs"]
mod commander;
mod support;

use std::{
    fs::{self, File},
    io::{Seek, SeekFrom, Write},
    path::Path,
};

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use gridline::{
    desktop::{App, Command, Desktop, EDITOR_EDIT_MENU, EDITOR_MENU, EDITOR_VIEW_MENU},
    editor::{Editor, PAGE_BYTES},
    geometry,
    ui::{self, ToolbarAction},
};
use ratatui::{Terminal, backend::TestBackend, layout::Rect};

use support::{TempDirectory, wait_until};

fn settle(editor: &mut Editor) -> Vec<String> {
    let mut notices = Vec::new();
    wait_until(|| {
        if let (_, Some(notice)) = editor.poll() {
            notices.push(notice);
        }

        !editor.loading && editor.paged.as_ref().is_none_or(|page| !page.loading)
    });

    notices
}

fn open(path: &Path) -> Editor {
    let mut editor = Editor::open(path.to_owned());
    assert!(settle(&mut editor).is_empty());

    editor
}

fn key(editor: &mut Editor, code: KeyCode) {
    editor.key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn large_text(path: &Path) {
    fs::write(path, "log entry 資料\r\n".repeat(150_000)).unwrap();
}

#[test]
fn text_over_the_edit_limit_uses_bounded_read_only_pages_and_keeps_the_file_intact() {
    let directory = TempDirectory::new();
    let path = directory.0.join("large.log");
    large_text(&path);

    let original = fs::read(&path).unwrap();
    let mut editor = open(&path);
    assert!(editor.read_only());

    let page = editor.paged.as_ref().unwrap();
    assert_eq!(page.size, original.len() as u64);
    assert_eq!(page.start, 0);
    assert!(page.end <= PAGE_BYTES as u64);
    assert_eq!(page.lines[0], "log entry 資料");
    assert!(page.lines.iter().map(String::len).sum::<usize>() <= PAGE_BYTES);

    editor.paste("do not insert");
    key(&mut editor, KeyCode::Char('x'));
    key(&mut editor, KeyCode::Backspace);
    editor.save(path.clone());
    editor.save(directory.0.join("copy"));
    assert!(!editor.saving);
    assert!(!editor.dirty());
    assert_eq!(editor.contents(), "");
    assert!(!directory.0.join("copy").exists());
    assert_eq!(fs::read(&path).unwrap(), original);

    editor.viewport_rows = 8;
    editor.paged.as_mut().unwrap().set_viewport(8);
    key(&mut editor, KeyCode::Down);
    assert_eq!(editor.paged.as_ref().unwrap().row, 1);
    key(&mut editor, KeyCode::PageDown);
    assert_eq!(editor.paged.as_ref().unwrap().row, 9);
    key(&mut editor, KeyCode::Up);
    key(&mut editor, KeyCode::PageUp);
    assert_eq!(editor.paged.as_ref().unwrap().row, 0);
    key(&mut editor, KeyCode::Right);
    editor.key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT));
    assert_eq!(editor.paged.as_ref().unwrap().column, 21);
    editor.paged.as_mut().unwrap().pan(i32::MAX);
    assert_eq!(editor.paged.as_ref().unwrap().column, u16::MAX);
    editor.paged.as_mut().unwrap().pan(i32::MIN);
    key(&mut editor, KeyCode::Left);
    assert_eq!(editor.paged.as_ref().unwrap().column, 0);
}

#[test]
fn eight_gib_sparse_file_opens_and_seeks_to_the_tail_without_scanning_the_middle() {
    let directory = TempDirectory::new();
    let path = directory.0.join("sparse.log");
    let size = 8 * 1024 * 1024 * 1024_u64;
    let mut file = File::create(&path).unwrap();
    file.write_all(&vec![b' '; PAGE_BYTES]).unwrap();
    file.set_len(size).unwrap();
    file.seek(SeekFrom::Start(size - PAGE_BYTES as u64))
        .unwrap();
    file.write_all(&vec![b' '; PAGE_BYTES - 5]).unwrap();
    file.write_all(b"TAIL\n").unwrap();
    drop(file);

    let mut editor = open(&path);
    assert_eq!(editor.paged.as_ref().unwrap().size, size);
    key(&mut editor, KeyCode::End);
    editor.scroll(1); // Input during a pending read must not enqueue extra pages.
    assert!(settle(&mut editor).is_empty());

    let page = editor.paged.as_ref().unwrap();
    assert_eq!(page.end, size);
    assert_eq!(page.start, size - PAGE_BYTES as u64);
    assert!(page.lines.iter().any(|line| line.ends_with("TAIL")));
    assert!(page.lines.iter().all(|line| line.len() <= 4096));
    assert_eq!(page.row, page.lines.len().saturating_sub(20));

    // The holes are NUL-filled. Reading them fails locally, preserving the tail.
    editor.paged.as_mut().unwrap().set_viewport(1);
    editor.scroll(isize::MIN);
    editor.scroll(-1);

    let notices = settle(&mut editor);
    assert!(notices.iter().any(|notice| notice.contains("NUL")));
    assert_eq!(editor.paged.as_ref().unwrap().end, size);

    // Repeated opposing jumps retain only the final requested destination.
    for _ in 0..1000 {
        editor.home();
        editor.last();
    }

    editor.home();
    settle(&mut editor);
    assert_eq!(editor.paged.as_ref().unwrap().start, 0);
}

#[test]
fn unicode_and_long_lines_cross_pages_without_losing_bytes_and_allow_backtracking() {
    let directory = TempDirectory::new();
    let path = directory.0.join("unicode.log");
    let mut text = "a".repeat(PAGE_BYTES - 1);
    text.push_str(&"界".repeat(800_000));
    fs::write(&path, &text).unwrap();

    let mut editor = open(&path);
    let first = editor.paged.as_ref().unwrap();
    assert_eq!(first.end, (PAGE_BYTES - 1) as u64);
    assert_eq!(first.lines.concat(), text[..PAGE_BYTES - 1]);

    editor.scroll(isize::MAX);
    editor.scroll(1);
    assert!(settle(&mut editor).is_empty());

    let next = editor.paged.as_ref().unwrap();
    assert_eq!(next.start, (PAGE_BYTES - 1) as u64);
    assert!(next.lines.iter().all(|line| line.len() <= 4096));
    assert_eq!(
        next.lines.concat(),
        text[next.start as usize..next.end as usize]
    );
    editor.scroll(-1);
    assert!(settle(&mut editor).is_empty());
    assert_eq!(editor.paged.as_ref().unwrap().start, 0);
    assert_eq!(editor.paged.as_ref().unwrap().end, (PAGE_BYTES - 1) as u64);

    editor.last();
    assert!(settle(&mut editor).is_empty());

    let last = editor.paged.as_ref().unwrap();
    assert!(text.is_char_boundary(last.start as usize));
    assert_eq!(last.lines.concat(), text[last.start as usize..]);
}

#[test]
fn page_errors_preserve_the_previous_view_and_truncation_can_be_reloaded() {
    let directory = TempDirectory::new();
    let path = directory.0.join("changing.log");
    large_text(&path);

    let mut editor = open(&path);
    let previous = editor.paged.as_ref().unwrap().lines.clone();
    let mut file = fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.seek(SeekFrom::Start(PAGE_BYTES as u64)).unwrap();
    file.write_all(&[0xff]).unwrap();
    editor.scroll(isize::MAX);
    editor.scroll(1);

    let notices = settle(&mut editor);
    assert!(
        notices
            .iter()
            .any(|notice| notice.contains("Cannot read file page"))
    );
    assert_eq!(editor.paged.as_ref().unwrap().lines, previous);

    file.set_len(0).unwrap();
    editor.home();
    assert!(settle(&mut editor).is_empty());

    let page = editor.paged.as_ref().unwrap();
    assert_eq!((page.size, page.start, page.end), (0, 0, 0));
    assert_eq!(page.lines, [""]);
    editor.last();
    assert!(settle(&mut editor).is_empty());
}

#[test]
fn paging_sanitizes_control_characters_and_handles_initial_invalid_pages() {
    let directory = TempDirectory::new();
    let path = directory.0.join("controls.log");
    fs::write(&path, "a\t\u{1b}b\rc\r\n".repeat(300_000)).unwrap();

    let editor = open(&path);
    assert_eq!(editor.paged.as_ref().unwrap().lines[0], "a\t�b�c");

    fs::write(&path, vec![b'\0'; 2 * 1024 * 1024 + 1]).unwrap();

    let mut editor = Editor::open(path.clone());
    assert!(
        settle(&mut editor)
            .iter()
            .any(|notice| notice.contains("NUL"))
    );
    assert!(editor.read_only());
    assert!(editor.paged.as_ref().unwrap().lines.is_empty());
    fs::write(&path, "recovered\n").unwrap();
    editor.home();
    assert!(settle(&mut editor).is_empty());
    assert_eq!(editor.paged.as_ref().unwrap().lines, ["recovered", ""]);
}

fn snapshot(desktop: &mut Desktop, width: u16, height: u16) -> String {
    desktop.resize(Rect::new(0, 0, width, height));

    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| ui::render(frame, desktop)).unwrap();

    terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

fn event_key(desktop: &mut Desktop, code: KeyCode, modifiers: KeyModifiers) {
    desktop.event(Event::Key(KeyEvent::new(code, modifiers)));
}

#[test]
fn editor_top_menus_route_keyboard_mouse_and_read_only_commands_without_blocking_the_desktop() {
    let directory = TempDirectory::new();
    let path = directory.0.join("large.log");
    large_text(&path);

    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    desktop.open_file(path);

    let id = desktop.focused_app().unwrap();
    wait_until(|| {
        desktop.poll();

        matches!(&desktop.apps[&id], App::Editor(editor) if !editor.loading && editor.paged.as_ref().is_some_and(|page| !page.loading))
    });

    let text = snapshot(&mut desktop, 160, 44);
    assert!(text.contains("READ ONLY"));

    let window = desktop
        .windows
        .iter()
        .find(|window| window.app == id)
        .unwrap();

    let content = geometry::content(window.rect);
    let body = ui::editor_body(content);

    for (kind, expected) in [
        (MouseEventKind::ScrollDown, 3),
        (MouseEventKind::ScrollUp, 0),
    ] {
        desktop.event(Event::Mouse(MouseEvent {
            kind,
            column: body.x + 1,
            row: body.y + 2,
            modifiers: KeyModifiers::NONE,
        }));

        let App::Editor(editor) = &desktop.apps[&id] else {
            panic!("paged editor")
        };

        assert_eq!(editor.paged.as_ref().unwrap().row, expected);
    }

    let menus = ui::toolbar_buttons(content, EDITOR_MENU);

    for (label, menu) in [
        ("File", EDITOR_MENU),
        ("Edit", EDITOR_EDIT_MENU),
        ("View", EDITOR_VIEW_MENU),
    ] {
        let (rect, _, _) = menus
            .iter()
            .find(|(_, text, action)| {
                *text == label && matches!(action, ToolbarAction::Menu(index) if *index == menu)
            })
            .unwrap();

        assert_eq!(rect.y, content.y);
        desktop.event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: rect.x + 1,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(desktop.menu, Some((menu, 0)));
        event_key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
        event_key(
            &mut desktop,
            KeyCode::Char(label.chars().next().unwrap().to_ascii_lowercase()),
            KeyModifiers::ALT,
        );
        assert_eq!(desktop.menu, Some((menu, 0)));
        event_key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
    }

    event_key(&mut desktop, KeyCode::F(10), KeyModifiers::NONE);

    for menu in [EDITOR_EDIT_MENU, EDITOR_VIEW_MENU, EDITOR_MENU] {
        event_key(&mut desktop, KeyCode::Right, KeyModifiers::NONE);
        assert_eq!(desktop.menu, Some((menu, 0)));
    }

    event_key(&mut desktop, KeyCode::Left, KeyModifiers::NONE);
    assert_eq!(desktop.menu, Some((EDITOR_VIEW_MENU, 0)));
    event_key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);

    for command in [
        Command::Save,
        Command::SaveAs,
        Command::Undo,
        Command::Redo,
        Command::Cut,
        Command::CopyText,
        Command::PasteText,
    ] {
        assert!(!desktop.command_enabled(command));
        desktop.command(command);
        assert!(desktop.notice.contains("read-only"));
        assert!(desktop.dialog.is_none());
    }

    event_key(&mut desktop, KeyCode::Char('v'), KeyModifiers::ALT);
    event_key(&mut desktop, KeyCode::Char('e'), KeyModifiers::NONE);
    wait_until(|| {
        desktop.poll();

        matches!(&desktop.apps[&id], App::Editor(editor) if editor.paged.as_ref().is_some_and(|page| !page.loading && page.end == page.size))
    });
    event_key(&mut desktop, KeyCode::Home, KeyModifiers::CONTROL);

    for (width, height) in [(160, 44), (50, 15), (8, 5), (1, 1)] {
        snapshot(&mut desktop, width, height);
    }

    desktop.command(Command::NewDocument);
    assert_ne!(desktop.focused_app(), Some(id));
    assert!(desktop.command_enabled(Command::Save));
    desktop.event(Event::Paste("editable".into()));
    event_key(&mut desktop, KeyCode::End, KeyModifiers::CONTROL);

    let App::Editor(editor) = &desktop.apps[&desktop.focused_app().unwrap()] else {
        panic!("new editor")
    };

    assert_eq!(editor.contents(), "editable");
    assert_eq!(editor.text.cursor(), (0, 8));

    event_key(&mut desktop, KeyCode::Char('z'), KeyModifiers::CONTROL);

    let new_id = desktop.focused_app().unwrap();
    let App::Editor(editor) = &desktop.apps[&new_id] else {
        panic!("new editor")
    };

    assert_eq!(editor.contents(), "");
    event_key(&mut desktop, KeyCode::Char('y'), KeyModifiers::CONTROL);

    let App::Editor(editor) = desktop.apps.get_mut(&new_id).unwrap() else {
        panic!("new editor")
    };

    editor.text.select_all();
    event_key(&mut desktop, KeyCode::Char('c'), KeyModifiers::CONTROL);

    let App::Editor(editor) = desktop.apps.get_mut(&new_id).unwrap() else {
        panic!("new editor")
    };

    editor.text.select_all();
    event_key(&mut desktop, KeyCode::Char('x'), KeyModifiers::CONTROL);
    event_key(&mut desktop, KeyCode::Char('v'), KeyModifiers::CONTROL);

    let App::Editor(editor) = &desktop.apps[&new_id] else {
        panic!("new editor")
    };

    assert_eq!(editor.contents(), "editable");
}

#[test]
fn the_edit_threshold_is_inclusive_and_undo_restores_the_saved_dirty_state() {
    let directory = TempDirectory::new();
    let path = directory.0.join("editable.txt");
    fs::write(&path, "x\n".repeat(1024 * 1024)).unwrap();

    let mut editor = open(&path);
    assert!(!editor.read_only());
    assert!(!editor.dirty());
    editor.home();
    editor.paste("change");
    assert!(editor.dirty());
    assert!(editor.text.undo());
    assert!(!editor.dirty());
    editor.last();
    assert_eq!(editor.text.cursor(), (1024 * 1024, 0));
}
