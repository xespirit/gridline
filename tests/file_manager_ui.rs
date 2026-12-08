#[path = "support/commander.rs"]
mod commander;
#[path = "file_manager_ui/drag_drop.rs"]
mod drag_drop;
#[path = "support/launch.rs"]
mod launch;
#[path = "file_manager_ui/selection.rs"]
mod selection;
mod support;

use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use gridline::{
    desktop::{
        App, AppId, Confirm, Desktop, Dialog, FILES_EDIT_MENU, FILES_GO_MENU, FILES_MENU,
        FILES_VIEW_MENU,
    },
    files::{FileView, Files, ItemLayout},
    geometry,
    ui::{self, ToolbarAction},
};
use ratatui::{
    Terminal,
    backend::TestBackend,
    layout::{Position, Rect},
};

use support::{TempDirectory, wait_until};

fn fixture(extra_files: usize) -> (TempDirectory, Desktop, AppId) {
    let directory = TempDirectory::new();
    fs::create_dir(directory.0.join("alpha")).unwrap();
    fs::create_dir(directory.0.join("資料")).unwrap();
    fs::write(directory.0.join("note.txt"), "hello from the native editor").unwrap();

    for index in 0..extra_files {
        fs::write(directory.0.join(format!("item_{index:03}.txt")), "sample").unwrap();
    }

    let mut desktop = commander::with_area(directory.0.clone(), false, Rect::new(0, 0, 200, 50));
    let id = desktop.focused_app().unwrap();
    settle(&mut desktop);
    render(&mut desktop);

    (directory, desktop, id)
}

fn files(desktop: &Desktop, id: AppId) -> &Files {
    let App::Files(files) = &desktop.apps[&id] else {
        panic!("expected Files");
    };

    files
}

fn files_mut(desktop: &mut Desktop, id: AppId) -> &mut Files {
    let App::Files(files) = desktop.apps.get_mut(&id).unwrap() else {
        panic!("expected Files");
    };

    files
}

fn settle(desktop: &mut Desktop) {
    wait_until(|| {
        desktop.poll();

        desktop.apps.values().all(|app| match app {
            App::Files(files) => !files.busy && files.panels.iter().all(|panel| !panel.loading),
            App::Editor(editor) => !editor.loading && !editor.saving,
            _ => true,
        })
    });
}

fn render(desktop: &mut Desktop) -> String {
    let backend = TestBackend::new(desktop.area.width, desktop.area.height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| ui::render(frame, desktop)).unwrap();

    terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

fn key(desktop: &mut Desktop, code: KeyCode, modifiers: KeyModifiers) {
    desktop.event(Event::Key(KeyEvent::new(code, modifiers)));
}

fn click(desktop: &mut Desktop, x: u16, y: u16) {
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        desktop.event(Event::Mouse(MouseEvent {
            kind,
            column: x,
            row: y,
            modifiers: KeyModifiers::NONE,
        }));
    }
}

fn content(desktop: &Desktop, id: AppId) -> Rect {
    geometry::content(
        desktop
            .windows
            .iter()
            .find(|window| window.app == id)
            .unwrap()
            .rect,
    )
}

fn cell(desktop: &Desktop, id: AppId, pane: usize, path: &Path) -> Rect {
    let panel = &files(desktop, id).panels[pane];
    let index = panel
        .entries
        .iter()
        .position(|entry| entry.path == path)
        .unwrap();

    let panel_area = ui::file_panels(content(desktop, id))[pane];
    let layout = ItemLayout::for_entries(
        ui::file_entries(panel_area),
        panel.view,
        panel.entries.len(),
    );

    layout
        .cell(index, panel.selection.offset())
        .expect("target should be visible")
}

#[test]
fn file_edit_view_and_go_menus_are_visible_clickable_and_keep_their_own_navigation() {
    let (_directory, mut desktop, id) = fixture(0);
    let buttons = ui::toolbar_buttons(content(&desktop, id), FILES_MENU);

    for (label, menu) in [
        ("File", FILES_MENU),
        ("Edit", FILES_EDIT_MENU),
        ("View", FILES_VIEW_MENU),
        ("Go", FILES_GO_MENU),
    ] {
        let rect = buttons
            .iter()
            .find(|(_, _, action)| *action == ToolbarAction::Menu(menu))
            .unwrap()
            .0;

        click(&mut desktop, rect.x + 1, rect.y);
        assert_eq!(desktop.menu, Some((menu, 0)));
        assert!(render(&mut desktop).contains(&format!("Files · {label}")));
        assert_eq!(ui::menu_rect(menu, &desktop).x, rect.x);
    }

    key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
    key(&mut desktop, KeyCode::F(10), KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Right, KeyModifiers::NONE);
    assert_eq!(desktop.menu, Some((FILES_EDIT_MENU, 0)));
    key(&mut desktop, KeyCode::Right, KeyModifiers::NONE);
    assert_eq!(desktop.menu, Some((FILES_VIEW_MENU, 0)));
    key(&mut desktop, KeyCode::Left, KeyModifiers::NONE);
    assert_eq!(desktop.menu, Some((FILES_EDIT_MENU, 0)));
}

#[test]
fn view_menu_toggles_hidden_entries_only_in_the_active_pane_in_both_views() {
    use gridline::desktop::Command;

    for view in [FileView::Icons, FileView::Details] {
        for pane in 0..2 {
            let (directory, mut desktop, id) = fixture(0);
            fs::create_dir(directory.0.join(".hidden-folder")).unwrap();
            fs::write(directory.0.join(".hidden-folder/inside.txt"), "inside").unwrap();
            fs::write(directory.0.join(".secret"), "secret").unwrap();
            files_mut(&mut desktop, id).refresh();
            settle(&mut desktop);
            files_mut(&mut desktop, id).active = pane;
            files_mut(&mut desktop, id).panels[pane].set_view(view);
            assert!(files(&desktop, id).panels.iter().all(|panel| {
                !panel.show_hidden
                    && panel.entries.iter().all(|entry| {
                        entry.parent || !entry.name.as_encoded_bytes().starts_with(b".")
                    })
            }));

            let note = cell(&desktop, id, pane, &directory.0.join("note.txt"));
            click(&mut desktop, note.x + 2, note.y);
            key(&mut desktop, KeyCode::Char('v'), KeyModifiers::ALT);
            assert!(render(&mut desktop).contains("[ ] Show hidden files"));
            key(&mut desktop, KeyCode::Char('H'), KeyModifiers::SHIFT);
            settle(&mut desktop);
            assert!(files(&desktop, id).panels[pane].show_hidden);
            assert!(!files(&desktop, id).panels[1 - pane].show_hidden);
            assert_eq!(
                files(&desktop, id).panels[pane].selected().unwrap().name,
                "note.txt"
            );
            assert!(render(&mut desktop).contains(".secret"));
            key(&mut desktop, KeyCode::Char('v'), KeyModifiers::ALT);
            assert!(render(&mut desktop).contains("[x] Show hidden files"));
            key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);

            let target = cell(&desktop, id, pane, &directory.0.join(".hidden-folder"));
            click(&mut desktop, target.x + 2, target.y);
            key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
            settle(&mut desktop);
            assert_eq!(
                files(&desktop, id).panels[pane].path,
                directory.0.join(".hidden-folder")
            );
            desktop.command(Command::GoParent);
            settle(&mut desktop);
            assert!(files(&desktop, id).panels[pane].show_hidden);

            let target = cell(&desktop, id, pane, &directory.0.join(".secret"));
            click(&mut desktop, target.x + 2, target.y);
            key(&mut desktop, KeyCode::Char('v'), KeyModifiers::ALT);

            let popup = ui::menu_rect(FILES_VIEW_MENU, &desktop);
            let row = gridline::desktop::menu_items(FILES_VIEW_MENU)
                .iter()
                .position(|(_, command)| *command == Command::HiddenFiles)
                .unwrap();

            let body = ui::menu_body(popup);
            click(&mut desktop, body.x + 4, body.y + row as u16);
            settle(&mut desktop);

            let panel = &files(&desktop, id).panels[pane];
            assert!(!panel.show_hidden);

            if view == FileView::Icons {
                assert!(panel.selected().is_none());
            } else {
                assert!(panel.selected().unwrap().parent);
            }

            assert!(
                panel
                    .entries
                    .iter()
                    .all(|entry| entry.parent || !entry.name.as_encoded_bytes().starts_with(b"."))
            );
            assert_eq!(panel.view, view);
        }
    }
}

#[test]
fn hidden_file_settings_survive_refresh_and_racing_listings_but_new_windows_start_hidden() {
    use gridline::desktop::Command;

    let (directory, mut desktop, id) = fixture(0);
    fs::write(directory.0.join(".hidden"), "hidden").unwrap();

    for _ in 0..3 {
        desktop.command(Command::HiddenFiles);
    }

    settle(&mut desktop);
    assert!(files(&desktop, id).panels[0].show_hidden);
    assert!(
        files(&desktop, id).panels[0]
            .entries
            .iter()
            .any(|entry| entry.name == ".hidden")
    );
    desktop.command(Command::Refresh);
    settle(&mut desktop);
    assert!(
        files(&desktop, id).panels[0]
            .entries
            .iter()
            .any(|entry| entry.name == ".hidden")
    );
    desktop.command(Command::Files);
    settle(&mut desktop);

    let new = desktop.focused_app().unwrap();
    assert_ne!(new, id);
    assert!(files(&desktop, new).panels.iter().all(
        |panel| !panel.show_hidden && panel.entries.iter().all(|entry| entry.name != ".hidden")
    ));
}

#[test]
fn pane_defaults_and_view_selection_survive_refresh_and_navigation() {
    use gridline::desktop::Command;

    let (directory, mut desktop, id) = fixture(0);
    assert_eq!(files(&desktop, id).panels[0].view, FileView::Icons);
    assert!(files(&desktop, id).panels[0].selected().is_none());
    assert_eq!(files(&desktop, id).panels[1].view, FileView::Details);
    assert!(files(&desktop, id).panels[1].selected().unwrap().parent);

    for pane in 0..2 {
        files_mut(&mut desktop, id).active = pane;
        desktop.command(Command::Icons);
        assert!(files(&desktop, id).panels[pane].selected().is_none());
        desktop.command(Command::Refresh);
        settle(&mut desktop);
        assert!(files(&desktop, id).panels[pane].selected().is_none());
        desktop.command(Command::Details);
        assert!(files(&desktop, id).panels[pane].selected().unwrap().parent);
        desktop.command(Command::Refresh);
        settle(&mut desktop);
        assert!(files(&desktop, id).panels[pane].selected().unwrap().parent);
        desktop.command(Command::Icons);
        assert!(files(&desktop, id).panels[pane].selected().is_none());

        let path = directory.0.join("note.txt");
        render(&mut desktop);

        let target = cell(&desktop, id, pane, &path);
        click(&mut desktop, target.x + 2, target.y);
        desktop.command(Command::Refresh);
        settle(&mut desktop);
        assert_eq!(
            files(&desktop, id).panels[pane].selected().unwrap().path,
            path
        );

        files_mut(&mut desktop, id).navigate(pane, directory.0.join("alpha"));
        settle(&mut desktop);
        assert!(files(&desktop, id).panels[pane].selected().is_none());
        desktop.command(Command::GoParent);
        settle(&mut desktop);
        assert!(files(&desktop, id).panels[pane].selected().is_none());
    }

    let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    for pane in 0..2 {
        let parent = files(&desktop, id).panels[pane].entries[0].path.clone();
        let target = cell(&desktop, id, pane, &parent);
        assert_ne!(
            terminal.backend().buffer()[(target.x, target.y)].bg,
            gridline::theme::SELECTION
        );
    }
}

#[test]
fn creating_from_files_or_editor_refreshes_matching_panes_in_other_windows() {
    use gridline::desktop::Command;

    let (directory, mut desktop, first) = fixture(0);
    desktop.command(Command::Files);

    let second = desktop.focused_app().unwrap();
    settle(&mut desktop);

    let unrelated = directory.0.join("alpha");
    files_mut(&mut desktop, second).navigate(1, unrelated.clone());
    settle(&mut desktop);

    desktop.command(Command::NewFile);
    desktop.event(Event::Paste("new-from-files.txt".into()));
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    settle(&mut desktop);

    let created = directory.0.join("new-from-files.txt");

    for (id, pane) in [(first, 0), (first, 1), (second, 0)] {
        assert!(
            files(&desktop, id).panels[pane]
                .entries
                .iter()
                .any(|entry| entry.path == created && entry.size == 0)
        );
    }

    assert_eq!(
        files(&desktop, second).panels[0].selected().unwrap().path,
        created
    );
    assert!(files(&desktop, first).panels[0].selected().is_none());
    assert_eq!(files(&desktop, second).panels[1].path, unrelated);

    files_mut(&mut desktop, first).edit_path(0);

    let draft = files(&desktop, first).panels[0]
        .path_input
        .as_ref()
        .unwrap()
        .lines()
        .to_vec();

    desktop.command(Command::NewDocument);
    desktop.event(Event::Paste("created in Editor 資料".into()));
    key(&mut desktop, KeyCode::Char('s'), KeyModifiers::CONTROL);
    key(&mut desktop, KeyCode::Char('u'), KeyModifiers::CONTROL);

    let saved = directory.0.join("new-from-editor.txt");
    desktop.event(Event::Paste(saved.to_string_lossy().into_owned()));
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    
    wait_until(|| {
        desktop.poll();

        desktop.dialog.is_none()
    });
    
    settle(&mut desktop);

    for (id, pane) in [(first, 0), (first, 1), (second, 0)] {
        let panel = &files(&desktop, id).panels[pane];
        assert!(panel.entries.iter().any(
            |entry| entry.path == saved && entry.size == "created in Editor 資料".len() as u64
        ));
        assert_eq!(panel.entries.len(), 6);
    }

    assert_eq!(
        files(&desktop, first).panels[0]
            .path_input
            .as_ref()
            .unwrap()
            .lines(),
        draft
    );
    assert_eq!(files(&desktop, second).panels[1].path, unrelated);
    assert_eq!(files(&desktop, second).panels[1].entries.len(), 1);

    desktop.event(Event::Paste(" - saved again".into()));
    key(&mut desktop, KeyCode::Char('s'), KeyModifiers::CONTROL);
    settle(&mut desktop);

    let size = fs::metadata(&saved).unwrap().len();
    assert!(
        files(&desktop, first).panels[1]
            .entries
            .iter()
            .any(|entry| entry.path == saved && entry.size == size)
    );
}

#[test]
fn empty_area_menus_create_and_edit_files_in_both_views_and_panes() {
    use gridline::desktop::{Command, FileContextTarget};

    for view in [FileView::Icons, FileView::Details] {
        for pane in 0..2 {
            let (directory, mut desktop, id) = fixture(0);
            files_mut(&mut desktop, id).panels[pane].set_view(view);
            render(&mut desktop);

            let rows = ui::file_entries(ui::file_panels(content(&desktop, id))[pane]);
            right_click(&mut desktop, rows.right() - 2, rows.bottom() - 2);

            let context = desktop.context_menu.as_ref().unwrap();
            assert_eq!(
                context.target,
                FileContextTarget::Directory(directory.0.clone())
            );

            for command in [
                Command::NewFile,
                Command::Mkdir,
                Command::Icons,
                Command::Details,
                Command::HiddenFiles,
                Command::Refresh,
                Command::TerminalHere,
            ] {
                assert!(context.items.iter().any(|(_, item)| *item == command));
            }

            assert!(!context.items.iter().any(|(_, item)| matches!(
                item,
                Command::Delete | Command::EditFile | Command::CopyFile
            )));
            assert!(render(&mut desktop).contains("Folder actions"));
            assert!(
                files(&desktop, id).panels[pane]
                    .selection
                    .selected()
                    .is_none()
            );
            key(
                &mut desktop,
                KeyCode::Char(if view == FileView::Icons { 'D' } else { 'I' }),
                KeyModifiers::SHIFT,
            );
            assert_eq!(
                files(&desktop, id).panels[pane].view,
                if view == FileView::Icons {
                    FileView::Details
                } else {
                    FileView::Icons
                }
            );
            right_click(&mut desktop, rows.right() - 2, rows.bottom() - 2);
            key(&mut desktop, KeyCode::Char('F'), KeyModifiers::SHIFT);
            assert!(
                matches!(&desktop.dialog, Some(Dialog::Prompt { title, .. }) if title.contains("Create file"))
            );

            let name = "new 資料.txt";
            desktop.event(Event::Paste(name.into()));
            key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
            settle(&mut desktop);

            let path = directory.0.join(name);
            assert_eq!(fs::metadata(&path).unwrap().len(), 0);
            assert_eq!(
                files(&desktop, id).panels[pane].selected().unwrap().path,
                path
            );
            key(&mut desktop, KeyCode::F(4), KeyModifiers::NONE);
            settle(&mut desktop);

            let editor = desktop.focused_app().unwrap();
            assert!(
                matches!(&desktop.apps[&editor], App::Editor(editor) if editor.path.as_ref() == Some(&path) && editor.contents().is_empty())
            );
            desktop.event(Event::Paste("created and edited".into()));
            key(&mut desktop, KeyCode::Char('s'), KeyModifiers::CONTROL);
            settle(&mut desktop);
            assert_eq!(fs::read_to_string(&path).unwrap(), "created and edited");
        }
    }
}

#[test]
fn create_file_validates_names_protects_existing_data_and_cancels_cleanly() {
    use gridline::desktop::Command;

    let (directory, mut desktop, id) = fixture(0);
    desktop.command(Command::NewFile);

    for value in [
        String::new(),
        "../escape.txt".into(),
        directory.0.join("absolute.txt").display().to_string(),
        "alpha/child.txt".into(),
        ".".into(),
        "..".into(),
    ] {
        key(&mut desktop, KeyCode::Char('u'), KeyModifiers::CONTROL);
        desktop.event(Event::Paste(value));
        key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
        assert!(desktop.dialog.is_some());
        assert!(desktop.notice.contains("filename"));
    }

    key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
    assert!(!directory.0.join("absolute.txt").exists());
    assert!(!directory.0.join("alpha/child.txt").exists());
    desktop.command(Command::NewFile);
    desktop.event(Event::Paste("note.txt".into()));
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    settle(&mut desktop);
    assert_eq!(
        fs::read_to_string(directory.0.join("note.txt")).unwrap(),
        "hello from the native editor"
    );
    assert!(desktop.notice.contains("File operation failed"));
    assert_eq!(desktop.focused_app(), Some(id));
}

#[test]
fn empty_area_menu_captures_its_folder_and_offers_keyboard_actions_without_an_item() {
    use gridline::desktop::Command;

    let (directory, mut desktop, id) = fixture(0);
    let rows = ui::file_entries(ui::file_panels(content(&desktop, id))[0]);
    click(&mut desktop, rows.right() - 2, rows.bottom() - 2);
    key(&mut desktop, KeyCode::Menu, KeyModifiers::NONE);
    assert!(render(&mut desktop).contains("Folder actions"));
    key(&mut desktop, KeyCode::F(7), KeyModifiers::NONE);
    desktop.event(Event::Paste("from-empty-space".into()));
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    settle(&mut desktop);
    assert!(directory.0.join("from-empty-space").is_dir());
    desktop.open_directory_context(id, 0, Position::new(rows.x, rows.y));
    files_mut(&mut desktop, id).navigate(0, directory.0.join("alpha"));
    settle(&mut desktop);
    key(&mut desktop, KeyCode::Char('f'), KeyModifiers::NONE);
    assert!(desktop.context_menu.is_none());
    assert!(desktop.dialog.is_none());
    assert!(desktop.notice.contains("changed"));
    desktop.command(Command::GoParent);
    settle(&mut desktop);
    desktop.open_directory_context(id, 0, Position::new(rows.x, rows.y));
    key(&mut desktop, KeyCode::Char('T'), KeyModifiers::SHIFT);

    let app = desktop.focused_app().unwrap();
    let App::Terminal(terminal) = desktop.apps.get_mut(&app).unwrap() else {
        panic!()
    };

    terminal
        .write(b"printf 'EMPTY_CWD=%s\\n' \"$PWD\"\r")
        .unwrap();

    let expected = format!("EMPTY_CWD={}", directory.0.display());
    wait_until(|| {
        desktop.poll();

        matches!(&desktop.apps[&app], App::Terminal(terminal) if terminal.parser.screen().contents().contains(&expected))
    });
}

#[test]
fn icons_select_on_single_click_and_open_directories_on_double_click() {
    let (directory, mut desktop, id) = fixture(0);
    assert_eq!(files(&desktop, id).panels[0].view, FileView::Icons);

    let folder = directory.0.join("alpha");
    let tile = cell(&desktop, id, 0, &folder);
    click(&mut desktop, tile.x + tile.width / 2, tile.y + 1);

    assert_eq!(files(&desktop, id).panels[0].path, directory.0);
    assert_eq!(
        files(&desktop, id).panels[0].selected().unwrap().path,
        folder
    );
    click(&mut desktop, tile.x + tile.width / 2, tile.y + 4);
    settle(&mut desktop);

    assert_eq!(files(&desktop, id).panels[0].path, folder);
    assert_eq!(files(&desktop, id).panels[1].path, directory.0);
    key(&mut desktop, KeyCode::Backspace, KeyModifiers::NONE);
    settle(&mut desktop);
    assert_eq!(files(&desktop, id).panels[0].path, directory.0);
}

#[test]
fn double_clicking_a_file_opens_the_same_native_editor_in_either_view() {
    for view in [FileView::Icons, FileView::Details] {
        let (directory, mut desktop, id) = fixture(0);
        files_mut(&mut desktop, id).panels[0].set_view(view);
        render(&mut desktop);

        let path = directory.0.join("note.txt");
        let tile = cell(&desktop, id, 0, &path);
        click(&mut desktop, tile.x + 2, tile.y);
        assert_eq!(desktop.apps.len(), 1);
        click(&mut desktop, tile.x + 2, tile.y);
        settle(&mut desktop);

        let App::Editor(editor) = &desktop.apps[&desktop.focused_app().unwrap()] else {
            panic!("file did not open");
        };

        assert_eq!(editor.path.as_ref(), Some(&path));
        assert_eq!(editor.contents(), "hello from the native editor");
    }
}

#[test]
fn switching_views_preserves_paths_selection_and_independent_pane_settings() {
    let (directory, mut desktop, id) = fixture(0);
    let folder = directory.0.join("alpha");
    let tile = cell(&desktop, id, 0, &folder);
    click(&mut desktop, tile.x + 2, tile.y + 1);
    key(&mut desktop, KeyCode::Char('v'), KeyModifiers::ALT);
    assert_eq!(desktop.menu, Some((FILES_VIEW_MENU, 0)));
    key(&mut desktop, KeyCode::Char('D'), KeyModifiers::SHIFT);

    assert_eq!(files(&desktop, id).panels[0].view, FileView::Details);
    assert_eq!(files(&desktop, id).panels[1].view, FileView::Details);
    assert_eq!(
        files(&desktop, id).panels[0].selected().unwrap().path,
        folder
    );
    key(&mut desktop, KeyCode::Char('2'), KeyModifiers::CONTROL);
    assert_eq!(files(&desktop, id).panels[0].view, FileView::Icons);
    assert_eq!(
        files(&desktop, id).panels[0].selected().unwrap().path,
        folder
    );

    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    settle(&mut desktop);
    assert_eq!(files(&desktop, id).panels[0].path, folder);
    key(&mut desktop, KeyCode::Char('g'), KeyModifiers::ALT);
    key(&mut desktop, KeyCode::Char('P'), KeyModifiers::SHIFT);
    settle(&mut desktop);
    assert_eq!(files(&desktop, id).panels[0].path, directory.0);
}

#[test]
fn arrow_and_page_keys_navigate_the_icon_grid_and_keep_selection_visible() {
    let (_directory, mut desktop, id) = fixture(60);
    let rows = ui::file_entries(ui::file_panels(content(&desktop, id))[0]);
    let layout = ItemLayout::for_entries(
        rows,
        FileView::Icons,
        files(&desktop, id).panels[0].entries.len(),
    );
    assert_eq!(layout.columns, 4);
    assert!(files(&desktop, id).panels[0].selected().is_none());

    for (code, expected) in [
        (KeyCode::Right, 0),
        (KeyCode::Right, 1),
        (KeyCode::Down, 5),
        (KeyCode::Up, 1),
        (KeyCode::Left, 0),
        (KeyCode::PageDown, layout.columns * layout.rows()),
        (KeyCode::Home, 0),
    ] {
        key(&mut desktop, code, KeyModifiers::NONE);
        render(&mut desktop);

        let panel = &files(&desktop, id).panels[0];
        assert_eq!(panel.selection.selected(), Some(expected));
        assert!(layout.cell(expected, panel.selection.offset()).is_some());
    }

    key(&mut desktop, KeyCode::End, KeyModifiers::NONE);
    render(&mut desktop);

    let panel = &files(&desktop, id).panels[0];
    assert_eq!(panel.selection.selected(), Some(panel.entries.len() - 1));
    assert!(panel.selection.offset() > 0);
    key(&mut desktop, KeyCode::PageUp, KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(files(&desktop, id).active, 1);
}

#[test]
fn scrolled_details_and_icon_hit_testing_select_the_item_actually_under_the_mouse() {
    for view in [FileView::Icons, FileView::Details] {
        let (_directory, mut desktop, id) = fixture(80);
        files_mut(&mut desktop, id).panels[0].set_view(view);
        key(&mut desktop, KeyCode::End, KeyModifiers::NONE);
        render(&mut desktop);

        let panel = &files(&desktop, id).panels[0];
        let expected = panel.entries[panel.selection.offset() + 1].path.clone();
        let target = cell(&desktop, id, 0, &expected);
        click(&mut desktop, target.x + 2, target.y);

        assert_eq!(
            files(&desktop, id).panels[0].selected().unwrap().path,
            expected
        );

        let rows = ui::file_entries(ui::file_panels(content(&desktop, id))[0]);
        desktop.event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: rows.x + 2,
            row: rows.y + 2,
            modifiers: KeyModifiers::NONE,
        }));
        desktop.event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: rows.x + 2,
            row: rows.y + 2,
            modifiers: KeyModifiers::NONE,
        }));
        render(&mut desktop);
        assert_eq!(desktop.apps.len(), 1);
    }
}

#[test]
fn clicking_a_path_replaces_it_and_enter_navigates_only_that_pane_in_both_views() {
    for view in [FileView::Icons, FileView::Details] {
        for pane in 0..2 {
            let (directory, mut desktop, id) = fixture(0);
            let target = directory.0.join("Queue 資料");
            fs::create_dir(&target).unwrap();
            fs::write(target.join("inside.txt"), "inside").unwrap();
            files_mut(&mut desktop, id).panels[pane].set_view(view);

            let panel = ui::file_panels(content(&desktop, id))[pane];
            let field = ui::file_path_field(panel);
            click(&mut desktop, field.x + 1, field.y);

            let value = if pane == 0 {
                "Queue 資料".to_owned()
            } else {
                target.display().to_string()
            };

            for character in value.chars() {
                key(&mut desktop, KeyCode::Char(character), KeyModifiers::NONE);
            }

            let app = files(&desktop, id);
            assert_eq!(app.active, pane);
            assert_eq!(app.panels[pane].path, directory.0);
            assert_eq!(
                app.panels[pane].path_input.as_ref().unwrap().lines(),
                [value]
            );
            assert!(desktop.dialog.is_none());
            assert!(!desktop.quit);
            key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
            settle(&mut desktop);

            let app = files(&desktop, id);
            assert_eq!(app.panels[pane].path, target);
            assert_eq!(app.panels[1 - pane].path, directory.0);
            assert_eq!(app.panels[pane].view, view);
            assert!(app.panels[pane].path_input.is_none());
            assert!(render(&mut desktop).contains("inside.txt"));
        }
    }
}

#[test]
fn inline_path_errors_keep_the_old_listing_and_allow_correction_or_cancel() {
    let (directory, mut desktop, id) = fixture(0);
    let panel = ui::file_panels(content(&desktop, id))[0];
    click(&mut desktop, panel.x + 5, panel.y);
    desktop.event(Event::Paste("missing-folder\nignored second line".into()));
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    // Pending input must not change the submitted path or trigger a second listing.
    key(&mut desktop, KeyCode::Char('q'), KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    desktop.event(Event::Paste("ignored while loading".into()));
    settle(&mut desktop);

    let app = files(&desktop, id);
    assert_eq!(app.panels[0].path, directory.0);
    assert!(
        app.panels[0]
            .entries
            .iter()
            .any(|entry| entry.name == "note.txt")
    );
    assert_eq!(
        app.panels[0].path_input.as_ref().unwrap().lines(),
        ["missing-folder"]
    );
    assert!(desktop.notice.contains("Cannot read"));
    key(&mut desktop, KeyCode::Char('a'), KeyModifiers::CONTROL);
    desktop.event(Event::Paste("alpha".into()));
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    settle(&mut desktop);
    assert_eq!(
        files(&desktop, id).panels[0].path,
        directory.0.join("alpha")
    );

    let panel = ui::file_panels(content(&desktop, id))[0];
    click(&mut desktop, panel.x + 5, panel.y);
    desktop.event(Event::Paste("discard this draft".into()));
    key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
    assert!(files(&desktop, id).panels[0].path_input.is_none());
    assert_eq!(
        files(&desktop, id).panels[0].path,
        directory.0.join("alpha")
    );
}

#[test]
fn inline_path_editing_supports_caret_keys_and_stays_separate_from_item_and_menu_input() {
    use gridline::theme;

    let (directory, mut desktop, id) = fixture(0);
    let panel = ui::file_panels(content(&desktop, id))[0];
    click(&mut desktop, panel.x + 5, panel.y);
    key(&mut desktop, KeyCode::Char('u'), KeyModifiers::CONTROL);
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    assert!(!files(&desktop, id).panels[0].loading);

    for character in "alphx".chars() {
        key(&mut desktop, KeyCode::Char(character), KeyModifiers::NONE);
    }

    key(&mut desktop, KeyCode::Left, KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Delete, KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Char('a'), KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Char('m'), KeyModifiers::CONTROL);
    key(&mut desktop, KeyCode::Home, KeyModifiers::NONE);
    key(&mut desktop, KeyCode::End, KeyModifiers::NONE);

    let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let caret = (ui::file_path_field(panel).x + 5, panel.y);
    assert_eq!(terminal.backend().buffer()[caret].bg, theme::ACCENT);

    let field = ui::file_path_field(panel);
    let line: String = (field.x..field.right())
        .map(|x| terminal.backend().buffer()[(x, field.y)].symbol())
        .collect();

    assert_eq!(line.trim(), "alpha");
    assert_eq!(
        terminal.backend().buffer()[(field.right() - 1, field.y)].bg,
        theme::TITLE_ACTIVE
    );
    assert_eq!(
        files(&desktop, id).panels[0]
            .path_input
            .as_ref()
            .unwrap()
            .lines(),
        ["alpha"]
    );

    key(&mut desktop, KeyCode::F(10), KeyModifiers::NONE);
    assert_eq!(desktop.menu, Some((FILES_MENU, 0)));
    key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Tab, KeyModifiers::NONE);
    assert!(files(&desktop, id).panels[0].path_input.is_none());
    assert_eq!(files(&desktop, id).active, 1);

    let other = ui::file_panels(content(&desktop, id))[1];
    click(&mut desktop, other.x + 5, other.y);
    key(&mut desktop, KeyCode::BackTab, KeyModifiers::SHIFT);
    assert_eq!(files(&desktop, id).active, 0);
    click(&mut desktop, panel.x + 5, panel.y);

    let target = cell(&desktop, id, 0, &directory.0.join("note.txt"));
    click(&mut desktop, target.x + 2, target.y);
    assert!(files(&desktop, id).panels[0].path_input.is_none());
    assert_eq!(
        files(&desktop, id).panels[0].selected().unwrap().name,
        "note.txt"
    );
}

#[test]
fn paths_and_item_counts_have_different_backgrounds_in_both_panes_and_views() {
    let (_directory, mut desktop, id) = fixture(0);
    let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();

    for view in [FileView::Icons, FileView::Details] {
        for panel in &mut files_mut(&mut desktop, id).panels {
            panel.set_view(view);
        }

        for active in 0..2 {
            files_mut(&mut desktop, id).active = active;
            terminal
                .draw(|frame| ui::render(frame, &mut desktop))
                .unwrap();

            let buffer = terminal.backend().buffer();

            for panel in ui::file_panels(content(&desktop, id)) {
                assert_ne!(
                    buffer[(panel.x, panel.y)].bg,
                    buffer[(panel.x, panel.y + 1)].bg
                );
            }
        }
    }
}

#[test]
fn long_inline_paths_scroll_with_the_caret_and_survive_small_window_resizes() {
    use gridline::theme;

    let (_directory, mut desktop, id) = fixture(0);
    let panel = ui::file_panels(content(&desktop, id))[0];
    click(&mut desktop, panel.x + 5, panel.y);

    let value = format!("{}/tail", "資料".repeat(80));
    desktop.event(Event::Paste(value.clone()));

    let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let field = ui::file_path_field(panel);
    let line: String = (field.x..field.right())
        .map(|x| terminal.backend().buffer()[(x, field.y)].symbol())
        .collect();

    assert!(line.contains("tail"));
    assert!(
        (field.x..field.right())
            .any(|x| terminal.backend().buffer()[(x, field.y)].bg == theme::ACCENT),
        "line {line:?}, cursor {:?}, scroll {:?}",
        files(&desktop, id).panels[0]
            .path_input
            .as_ref()
            .unwrap()
            .cursor(),
        files(&desktop, id).panels[0]
            .path_input
            .as_ref()
            .unwrap()
            .scroll_offset(),
    );

    for (width, height) in [(24, 8), (1, 4), (0, 0), (80, 20), (200, 50)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| ui::render(frame, &mut desktop))
            .unwrap();
        assert_eq!(
            files(&desktop, id).panels[0]
                .path_input
                .as_ref()
                .unwrap()
                .lines(),
            [value.as_str()]
        );
    }
}

#[cfg(unix)]
#[test]
fn submitting_an_unchanged_non_utf8_path_preserves_the_original_directory() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};

    let directory = TempDirectory::new();
    let path = directory
        .0
        .join(OsString::from_vec(b"folder-\xff".to_vec()));

    fs::create_dir(&path).unwrap();
    fs::write(path.join("note.txt"), "note").unwrap();

    let mut desktop = commander::with_area(path.clone(), false, Rect::new(0, 0, 200, 50));
    let id = desktop.focused_app().unwrap();
    settle(&mut desktop);

    let panel = ui::file_panels(content(&desktop, id))[0];
    click(&mut desktop, panel.x + 5, panel.y);
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    settle(&mut desktop);
    assert_eq!(files(&desktop, id).panels[0].path, path);
    assert!(files(&desktop, id).panels[0].path_input.is_none());
}

#[test]
fn location_prompt_resolves_relative_directories_and_bad_paths_leave_navigation_usable() {
    let (directory, mut desktop, id) = fixture(0);

    for (value, expected) in [
        ("alpha", directory.0.join("alpha")),
        ("..", directory.0.clone()),
    ] {
        key(&mut desktop, KeyCode::Char('l'), KeyModifiers::CONTROL);
        assert!(render(&mut desktop).contains(" Go to directory "));
        key(&mut desktop, KeyCode::Char('u'), KeyModifiers::CONTROL);
        desktop.event(Event::Paste(value.into()));
        key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
        settle(&mut desktop);
        assert_eq!(files(&desktop, id).panels[0].path, expected);
    }

    key(&mut desktop, KeyCode::Char('l'), KeyModifiers::CONTROL);
    key(&mut desktop, KeyCode::Char('u'), KeyModifiers::CONTROL);
    desktop.event(Event::Paste("does-not-exist".into()));
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    settle(&mut desktop);
    assert_eq!(files(&desktop, id).panels[0].path, directory.0);
    assert!(desktop.notice.contains("Cannot read"));
}

#[test]
fn bare_q_opens_an_exit_dialog_and_requires_explicit_confirmation() {
    let (_directory, mut desktop, _) = fixture(0);

    for cancel in [KeyCode::Enter, KeyCode::Char('N'), KeyCode::Esc] {
        key(&mut desktop, KeyCode::Char('Q'), KeyModifiers::SHIFT);
        assert!(!desktop.quit);
        assert!(matches!(
            desktop.dialog,
            Some(Dialog::Confirm {
                action: Confirm::Quit,
                ..
            })
        ));
        assert!(render(&mut desktop).contains("Exit Gridline"));
        key(&mut desktop, cancel, KeyModifiers::NONE);
        assert!(desktop.dialog.is_none());
        assert!(!desktop.quit);
    }

    key(&mut desktop, KeyCode::Char('q'), KeyModifiers::NONE);

    let model = desktop.dialog.as_ref().unwrap();
    let dialog = ui::dialog_rect(desktop.area, model);
    let button = ui::dialog_buttons(dialog, model)[1].0;
    click(&mut desktop, button.x + 2, button.y + 1);
    assert!(desktop.quit);
}

#[test]
fn slow_or_different_clicks_do_not_accidentally_open_items() {
    let (directory, mut desktop, id) = fixture(0);
    let path = directory.0.join("note.txt");
    let files = files_mut(&mut desktop, id);
    let index = files.panels[0]
        .entries
        .iter()
        .position(|entry| entry.path == path)
        .unwrap();

    let start = Instant::now();

    assert!(files.click(0, Some(index), start).is_none());
    assert!(
        files
            .click(0, Some(index), start + Duration::from_millis(600))
            .is_none()
    );
    assert!(
        files
            .click(1, Some(index), start + Duration::from_millis(650))
            .is_none()
    );
    assert!(
        files
            .click(0, None, start + Duration::from_millis(700))
            .is_none()
    );
    assert!(files.panels[0].selected().is_none());
    assert!(
        files
            .click(0, Some(index), start + Duration::from_millis(750))
            .is_none()
    );
    assert_eq!(
        files.click(0, Some(index), start + Duration::from_millis(800)),
        Some(path)
    );
}

#[test]
fn icon_cells_and_mouse_coordinates_share_exact_rounded_boundaries() {
    let area = Rect::new(3, 7, 46, 20);
    let layout = ItemLayout::new(area, FileView::Icons);
    assert_eq!(layout.columns, 3);
    assert_eq!(layout.rows(), 3);
    assert_eq!(layout.cell(0, 0), Some(Rect::new(3, 7, 15, 6)));
    assert_eq!(layout.cell(1, 0), Some(Rect::new(18, 7, 15, 6)));
    assert_eq!(layout.cell(2, 0), Some(Rect::new(33, 7, 16, 6)));

    for index in 0..9 {
        let cell = layout.cell(index, 0).unwrap();

        for point in [
            Position::new(cell.x, cell.y),
            Position::new(cell.right() - 1, cell.bottom() - 1),
        ] {
            assert_eq!(layout.hit(point, 0, 12), Some(index));
        }
    }

    assert_eq!(layout.hit(Position::new(3, 7), 6, 20), Some(6));
    assert!(layout.cell(5, 6).is_none());
    assert!(layout.cell(9, 0).is_none());
    assert!(layout.hit(Position::new(3, 13), 0, 3).is_none());
    assert!(layout.hit(Position::new(49, 7), 0, 20).is_none());

    let compact = ItemLayout::new(Rect::new(0, 0, 12, 3), FileView::Icons);
    assert_eq!((compact.columns, compact.cell_height), (1, 1));
    assert!(
        ItemLayout::new(Rect::default(), FileView::Icons)
            .hit(Position::new(0, 0), 0, 1)
            .is_none()
    );
}

#[test]
fn icon_view_renders_folder_and_file_shapes_with_names_below_them() {
    let (directory, mut desktop, id) = fixture(0);
    files_mut(&mut desktop, id).panels[1].set_view(FileView::Icons);

    let folder = cell(&desktop, id, 0, &directory.0.join("alpha"));
    let file = cell(&desktop, id, 0, &directory.0.join("note.txt"));
    let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let buffer = terminal.backend().buffer();

    let text = |rect: Rect| -> String {
        (rect.y..rect.bottom())
            .flat_map(|y| (rect.x..rect.right()).map(move |x| (x, y)))
            .map(|point| buffer[point].symbol())
            .collect()
    };

    assert!(text(Rect::new(folder.x, folder.y, folder.width, 4)).contains('┘'));
    assert_eq!(
        text(Rect::new(folder.x, folder.y, folder.width, 1)).trim(),
        "╭──┬────╮"
    );
    assert_eq!(
        text(Rect::new(folder.x, folder.y + 3, folder.width, 1))
            .trim()
            .chars()
            .count(),
        9
    );
    assert!(text(Rect::new(folder.x, folder.y + 4, folder.width, 2)).contains("alpha"));
    assert!(text(Rect::new(file.x, file.y, file.width, 4)).contains('╭'));
    assert!(text(Rect::new(file.x, file.y + 4, file.width, 2)).contains("note.txt"));

    desktop.command(gridline::desktop::Command::Arrange(
        gridline::geometry::Layout::Floating,
    ));
    desktop.windows[0].floating = Rect::new(3, 4, 24, 40);
    desktop.reflow();
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let buffer = terminal.backend().buffer();

    for pane in 0..2 {
        let folder = cell(&desktop, id, pane, &directory.0.join("alpha"));
        assert!(folder.width < 12);

        let row = |y| {
            (folder.x..folder.right())
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        };

        assert_eq!(row(folder.y).trim(), "╭──┬────╮");
        assert_eq!(row(folder.y + 3).trim(), "╰───────╯");
        assert!(row(folder.y + 4).contains("alpha"));
    }
}

fn right_click(desktop: &mut Desktop, x: u16, y: u16) {
    desktop.event(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Right),
        column: x,
        row: y,
        modifiers: KeyModifiers::NONE,
    }));
}

#[test]
fn right_click_in_both_views_selects_the_target_and_mouse_open_uses_that_item() {
    for view in [FileView::Icons, FileView::Details] {
        let (directory, mut desktop, id) = fixture(0);
        files_mut(&mut desktop, id).panels[1].set_view(view);
        render(&mut desktop);

        let path = directory.0.join("note.txt");
        let tile = cell(&desktop, id, 1, &path);
        right_click(&mut desktop, tile.x + 2, tile.y);
        assert_eq!(files(&desktop, id).active, 1);

        let context = desktop.context_menu.as_ref().unwrap();
        assert_eq!(
            context.target,
            gridline::desktop::FileContextTarget::Entry(path.clone())
        );
        assert_eq!(context.app, id);
        assert!(
            context
                .items
                .iter()
                .any(|(_, command)| *command == gridline::desktop::Command::EditFile)
        );
        assert!(render(&mut desktop).contains("Item actions"));

        let rect = ui::context_menu_rect(desktop.area, desktop.context_menu.as_ref().unwrap());
        click(&mut desktop, rect.x + 2, ui::menu_body(rect).y);
        settle(&mut desktop);
        assert!(desktop.context_menu.is_none());
        assert!(
            matches!(&desktop.apps[&desktop.focused_app().unwrap()], App::Editor(editor) if editor.path.as_ref() == Some(&path))
        );
    }
}

#[test]
fn directory_context_menus_open_folders_offer_transfers_and_omit_edit() {
    for view in [FileView::Icons, FileView::Details] {
        let (directory, mut desktop, id) = fixture(0);
        files_mut(&mut desktop, id).panels[0].set_view(view);
        render(&mut desktop);

        let folder = directory.0.join("alpha");
        let tile = cell(&desktop, id, 0, &folder);
        right_click(&mut desktop, tile.x + 1, tile.y);

        let context = desktop.context_menu.as_ref().unwrap();
        assert!(
            !context
                .items
                .iter()
                .any(|(_, command)| *command == gridline::desktop::Command::EditFile)
        );
        assert!(
            context
                .items
                .iter()
                .any(|(_, command)| *command == gridline::desktop::Command::CopyFile)
        );
        assert!(
            context
                .items
                .iter()
                .any(|(_, command)| *command == gridline::desktop::Command::MoveFile)
        );
        key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
        settle(&mut desktop);
        assert_eq!(files(&desktop, id).panels[0].path, folder);

        let parent = cell(&desktop, id, 0, &directory.0);
        right_click(&mut desktop, parent.x + 1, parent.y);
        assert!(
            !desktop
                .context_menu
                .as_ref()
                .unwrap()
                .items
                .iter()
                .any(|(_, command)| *command == gridline::desktop::Command::Delete)
        );
    }
}

#[test]
fn context_menu_keyboard_navigation_dismissal_and_target_validation_are_modal() {
    let (directory, mut desktop, id) = fixture(0);
    let path = directory.0.join("note.txt");
    let tile = cell(&desktop, id, 0, &path);
    click(&mut desktop, tile.x + 1, tile.y);
    key(&mut desktop, KeyCode::F(10), KeyModifiers::SHIFT);

    let count = desktop.context_menu.as_ref().unwrap().items.len();

    for (code, expected) in [
        (KeyCode::Up, count - 1),
        (KeyCode::Down, 0),
        (KeyCode::End, count - 1),
        (KeyCode::Home, 0),
    ] {
        key(&mut desktop, code, KeyModifiers::NONE);
        assert_eq!(desktop.context_menu.as_ref().unwrap().selected, expected);
    }

    desktop.event(Event::Paste("ignored".into()));
    key(&mut desktop, KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert!(desktop.dialog.is_none());

    let outside = desktop.area.right() - 1;
    click(&mut desktop, outside, 0);
    assert!(desktop.context_menu.is_none());
    assert!(desktop.menu.is_none());

    key(&mut desktop, KeyCode::Menu, KeyModifiers::NONE);
    assert!(desktop.context_menu.is_some());
    key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
    assert!(desktop.context_menu.is_none());
    right_click(&mut desktop, tile.x + 1, tile.y);
    files_mut(&mut desktop, id).panels[0]
        .entries
        .retain(|entry| entry.path != path);
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    assert!(desktop.context_menu.is_none());
    assert_eq!(desktop.apps.len(), 1);
    assert!(desktop.notice.contains("selected item changed"));
}

#[test]
fn context_menu_commands_reuse_confirmation_and_resizing_closes_the_popup() {
    let (directory, mut desktop, id) = fixture(0);
    let path = directory.0.join("note.txt");
    let tile = cell(&desktop, id, 0, &path);
    right_click(&mut desktop, tile.x + 2, tile.y);
    key(&mut desktop, KeyCode::F(8), KeyModifiers::NONE);
    assert!(matches!(desktop.dialog, Some(Dialog::Confirm { .. })));
    key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
    assert!(path.exists());

    right_click(&mut desktop, tile.x + 2, tile.y);
    desktop.resize(Rect::new(0, 0, 180, 45));
    assert!(desktop.context_menu.is_none());
    render(&mut desktop);
    key(&mut desktop, KeyCode::Menu, KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Char('g'), KeyModifiers::CONTROL);
    key(&mut desktop, KeyCode::Char('q'), KeyModifiers::NONE);
    assert!(matches!(
        desktop.dialog,
        Some(Dialog::Confirm {
            action: Confirm::Quit,
            ..
        })
    ));
}

#[test]
fn context_popup_and_dialog_buttons_fit_tiny_screens_and_center_on_large_screens() {
    let (_directory, mut desktop, id) = fixture(0);

    for (width, height) in [(0, 0), (1, 1), (10, 5), (38, 12), (200, 50)] {
        desktop.resize(Rect::new(0, 0, width, height));
        desktop.open_file_context(id, 0, Position::new(u16::MAX, u16::MAX));
        render(&mut desktop);

        if let Some(context) = &desktop.context_menu {
            let rect = ui::context_menu_rect(desktop.area, context);
            assert!(rect.right() <= desktop.area.right());
            assert!(rect.bottom() <= desktop.area.bottom());
        }

        desktop.command(gridline::desktop::Command::Quit);
        render(&mut desktop);

        let model = desktop.dialog.as_ref().unwrap();
        let rect = ui::dialog_rect(desktop.area, model);

        for (button, _) in ui::dialog_buttons(rect, model) {
            assert!(button.right() <= rect.right());
            assert!(button.bottom() <= rect.bottom());
        }

        key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
    }

    desktop.command(gridline::desktop::Command::Quit);

    let model = desktop.dialog.as_ref().unwrap();
    let dialog = ui::dialog_rect(desktop.area, model);
    let buttons = ui::dialog_buttons(dialog, model);
    assert_eq!(buttons[0].0.height, 3);
    assert_eq!(buttons[1].0.width, 19);

    let left_margin = buttons[0].0.x - dialog.x;
    let right_margin = dialog.right() - buttons[1].0.right();
    assert!(left_margin.abs_diff(right_margin) <= 1);
    assert_eq!(dialog.height, 13);
    key(&mut desktop, KeyCode::Right, KeyModifiers::NONE);
    assert!(desktop.dialog_accept);
    key(&mut desktop, KeyCode::Left, KeyModifiers::NONE);
    assert!(!desktop.dialog_accept);
    key(&mut desktop, KeyCode::Tab, KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    assert!(desktop.quit);
}

#[test]
fn executables_open_clock_windows_from_enter_double_click_and_context_run_in_both_views() {
    use gridline::desktop::Command;

    for view in [FileView::Icons, FileView::Details] {
        for method in 0..3 {
            let (directory, mut desktop, id) = fixture(0);
            let path = directory.0.join("gridline-clock");
            fs::copy(env!("CARGO_BIN_EXE_gridline-clock"), &path).unwrap();
            files_mut(&mut desktop, id).refresh();
            settle(&mut desktop);
            files_mut(&mut desktop, id).panels[0].set_view(view);
            render(&mut desktop);

            let tile = cell(&desktop, id, 0, &path);
            click(&mut desktop, tile.x + 1, tile.y);

            match method {
                0 => key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE),
                1 => click(&mut desktop, tile.x + 1, tile.y),
                _ => {
                    right_click(&mut desktop, tile.x + 1, tile.y);
                    assert!(
                        desktop
                            .context_menu
                            .as_ref()
                            .unwrap()
                            .items
                            .iter()
                            .any(|(_, command)| *command == Command::RunFile)
                    );
                    key(&mut desktop, KeyCode::Char('R'), KeyModifiers::SHIFT);
                }
            }

            assert_eq!(desktop.windows.len(), 2);
            assert_eq!(files(&desktop, id).panels[0].path, directory.0);

            let child = desktop.focused_app().unwrap();
            assert!(
                matches!(&desktop.apps[&child], App::Terminal(terminal) if terminal.label == "gridline-clock")
            );
            wait_until(|| {
                desktop.poll();

                matches!(&desktop.apps[&child], App::Terminal(terminal) if terminal.parser.screen().contents().contains("GRIDLINE CLOCK"))
            });

            let App::Terminal(terminal) = desktop.apps.get_mut(&child).unwrap() else {
                unreachable!()
            };

            terminal.write(b"q").unwrap();
            wait_until(|| {
                desktop.poll();

                matches!(&desktop.apps[&child], App::Terminal(terminal) if terminal.exited)
            });
            assert!(!desktop.quit);
            assert_eq!(desktop.windows.len(), 2);
        }
    }
}

#[cfg(unix)]
#[test]
fn launch_keeps_paths_literal_sets_cwd_and_reports_permission_failures_without_losing_files() {
    use std::os::unix::fs::PermissionsExt;

    let (directory, mut desktop, id) = fixture(0);
    let path = directory.0.join("demo '$(touch SHOULD_NOT_EXIST)' script");
    fs::write(&path, "#!/bin/sh\nprintf 'LAUNCH_CWD=%s\\n' \"$PWD\"\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    files_mut(&mut desktop, id).refresh();
    settle(&mut desktop);
    render(&mut desktop);

    let tile = cell(&desktop, id, 0, &path);
    click(&mut desktop, tile.x + 1, tile.y);
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);

    let child = desktop.focused_app().unwrap();
    let expected = format!("LAUNCH_CWD={}", directory.0.display());
    wait_until(|| {
        desktop.poll();

        matches!(&desktop.apps[&child], App::Terminal(terminal) if terminal.exited && terminal.parser.screen().contents().contains(&expected))
    });
    assert!(!directory.0.join("SHOULD_NOT_EXIST").exists());
    desktop.command(gridline::desktop::Command::Close);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(desktop.windows.len(), 1);
    assert!(desktop.notice.contains("Cannot execute"));
    assert_eq!(desktop.focused_app(), Some(id));
}

#[test]
fn editing_an_executable_is_explicit_and_terminal_here_uses_the_selected_folder() {
    let (directory, mut desktop, id) = fixture(0);
    let folder = directory.0.join("alpha");
    let tile = cell(&desktop, id, 0, &folder);
    right_click(&mut desktop, tile.x + 1, tile.y);
    key(&mut desktop, KeyCode::Char('t'), KeyModifiers::NONE);

    let child = desktop.focused_app().unwrap();
    let App::Terminal(terminal) = desktop.apps.get_mut(&child).unwrap() else {
        panic!("expected terminal")
    };

    terminal
        .write(b"printf 'CONTEXT_CWD=%s\\n' \"$PWD\"\r")
        .unwrap();

    let expected = format!("CONTEXT_CWD={}", folder.display());
    wait_until(|| {
        desktop.poll();

        matches!(&desktop.apps[&child], App::Terminal(terminal) if terminal.parser.screen().contents().contains(&expected))
    });
    desktop.command(gridline::desktop::Command::Close);

    let path = directory.0.join("editable-script");
    fs::write(&path, "#!/bin/sh\necho do-not-run").unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    files_mut(&mut desktop, id).refresh();
    settle(&mut desktop);
    render(&mut desktop);

    let tile = cell(&desktop, id, 0, &path);
    right_click(&mut desktop, tile.x + 1, tile.y);
    key(&mut desktop, KeyCode::F(4), KeyModifiers::NONE);
    settle(&mut desktop);
    assert!(
        matches!(&desktop.apps[&desktop.focused_app().unwrap()], App::Editor(editor) if editor.path.as_ref() == Some(&path))
    );
}

#[cfg(unix)]
#[test]
fn details_columns_align_metadata_and_drop_secondary_fields_in_narrow_panes() {
    use std::{
        fs::{File, FileTimes},
        os::unix::fs::PermissionsExt,
        time::UNIX_EPOCH,
    };

    let (directory, mut desktop, id) = fixture(0);
    let path = directory.0.join("note.txt");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    File::open(&path)
        .unwrap()
        .set_times(FileTimes::new().set_modified(UNIX_EPOCH))
        .unwrap();
    files_mut(&mut desktop, id).refresh();
    settle(&mut desktop);

    for panel in &mut files_mut(&mut desktop, id).panels {
        panel.set_view(FileView::Details);
    }

    let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let buffer = terminal.backend().buffer();
    let panel = ui::file_panels(content(&desktop, id))[0];
    let target = cell(&desktop, id, 0, &path);
    let line = |y| -> String {
        (panel.x..panel.right())
            .map(|x| buffer[(x, y)].symbol())
            .collect()
    };

    let header = line(panel.y + 1);
    let row = line(target.y);
    assert!(row.contains("note.txt"));
    assert!(row.contains("1970-01-01 00:00"));
    assert!(row.contains("-rw-r-----"));

    let column = |text: &str, value: &str| text[..text.find(value).unwrap()].chars().count();
    assert_eq!(column(&header, "Modified UTC"), column(&row, "1970"));
    assert_eq!(column(&header, "Mode"), column(&row, "-rw"));

    let date_x = panel.x + column(&row, "1970") as u16;
    let name_x = panel.x + column(&row, "note.txt") as u16;
    assert_ne!(buffer[(date_x, target.y)].fg, buffer[(name_x, target.y)].fg);
    assert!(
        !buffer[(name_x, target.y)]
            .modifier
            .contains(ratatui::style::Modifier::BOLD)
    );

    desktop.resize(Rect::new(0, 0, 90, 35));

    let text = render(&mut desktop);
    assert!(text.contains("Size"));
    assert!(text.contains("note.txt"));
    assert!(!text.contains("Modified UTC"));
    assert!(!text.contains("-rw-r-----"));
}

#[test]
fn folder_and_file_names_keep_distinct_colors_in_both_views_and_when_selected() {
    use ratatui::style::{Color, Modifier};

    let (directory, mut desktop, id) = fixture(0);
    let samples = [
        ("alpha", "a", Color::Rgb(91, 190, 218)),
        ("note.txt", "n", gridline::theme::TEXT),
        ("source.rs", "s", Color::Rgb(180, 155, 228)),
        ("options.json", "o", Color::Rgb(146, 157, 235)),
        ("picture.png", "p", Color::Rgb(210, 153, 189)),
        ("archive.zip", "a", Color::Rgb(211, 181, 126)),
        ("unknown.bin", "u", gridline::theme::TEXT),
    ];

    for (name, _, _) in samples.iter().skip(2) {
        fs::write(directory.0.join(name), "sample").unwrap();
    }

    files_mut(&mut desktop, id).refresh();
    settle(&mut desktop);

    let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();

    for view in [FileView::Icons, FileView::Details] {
        for panel in &mut files_mut(&mut desktop, id).panels {
            panel.set_view(view);
        }

        for (selected, _, _) in samples {
            let panel = &mut files_mut(&mut desktop, id).panels[0];
            let index = panel
                .entries
                .iter()
                .position(|entry| entry.name == selected)
                .unwrap();

            panel.selection.select(Some(index));
            terminal
                .draw(|frame| ui::render(frame, &mut desktop))
                .unwrap();

            let buffer = terminal.backend().buffer();

            for pane in 0..2 {
                for (name, first, expected) in samples {
                    let tile = cell(&desktop, id, pane, &directory.0.join(name));
                    let label = (tile.y..tile.bottom())
                        .flat_map(|y| (tile.x..tile.right()).map(move |x| (x, y)))
                        .map(|point| &buffer[point])
                        .find(|cell| cell.symbol() == first)
                        .expect("filename should be visible");

                    assert_eq!(label.fg, expected, "{view:?}, pane {pane}, {name}");
                    assert!(!label.modifier.contains(Modifier::BOLD));

                    if name != "alpha"
                        && let Color::Rgb(r, g, b) = label.fg
                    {
                        let distance = u16::from(r.abs_diff(91))
                            + u16::from(g.abs_diff(190))
                            + u16::from(b.abs_diff(218));

                        assert!(
                            distance >= 100,
                            "{name} must stay visibly distinct from folder cyan"
                        );
                    }

                    if pane == 0 && name == selected {
                        assert_eq!(label.bg, gridline::theme::SELECTION);
                    }
                }
            }
        }
    }
}

#[test]
fn icon_view_has_compact_parent_and_distinct_document_kinds_with_names_below_them() {
    let (directory, mut desktop, id) = fixture(0);
    let samples = [
        ("source.rs", "rs"),
        ("options.json", "─┼──"),
        ("picture.png", "╱╲╱╲"),
        ("archive.zip", "╫"),
        ("plain.bin", "╭"),
    ];

    for (name, _) in samples {
        fs::write(directory.0.join(name), "sample").unwrap();
    }

    files_mut(&mut desktop, id).refresh();
    settle(&mut desktop);

    let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let buffer = terminal.backend().buffer();
    let text = |rect: Rect| -> String {
        (rect.y..rect.bottom())
            .flat_map(|y| (rect.x..rect.right()).map(move |x| (x, y)))
            .map(|point| buffer[point].symbol())
            .collect()
    };

    for (name, symbol) in samples {
        let tile = cell(&desktop, id, 0, &directory.0.join(name));
        assert!(
            text(Rect::new(tile.x, tile.y, tile.width, 4)).contains(symbol),
            "{name}"
        );
        assert!(text(Rect::new(tile.x, tile.y + 4, tile.width, 2)).contains(name));
    }

    let parent = cell(&desktop, id, 0, directory.0.parent().unwrap());
    let drawn_rows = (0..4)
        .filter(|offset| {
            !text(Rect::new(parent.x, parent.y + offset, parent.width, 1))
                .trim()
                .is_empty()
        })
        .count();

    assert_eq!(drawn_rows, 1);
    assert!(text(Rect::new(parent.x, parent.y, parent.width, 4)).contains("↰ up"));
}

#[test]
fn source_language_badges_match_in_icon_and_detail_views() {
    let (directory, mut desktop, id) = fixture(0);
    let samples = [
        ("main.rs", "rs"),
        ("caps.RS", "rs"),
        ("app.py", "py"),
        ("site.js", "js"),
        ("web.ts", "ts"),
        ("tool.go", "go"),
        ("main.c", "c "),
        ("header.h", "c "),
        ("main.cpp", "c+"),
        ("Demo.java", "jv"),
        ("run.sh", "sh"),
        ("page.html", "<>"),
        ("main.css", "##"),
        ("data.sql", "db"),
        ("main.lua", "lu"),
        ("app.rb", "rb"),
        ("Dockerfile", "dk"),
        ("Makefile", "mk"),
    ];

    for (name, _) in samples {
        fs::write(directory.0.join(name), "source").unwrap();
    }

    files_mut(&mut desktop, id).refresh();
    settle(&mut desktop);

    for view in [FileView::Icons, FileView::Details] {
        files_mut(&mut desktop, id).panels[0].set_view(view);

        let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
        terminal
            .draw(|frame| ui::render(frame, &mut desktop))
            .unwrap();

        let buffer = terminal.backend().buffer();

        for (name, badge) in samples {
            let tile = cell(&desktop, id, 0, &directory.0.join(name));
            let text: String = if view == FileView::Icons {
                (tile.x..tile.right())
                    .map(|x| buffer[(x, tile.y + 2)].symbol())
                    .collect()
            } else {
                (tile.x + 2..tile.x + 4)
                    .map(|x| buffer[(x, tile.y)].symbol())
                    .collect()
            };

            assert!(
                text.contains(badge),
                "{name} must display {badge:?} in {view:?}: {text:?}"
            );

            if view == FileView::Details {
                assert_eq!(
                    buffer[(tile.x + 4, tile.y)].symbol(),
                    " ",
                    "type badges need a filename gutter"
                );
            }
        }
    }
}
