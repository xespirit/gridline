#[path = "support/commander.rs"]
mod commander;
mod support;

use std::fs;

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use gridline::{
    desktop::{App, AppId, Command, Desktop, EDITOR_EDIT_MENU},
    editor::{Editor, SearchAction},
    geometry::{self, Layout},
    terminal::TerminalSession,
    ui,
};
use portable_pty::CommandBuilder;
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer, layout::Rect};
use ratatui_textarea::TextArea;

use support::{TempDirectory, wait_until};

fn editor(contents: &str, query: &str) -> Editor {
    let mut editor = Editor::default();
    editor.text = TextArea::from(contents.lines());
    editor.search.query.insert_str(query);

    editor
}

fn app(desktop: &mut Desktop, id: AppId) -> &mut Editor {
    let App::Editor(editor) = desktop.apps.get_mut(&id).unwrap() else {
        panic!("expected editor")
    };

    editor
}

fn fixture() -> (TempDirectory, Desktop, AppId) {
    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(directory.0.clone(), false, Rect::new(0, 0, 180, 45));
    desktop.command(Command::Editor);
    let id = desktop.focused_app().unwrap();
    app(&mut desktop, id).paste("one two one\n資料 one");
    app(&mut desktop, id).home();

    (directory, desktop, id)
}

fn key(desktop: &mut Desktop, code: KeyCode, modifiers: KeyModifiers) {
    desktop.event(Event::Key(KeyEvent::new(code, modifiers)));
}

fn render(desktop: &mut Desktop) -> Buffer {
    let mut terminal =
        Terminal::new(TestBackend::new(desktop.area.width, desktop.area.height)).unwrap();
    terminal.draw(|frame| ui::render(frame, desktop)).unwrap();

    terminal.backend().buffer().clone()
}

fn click(desktop: &mut Desktop, rect: Rect) {
    desktop.event(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: rect.x,
        row: rect.y,
        modifiers: KeyModifiers::NONE,
    }));
}

#[test]
fn layout_menu_marks_only_the_current_layout_independently_of_the_highlight() {
    let (_directory, mut desktop, _) = fixture();

    for (selected, layout) in [
        Layout::Floating,
        Layout::Commander,
        Layout::Editing,
        Layout::Dashboard,
        Layout::Grid,
    ]
    .into_iter()
    .enumerate()
    {
        desktop.command(Command::Arrange(layout));
        desktop.menu = Some((2, (selected + 1) % 5));
        let buffer = render(&mut desktop);
        let body = ui::menu_body(ui::menu_rect(2, &desktop));

        for row in 0..5 {
            let line: String = (body.x..body.right())
                .map(|x| buffer[(x, body.y + row)].symbol())
                .collect();
            assert_eq!(line.contains('✓'), usize::from(row) == selected, "{line}");
        }
    }
}

#[test]
fn literal_unicode_search_selects_matches_and_wraps_in_both_directions() {
    let mut editor = editor("資料 [a.] [a.]\n[a.]", "[a.]");
    editor.search_action(SearchAction::Next);
    assert_eq!(editor.text.selection_range(), Some(((0, 3), (0, 7))));
    editor.search_action(SearchAction::Next);
    assert_eq!(editor.text.selection_range(), Some(((0, 8), (0, 12))));
    editor.search_action(SearchAction::Next);
    assert_eq!(editor.text.selection_range(), Some(((1, 0), (1, 4))));
    editor.search_action(SearchAction::Next);
    assert_eq!(editor.text.cursor(), (0, 3));
    assert!(editor.search.status.contains("Wrapped"));
    editor.search_action(SearchAction::Previous);
    assert_eq!(editor.text.cursor(), (1, 0));
    assert!(editor.search.status.contains("Wrapped"));
    editor.search_action(SearchAction::Previous);
    assert_eq!(editor.text.cursor(), (0, 8));

    editor.search.query = TextArea::from(["[A.]"]);
    editor.search_action(SearchAction::Next);
    assert_eq!(editor.search.status, "No matches");
    assert!(editor.text.selection_range().is_none());
}

#[test]
fn search_handles_adjacent_matches_empty_queries_and_long_unicode_lines() {
    let mut editor = editor("aaaa", "aa");
    editor.search_action(SearchAction::Next);
    assert_eq!(editor.text.cursor(), (0, 0));
    editor.search_action(SearchAction::Next);
    assert_eq!(editor.text.cursor(), (0, 2));
    editor.search_action(SearchAction::Previous);
    assert_eq!(editor.text.cursor(), (0, 0));
    editor.search.query = TextArea::default();
    editor.search_action(SearchAction::Next);
    assert_eq!(editor.search.status, "Enter text to find");

    editor.text = TextArea::from([format!("{}資料", "x".repeat(70_000))]);
    editor.search.query = TextArea::from(["資料"]);
    editor.search_action(SearchAction::Next);
    assert_eq!(
        editor.text.selection_range(),
        Some(((0, 70_000), (0, 70_002)))
    );

    for prefix in ["".to_owned(), "x".repeat(70_000), "\n".repeat(70_000)] {
        let contents = format!("{prefix}e\u{301}");
        editor.text = TextArea::from(contents.lines());
        editor.search.query = TextArea::from(["e\u{301}"]);
        editor.search_action(SearchAction::Next);
        let (start, end) = editor.text.selection_range().unwrap();
        assert_eq!(start.0, end.0);
        assert_eq!(end.1 - start.1, 2);
    }
}

#[test]
fn replace_handles_adjacent_unicode_matches_deletion_and_undo_redo() {
    let mut editor = editor("資料資料", "資料");
    editor.open_search(true);
    editor.search.replacement.insert_str("new");
    editor.search_action(SearchAction::ReplaceOne);
    assert_eq!(editor.contents(), "new資料");
    assert_eq!(editor.text.selection_range(), Some(((0, 3), (0, 5))));
    editor.search.replacement = TextArea::default();
    editor.search_action(SearchAction::ReplaceOne);
    assert_eq!(editor.contents(), "new");
    assert!(editor.text.undo());
    assert_eq!(editor.contents(), "new資料");
    assert!(editor.text.redo());
    assert_eq!(editor.contents(), "new");
    editor.search_action(SearchAction::ReplaceOne);
    assert_eq!(editor.search.status, "No matches");
}

#[test]
fn replace_all_is_nonrecursive_and_preserves_whole_buffers_and_history() {
    let original = format!("{}資料\n資料", "\n".repeat(70_000));
    let mut editor = editor(&original, "資料");
    editor.open_search(true);
    editor.search.replacement.insert_str("資料+資料");
    editor.search_action(SearchAction::ReplaceAll);
    assert_eq!(editor.contents(), original.replace("資料", "資料+資料"));
    assert_eq!(editor.search.status, "Replaced 2 occurrences");
    editor.text.undo();
    editor.text.undo();
    assert_eq!(editor.contents(), original);
    editor.text.redo();
    editor.text.redo();
    assert_eq!(editor.contents(), original.replace("資料", "資料+資料"));
}

#[test]
fn replace_all_ignores_empty_queries_identical_replacements_and_missing_matches() {
    let mut editor = editor("one one", "");
    editor.open_search(true);
    editor.search_action(SearchAction::ReplaceAll);
    assert_eq!(editor.contents(), "one one");
    assert_eq!(editor.search.status, "Enter text to find");
    editor.search.query.insert_str("missing");
    editor.search_action(SearchAction::ReplaceAll);
    assert_eq!(editor.search.status, "Replaced 0 occurrences");
    editor.search.query = TextArea::from(["one"]);
    editor.search.replacement = TextArea::from(["one"]);
    editor.search_action(SearchAction::ReplaceAll);
    editor.search_action(SearchAction::ReplaceOne);
    assert_eq!(editor.contents(), "one one");
    assert!(!editor.text.undo());

    editor.search.replacement = TextArea::default();
    editor.search_action(SearchAction::ReplaceAll);
    assert_eq!(editor.contents(), " ");
}

#[test]
fn replace_all_rejects_excessive_expansion_before_modifying_text() {
    let mut editor = editor(&"a".repeat(1024 * 1024), "a");
    editor.open_search(true);
    editor.search.replacement.insert_str("longer");
    editor.search_action(SearchAction::ReplaceAll);
    assert!(editor.search.status.contains("2 MiB"));
    assert_eq!(editor.contents(), "a".repeat(1024 * 1024));
    assert!(!editor.text.undo());
}

#[test]
fn keyboard_fields_capture_typing_paste_and_tabs_while_menu_and_repeat_shortcuts_work() {
    let (_directory, mut desktop, id) = fixture();
    desktop.command(Command::FindNext);
    assert!(app(&mut desktop, id).search.visible);
    desktop.event(Event::Paste("one\nignored".into()));
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app(&mut desktop, id).text.cursor(), (0, 0));
    key(&mut desktop, KeyCode::F(3), KeyModifiers::NONE);
    assert_eq!(app(&mut desktop, id).text.cursor(), (0, 8));
    key(&mut desktop, KeyCode::F(3), KeyModifiers::SHIFT);
    assert_eq!(app(&mut desktop, id).text.cursor(), (0, 0));
    key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
    assert!(!app(&mut desktop, id).search.visible);
    assert!(app(&mut desktop, id).text.search_pattern().is_none());
    key(&mut desktop, KeyCode::F(3), KeyModifiers::NONE);
    assert_eq!(app(&mut desktop, id).text.cursor(), (0, 8));

    key(&mut desktop, KeyCode::Char('h'), KeyModifiers::CONTROL);
    assert!(app(&mut desktop, id).search.replacing);
    key(&mut desktop, KeyCode::Tab, KeyModifiers::NONE);
    desktop.event(Event::Paste("ONE\r\nignored".into()));
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app(&mut desktop, id).contents(), "one two ONE\n資料 one");
    key(&mut desktop, KeyCode::BackTab, KeyModifiers::SHIFT);
    assert!(!app(&mut desktop, id).search.replacement_focused);
    key(&mut desktop, KeyCode::Char('e'), KeyModifiers::ALT);
    assert_eq!(desktop.menu, Some((EDITOR_EDIT_MENU, 0)));
    key(&mut desktop, KeyCode::Char('f'), KeyModifiers::NONE);
    assert!(!app(&mut desktop, id).search.replacing);
    key(&mut desktop, KeyCode::Char('x'), KeyModifiers::NONE);
    assert_eq!(app(&mut desktop, id).search.query.lines(), ["x"]);
    assert_eq!(app(&mut desktop, id).contents(), "one two ONE\n資料 one");
    key(&mut desktop, KeyCode::Char('a'), KeyModifiers::CONTROL);
    desktop.event(Event::Paste("changed".into()));
    assert_eq!(app(&mut desktop, id).search.query.lines(), ["changed"]);
    key(&mut desktop, KeyCode::Char('a'), KeyModifiers::CONTROL);
    desktop.command(Command::CopyText);
    key(&mut desktop, KeyCode::Char('a'), KeyModifiers::CONTROL);
    desktop.command(Command::Cut);
    assert_eq!(app(&mut desktop, id).search.query.lines(), [""]);
    desktop.command(Command::PasteText);
    assert_eq!(app(&mut desktop, id).search.query.lines(), ["changed"]);
    desktop.command(Command::Undo);
    desktop.command(Command::Redo);
    assert_eq!(app(&mut desktop, id).contents(), "one two ONE\n資料 one");
    key(&mut desktop, KeyCode::Char('u'), KeyModifiers::CONTROL);
    assert_eq!(app(&mut desktop, id).search.query.lines(), [""]);
}

#[test]
fn search_drafts_belong_to_their_editor_and_modal_overlays_capture_input() {
    let (_directory, mut desktop, first) = fixture();
    desktop.command(Command::Find);
    desktop.event(Event::Paste("one".into()));
    let window = desktop
        .windows
        .iter()
        .find(|window| window.app == first)
        .unwrap()
        .id;
    desktop.command(Command::Editor);
    let second = desktop.focused_app().unwrap();
    assert!(!app(&mut desktop, second).search.visible);
    desktop.command(Command::Replace);
    desktop.event(Event::Paste("other".into()));
    desktop.focus(window);
    assert_eq!(app(&mut desktop, first).search.query.lines(), ["one"]);
    assert!(!app(&mut desktop, first).search.replacing);
    desktop.command(Command::Help);
    key(&mut desktop, KeyCode::Char('x'), KeyModifiers::NONE);
    desktop.event(Event::Paste("ignored".into()));
    render(&mut desktop);
    assert_eq!(app(&mut desktop, first).search.query.lines(), ["one"]);
    assert_eq!(
        app(&mut desktop, first).search.query.cursor_style(),
        ratatui::style::Style::default()
    );
    assert_eq!(app(&mut desktop, second).search.query.lines(), ["other"]);
}

fn wait_host(host: &mut TerminalSession, expected: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);

    loop {
        host.poll().unwrap();
        let screen = host.parser.screen().contents();

        if screen.contains(expected) {
            return;
        }

        assert!(
            std::time::Instant::now() < deadline,
            "Expected {expected:?}:\n{screen}"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn real_terminal_find_replace_shortcuts_resize_and_save_change_only_the_document() {
    let directory = TempDirectory::new();
    let path = directory.0.join("search.txt");
    fs::write(directory.0.join("first.txt"), "different document").unwrap();
    fs::write(&path, "needle needle").unwrap();
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_gridline"));
    command.env("SHELL", "/bin/sh");
    let mut host = TerminalSession::command(&directory.0, command).unwrap();
    host.resize(45, 180).unwrap();
    wait_host(&mut host, "GRIDLINE");
    host.write(b"\x07e\x0f").unwrap();
    wait_host(&mut host, "search.txt");
    host.write(b"\x1b[B\r").unwrap();
    wait_host(&mut host, "needle needle");
    host.write(b"\x06needle\r").unwrap();
    wait_host(&mut host, "Line 1, column 1");
    host.write(b"\x1bOR").unwrap();
    wait_host(&mut host, "Line 1, column 8");
    host.resize(40, 160).unwrap();
    host.write(b"\x08").unwrap();
    wait_host(&mut host, "Replace:");
    host.write(b"\tvalue\x1ba").unwrap();
    wait_host(&mut host, "Replaced 2 occurrences");
    assert_eq!(fs::read_to_string(&path).unwrap(), "needle needle");
    host.write(b"\x13").unwrap();
    wait_host(&mut host, "Saved");
    assert_eq!(fs::read_to_string(path).unwrap(), "value value");
    host.write(b"\x1b\x07qy").unwrap();
    wait_until(|| {
        host.poll().unwrap();

        host.exited && !host.parser.screen().alternate_screen()
    });
    assert!(host.status.contains("exited 0"));
}

#[test]
fn mouse_buttons_share_rendered_geometry_and_small_panels_remain_clipped() {
    let (_directory, mut desktop, id) = fixture();
    desktop.command(Command::Replace);
    desktop.event(Event::Paste("one".into()));
    let window = desktop
        .windows
        .iter()
        .find(|window| window.app == id)
        .unwrap();
    let content = geometry::content(window.rect);
    let layout = ui::EditorSearchLayout::new(content, &app(&mut desktop, id).search);
    render(&mut desktop);
    click(&mut desktop, layout.replacement);
    desktop.event(Event::Paste("changed".into()));
    let replace = layout
        .buttons
        .iter()
        .find(|(_, _, action)| *action == SearchAction::ReplaceAll)
        .unwrap()
        .0;
    click(&mut desktop, replace);
    assert_eq!(
        app(&mut desktop, id).contents(),
        "changed two changed\n資料 changed"
    );
    click(&mut desktop, layout.query);
    assert!(!app(&mut desktop, id).search.replacement_focused);
    click(&mut desktop, layout.text);
    assert!(!app(&mut desktop, id).search.visible);

    for width in [0, 1, 5, 20, 60] {
        for height in [0, 1, 2, 3, 4, 8] {
            let area = Rect::new(0, 0, width, height);
            app(&mut desktop, id).open_search(true);
            let layout = ui::EditorSearchLayout::new(area, &app(&mut desktop, id).search);
            assert!(layout.text.bottom() <= area.bottom());

            for rect in [layout.query, layout.replacement, layout.status] {
                assert!(rect.bottom() <= area.bottom());
                assert!(rect.right() <= area.right());
            }

            desktop.resize(Rect::new(0, 0, width.max(1), height.max(1)));
            render(&mut desktop);
        }
    }
}

#[test]
fn replacement_stays_in_the_buffer_until_save_and_preserves_crlf() {
    let directory = TempDirectory::new();
    let path = directory.0.join("document.txt");
    fs::write(&path, "one\r\none\r\n").unwrap();
    let mut editor = Editor::open(path.clone());
    wait_until(|| {
        editor.poll();
        !editor.loading
    });
    editor.open_search(true);
    editor.search.query.insert_str("one");
    editor.search.replacement.insert_str("two");
    editor.search_action(SearchAction::ReplaceAll);
    assert!(editor.dirty());
    assert_eq!(fs::read_to_string(&path).unwrap(), "one\r\none\r\n");
    editor.save(path.clone());
    wait_until(|| {
        editor.poll();
        !editor.saving
    });
    assert!(!editor.dirty());
    assert_eq!(fs::read_to_string(path).unwrap(), "two\r\ntwo\r\n");
}

#[test]
fn loading_and_paged_editors_cannot_open_search_or_modify_text() {
    let mut editor = editor("", "");
    editor.loading = true;
    editor.open_search(true);
    editor.search_action(SearchAction::Next);
    assert!(!editor.search.visible);

    let (_directory, mut desktop, _) = fixture();
    let path = _directory.0.join("large.txt");
    fs::write(&path, "x".repeat(2 * 1024 * 1024 + 1)).unwrap();
    desktop.open_file(path);
    let id = desktop.focused_app().unwrap();
    wait_until(|| {
        desktop.poll();
        !app(&mut desktop, id).loading
    });

    for command in [
        Command::Find,
        Command::Replace,
        Command::FindNext,
        Command::FindPrevious,
    ] {
        assert!(!desktop.command_enabled(command));
        desktop.command(command);
        assert!(desktop.notice.contains("read-only"));
    }

    app(&mut desktop, id).open_search(true);
    app(&mut desktop, id).search_action(SearchAction::ReplaceAll);
    assert!(!app(&mut desktop, id).search.visible);
    assert!(!app(&mut desktop, id).dirty());
}
