use super::*;
use gridline::{desktop::Command, theme::SELECTION};

pub(super) fn selected(desktop: &Desktop, id: AppId, pane: usize) -> Vec<String> {
    files(desktop, id).panels[pane]
        .selected_entries()
        .map(|entry| entry.name.to_string_lossy().into_owned())
        .collect()
}

pub(super) fn item_mouse(
    desktop: &mut Desktop,
    id: AppId,
    pane: usize,
    path: &Path,
    button: MouseButton,
    modifiers: KeyModifiers,
) {
    let tile = cell(desktop, id, pane, path);

    for kind in [MouseEventKind::Down(button), MouseEventKind::Up(button)] {
        desktop.event(Event::Mouse(MouseEvent {
            kind,
            column: tile.x + 1,
            row: tile.y,
            modifiers,
        }));
    }
}

pub(super) fn context_action_mouse(desktop: &mut Desktop, command: Command) {
    let context = desktop.context_menu.as_ref().unwrap();
    let rect = ui::context_menu_rect(desktop.area, context);
    let body = ui::menu_body(rect);
    let index = context
        .items
        .iter()
        .position(|(_, item)| *item == command)
        .unwrap();
    let first = ui::context_first(context, rect);

    click(desktop, body.x + 1, body.y + (index - first) as u16);
}

pub(super) fn confirm_mouse(desktop: &mut Desktop, accept: bool) {
    let dialog = desktop.dialog.as_ref().unwrap();
    let rect = ui::dialog_rect(desktop.area, dialog);
    let button = ui::dialog_buttons(rect, dialog)
        .into_iter()
        .find(|(_, value)| *value == accept)
        .unwrap()
        .0;

    click(desktop, button.x + 1, button.y + 1);
}

#[test]
fn mouse_menu_operations_apply_to_mixed_groups_in_either_pane_and_view() {
    for pane in 0..2 {
        for view in [FileView::Icons, FileView::Details] {
            for command in [Command::CopyFile, Command::MoveFile, Command::Delete] {
                let (source, mut desktop, id) = fixture(0);
                let destination = TempDirectory::new();
                fs::create_dir(source.0.join("alpha/資料")).unwrap();
                fs::write(source.0.join("alpha/資料/inside.txt"), "folder contents").unwrap();
                files_mut(&mut desktop, id).navigate(1 - pane, destination.0.clone());
                files_mut(&mut desktop, id).panels[pane].set_view(view);
                settle(&mut desktop);

                for (name, modifiers) in [
                    ("alpha", KeyModifiers::NONE),
                    ("note.txt", KeyModifiers::CONTROL),
                ] {
                    item_mouse(
                        &mut desktop,
                        id,
                        pane,
                        &source.0.join(name),
                        MouseButton::Left,
                        modifiers,
                    );
                }

                for accept in [false, true] {
                    item_mouse(
                        &mut desktop,
                        id,
                        pane,
                        &source.0.join("alpha"),
                        MouseButton::Right,
                        KeyModifiers::NONE,
                    );
                    assert_eq!(selected(&desktop, id, pane), ["alpha", "note.txt"]);
                    assert_eq!(desktop.context_menu.as_ref().unwrap().targets.len(), 2);
                    assert!(render(&mut desktop).contains("2 selected items"));
                    context_action_mouse(&mut desktop, command);
                    let Some(Dialog::Confirm { message, .. }) = &desktop.dialog else {
                        panic!("expected confirmation");
                    };
                    assert!(message.contains("2 selected items"));
                    assert!(message.contains("folder contents"));
                    confirm_mouse(&mut desktop, accept);
                    settle(&mut desktop);

                    if !accept {
                        assert!(source.0.join("alpha/資料/inside.txt").exists());
                        assert!(source.0.join("note.txt").exists());
                        assert_eq!(fs::read_dir(&destination.0).unwrap().count(), 0);
                    }
                }

                if command != Command::Delete {
                    assert_eq!(
                        fs::read_to_string(destination.0.join("alpha/資料/inside.txt")).unwrap(),
                        "folder contents"
                    );
                    assert_eq!(
                        fs::read_to_string(destination.0.join("note.txt")).unwrap(),
                        "hello from the native editor"
                    );
                } else {
                    assert_eq!(fs::read_dir(&destination.0).unwrap().count(), 0);
                }

                assert_eq!(
                    source.0.join("alpha").exists(),
                    command == Command::CopyFile
                );
                assert_eq!(
                    source.0.join("note.txt").exists(),
                    command == Command::CopyFile
                );
                assert!(
                    source.0.join("資料").is_dir(),
                    "unselected folders stay intact"
                );
            }
        }
    }
}

#[test]
fn a_changed_group_stops_context_actions_even_when_the_clicked_item_survives() {
    let (directory, mut desktop, id) = fixture(0);

    for (name, modifiers) in [
        ("alpha", KeyModifiers::NONE),
        ("note.txt", KeyModifiers::CONTROL),
    ] {
        item_mouse(
            &mut desktop,
            id,
            0,
            &directory.0.join(name),
            MouseButton::Left,
            modifiers,
        );
    }

    item_mouse(
        &mut desktop,
        id,
        0,
        &directory.0.join("alpha"),
        MouseButton::Right,
        KeyModifiers::NONE,
    );
    fs::remove_file(directory.0.join("note.txt")).unwrap();
    files_mut(&mut desktop, id).refresh();
    settle(&mut desktop);
    context_action_mouse(&mut desktop, Command::Delete);
    assert!(desktop.dialog.is_none());
    assert!(desktop.notice.contains("selected item changed"));
    assert!(directory.0.join("alpha").is_dir());
}

#[test]
fn control_click_toggles_files_and_folders_in_both_panes_and_views() {
    for pane in 0..2 {
        for view in [FileView::Icons, FileView::Details] {
            let (directory, mut desktop, id) = fixture(0);
            files_mut(&mut desktop, id).panels[pane].set_view(view);

            for (name, modifiers) in [
                ("alpha", KeyModifiers::NONE),
                ("資料", KeyModifiers::CONTROL),
                ("note.txt", KeyModifiers::CONTROL),
            ] {
                item_mouse(
                    &mut desktop,
                    id,
                    pane,
                    &directory.0.join(name),
                    MouseButton::Left,
                    modifiers,
                );
            }

            assert_eq!(selected(&desktop, id, pane), ["alpha", "資料", "note.txt"]);
            assert_eq!(desktop.apps.len(), 1, "modified clicks cannot open items");

            let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
            terminal
                .draw(|frame| ui::render(frame, &mut desktop))
                .unwrap();

            for name in ["alpha", "資料", "note.txt"] {
                let tile = cell(&desktop, id, pane, &directory.0.join(name));
                assert_eq!(terminal.backend().buffer()[(tile.x, tile.y)].bg, SELECTION);
            }

            assert!(render(&mut desktop).contains("[3 selected]"));
            item_mouse(
                &mut desktop,
                id,
                pane,
                &directory.0.join("資料"),
                MouseButton::Left,
                KeyModifiers::CONTROL,
            );
            assert_eq!(selected(&desktop, id, pane), ["alpha", "note.txt"]);
            key(&mut desktop, KeyCode::Tab, KeyModifiers::NONE);
            assert_eq!(selected(&desktop, id, pane), ["alpha", "note.txt"]);
        }
    }
}

#[test]
fn shift_click_replaces_or_adds_ranges_and_never_includes_the_parent() {
    for view in [FileView::Icons, FileView::Details] {
        let (directory, mut desktop, id) = fixture(3);
        files_mut(&mut desktop, id).panels[0].set_view(view);

        for (name, modifiers) in [
            ("alpha", KeyModifiers::NONE),
            ("item_001.txt", KeyModifiers::SHIFT),
        ] {
            item_mouse(
                &mut desktop,
                id,
                0,
                &directory.0.join(name),
                MouseButton::Left,
                modifiers,
            );
        }

        assert_eq!(
            selected(&desktop, id, 0),
            ["alpha", "資料", "item_000.txt", "item_001.txt"]
        );
        item_mouse(
            &mut desktop,
            id,
            0,
            &directory.0.join("資料"),
            MouseButton::Left,
            KeyModifiers::SHIFT,
        );
        assert_eq!(selected(&desktop, id, 0), ["alpha", "資料"]);
        item_mouse(
            &mut desktop,
            id,
            0,
            &directory.0.join("note.txt"),
            MouseButton::Left,
            KeyModifiers::CONTROL,
        );
        item_mouse(
            &mut desktop,
            id,
            0,
            &directory.0.join("item_002.txt"),
            MouseButton::Left,
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        );
        assert_eq!(
            selected(&desktop, id, 0),
            ["alpha", "資料", "item_002.txt", "note.txt"]
        );
        key(&mut desktop, KeyCode::Home, KeyModifiers::SHIFT);
        assert_eq!(selected(&desktop, id, 0).len(), 6);
        assert!(files(&desktop, id).panels[0].selected().unwrap().parent);
        assert!(!files(&desktop, id).panels[0].is_selected(0));
    }
}

#[test]
fn keyboard_ranges_select_all_toggle_and_clear_use_the_same_selection() {
    for view in [FileView::Icons, FileView::Details] {
        let (_directory, mut desktop, id) = fixture(70);
        files_mut(&mut desktop, id).panels[0].set_view(view);
        key(&mut desktop, KeyCode::End, KeyModifiers::NONE);
        key(&mut desktop, KeyCode::Left, KeyModifiers::SHIFT);
        assert_eq!(files(&desktop, id).panels[0].selection_count(), 2);
        key(&mut desktop, KeyCode::PageUp, KeyModifiers::SHIFT);
        assert!(files(&desktop, id).panels[0].selection_count() > 2);
        key(&mut desktop, KeyCode::Home, KeyModifiers::SHIFT);
        assert_eq!(files(&desktop, id).panels[0].selection_count(), 73);
        key(&mut desktop, KeyCode::Right, KeyModifiers::NONE);
        assert_eq!(selected(&desktop, id, 0), ["alpha"]);
        key(&mut desktop, KeyCode::Right, KeyModifiers::CONTROL);
        assert_eq!(selected(&desktop, id, 0), ["alpha"]);
        key(&mut desktop, KeyCode::Char(' '), KeyModifiers::CONTROL);
        assert_eq!(selected(&desktop, id, 0), ["alpha", "資料"]);
        key(&mut desktop, KeyCode::Char(' '), KeyModifiers::CONTROL);
        assert_eq!(selected(&desktop, id, 0), ["alpha"]);
        key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
        assert!(selected(&desktop, id, 0).is_empty());
        key(
            &mut desktop,
            KeyCode::Char('A'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        );
        assert_eq!(files(&desktop, id).panels[0].selection_count(), 73);
        assert!(!files(&desktop, id).panels[0].selected().unwrap().parent);
        key(&mut desktop, KeyCode::PageDown, KeyModifiers::SHIFT);
        assert!(files(&desktop, id).panels[0].selection.offset() > 0);
        assert!(files(&desktop, id).panels[0].selection_count() > 1);
    }
}

#[test]
fn toggling_off_the_last_item_keeps_focus_but_gives_operations_no_targets() {
    for view in [FileView::Icons, FileView::Details] {
        let (directory, mut desktop, id) = fixture(0);
        files_mut(&mut desktop, id).panels[0].set_view(view);

        for modifiers in [KeyModifiers::NONE, KeyModifiers::CONTROL] {
            item_mouse(
                &mut desktop,
                id,
                0,
                &directory.0.join("note.txt"),
                MouseButton::Left,
                modifiers,
            );
        }

        assert!(selected(&desktop, id, 0).is_empty());
        assert_eq!(
            files(&desktop, id).panels[0].selected().unwrap().name,
            "note.txt"
        );

        for command in [Command::CopyFile, Command::MoveFile, Command::Delete] {
            desktop.command(command);
            assert!(desktop.dialog.is_none());
        }

        let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
        terminal
            .draw(|frame| ui::render(frame, &mut desktop))
            .unwrap();
        let tile = cell(&desktop, id, 0, &directory.0.join("note.txt"));
        assert_ne!(terminal.backend().buffer()[(tile.x, tile.y)].bg, SELECTION);
        assert_eq!(terminal.backend().buffer()[(tile.x, tile.y)].symbol(), "›");
        key(&mut desktop, KeyCode::F(2), KeyModifiers::NONE);
        settle(&mut desktop);
        assert!(selected(&desktop, id, 0).is_empty());
    }
}

#[test]
fn selections_follow_paths_through_refresh_filter_view_changes_and_navigation() {
    let (directory, mut desktop, id) = fixture(0);
    fs::write(directory.0.join(".secret"), "hidden").unwrap();
    desktop.command(Command::HiddenFiles);
    settle(&mut desktop);
    key(&mut desktop, KeyCode::Char('a'), KeyModifiers::CONTROL);
    assert_eq!(files(&desktop, id).panels[0].selection_count(), 4);
    fs::remove_dir(directory.0.join("資料")).unwrap();
    fs::write(directory.0.join("added.txt"), "new").unwrap();
    desktop.command(Command::Refresh);
    settle(&mut desktop);
    assert_eq!(selected(&desktop, id, 0), ["alpha", ".secret", "note.txt"]);
    desktop.command(Command::Details);
    assert_eq!(selected(&desktop, id, 0).len(), 3);
    desktop.command(Command::Icons);
    assert_eq!(selected(&desktop, id, 0).len(), 3);
    desktop.command(Command::HiddenFiles);
    settle(&mut desktop);
    assert_eq!(selected(&desktop, id, 0), ["alpha", "note.txt"]);
    files_mut(&mut desktop, id).navigate(0, directory.0.join("missing"));
    key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Char('a'), KeyModifiers::CONTROL);
    settle(&mut desktop);
    assert_eq!(selected(&desktop, id, 0), ["alpha", "note.txt"]);
    files_mut(&mut desktop, id).navigate(0, directory.0.join("alpha"));
    settle(&mut desktop);
    assert!(selected(&desktop, id, 0).is_empty());
    key(&mut desktop, KeyCode::Char('a'), KeyModifiers::CONTROL);
    assert!(
        selected(&desktop, id, 0).is_empty(),
        "parent is not a bulk target"
    );
}

#[test]
fn context_menu_preserves_a_group_and_selects_an_unselected_target() {
    for view in [FileView::Icons, FileView::Details] {
        let (directory, mut desktop, id) = fixture(2);
        files_mut(&mut desktop, id).panels[0].set_view(view);

        for (name, modifiers) in [
            ("item_000.txt", KeyModifiers::NONE),
            ("note.txt", KeyModifiers::CONTROL),
        ] {
            item_mouse(
                &mut desktop,
                id,
                0,
                &directory.0.join(name),
                MouseButton::Left,
                modifiers,
            );
        }

        item_mouse(
            &mut desktop,
            id,
            0,
            &directory.0.join("item_000.txt"),
            MouseButton::Right,
            KeyModifiers::NONE,
        );
        assert_eq!(selected(&desktop, id, 0), ["item_000.txt", "note.txt"]);
        assert!(
            desktop
                .context_menu
                .as_ref()
                .unwrap()
                .items
                .iter()
                .any(|(_, command)| *command == Command::CopyFile)
        );
        key(&mut desktop, KeyCode::Char('c'), KeyModifiers::NONE);
        let Some(Dialog::Confirm { message, .. }) = &desktop.dialog else {
            panic!("expected confirmation");
        };
        assert!(message.contains("2 selected items"));
        key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
        item_mouse(
            &mut desktop,
            id,
            0,
            &directory.0.join("alpha"),
            MouseButton::Right,
            KeyModifiers::NONE,
        );
        assert_eq!(selected(&desktop, id, 0), ["alpha"]);
        key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
        key(&mut desktop, KeyCode::Char('a'), KeyModifiers::CONTROL);
        key(&mut desktop, KeyCode::Menu, KeyModifiers::NONE);
        assert!(
            desktop
                .context_menu
                .as_ref()
                .unwrap()
                .items
                .iter()
                .any(|(_, command)| *command == Command::CopyFile)
        );
    }
}

#[test]
fn confirmed_copy_move_and_delete_apply_to_all_selected_items() {
    let (directory, mut desktop, id) = fixture(1);
    files_mut(&mut desktop, id).navigate(1, directory.0.join("alpha"));
    settle(&mut desktop);

    for (name, modifiers) in [
        ("item_000.txt", KeyModifiers::NONE),
        ("note.txt", KeyModifiers::CONTROL),
    ] {
        item_mouse(
            &mut desktop,
            id,
            0,
            &directory.0.join(name),
            MouseButton::Left,
            modifiers,
        );
    }

    key(&mut desktop, KeyCode::F(5), KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    assert!(
        !directory.0.join("alpha/note.txt").exists(),
        "Cancel is the default"
    );
    key(&mut desktop, KeyCode::F(5), KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Char('y'), KeyModifiers::NONE);
    settle(&mut desktop);

    for name in ["item_000.txt", "note.txt"] {
        assert_eq!(
            fs::read(directory.0.join(name)).unwrap(),
            fs::read(directory.0.join("alpha").join(name)).unwrap()
        );
    }

    assert_eq!(files(&desktop, id).panels[0].selection_count(), 2);
    files_mut(&mut desktop, id).navigate(1, directory.0.join("資料"));
    settle(&mut desktop);
    key(&mut desktop, KeyCode::F(6), KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Char('y'), KeyModifiers::NONE);
    settle(&mut desktop);
    assert_eq!(files(&desktop, id).panels[0].selection_count(), 0);

    for name in ["item_000.txt", "note.txt"] {
        assert!(!directory.0.join(name).exists());
        assert!(directory.0.join("資料").join(name).exists());
    }

    key(&mut desktop, KeyCode::Tab, KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Char('a'), KeyModifiers::CONTROL);
    key(&mut desktop, KeyCode::F(8), KeyModifiers::NONE);
    let Some(Dialog::Confirm { message, .. }) = &desktop.dialog else {
        panic!("expected confirmation");
    };
    assert!(message.contains("2 selected items"));
    key(&mut desktop, KeyCode::Char('y'), KeyModifiers::NONE);
    settle(&mut desktop);
    assert_eq!(fs::read_dir(directory.0.join("資料")).unwrap().count(), 0);

    key(&mut desktop, KeyCode::Tab, KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Char('a'), KeyModifiers::CONTROL);
    fs::remove_file(directory.0.join("alpha/item_000.txt")).unwrap();
    fs::remove_file(directory.0.join("alpha/note.txt")).unwrap();
    key(&mut desktop, KeyCode::F(8), KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Char('y'), KeyModifiers::NONE);
    settle(&mut desktop);
    assert_eq!(
        fs::read_dir(&directory.0).unwrap().count(),
        0,
        "empty folders can be deleted together"
    );
}

#[test]
fn manual_scrolling_and_compact_rendering_preserve_multiple_selection() {
    for view in [FileView::Icons, FileView::Details] {
        let (directory, mut desktop, id) = fixture(80);
        files_mut(&mut desktop, id).panels[0].set_view(view);
        item_mouse(
            &mut desktop,
            id,
            0,
            &directory.0.join("alpha"),
            MouseButton::Left,
            KeyModifiers::NONE,
        );
        item_mouse(
            &mut desktop,
            id,
            0,
            &directory.0.join("資料"),
            MouseButton::Left,
            KeyModifiers::CONTROL,
        );
        let tile = cell(&desktop, id, 0, &directory.0.join("alpha"));

        for _ in 0..20 {
            desktop.event(Event::Mouse(MouseEvent {
                kind: MouseEventKind::ScrollDown,
                column: tile.x,
                row: tile.y,
                modifiers: KeyModifiers::NONE,
            }));
        }

        assert!(files(&desktop, id).panels[0].selection.offset() > 0);
        assert_eq!(selected(&desktop, id, 0), ["alpha", "資料"]);
        key(&mut desktop, KeyCode::F(2), KeyModifiers::NONE);
        settle(&mut desktop);
        render(&mut desktop);
        assert!(files(&desktop, id).panels[0].selection.offset() > 0);
        assert_eq!(selected(&desktop, id, 0), ["alpha", "資料"]);
        key(&mut desktop, KeyCode::Up, KeyModifiers::SHIFT);
        render(&mut desktop);
        let panel = &files(&desktop, id).panels[0];
        assert!(panel.selection.offset() <= panel.selection.selected().unwrap());
        key(&mut desktop, KeyCode::Char('a'), KeyModifiers::CONTROL);

        for (width, height) in [(40, 14), (18, 8), (5, 4)] {
            desktop.event(Event::Resize(width, height));
            render(&mut desktop);
            assert_eq!(files(&desktop, id).panels[0].selection_count(), 83);
        }
    }
}

#[cfg(unix)]
#[test]
fn selected_paths_remain_distinct_when_names_have_the_same_lossy_display() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};

    let (directory, mut desktop, id) = fixture(0);
    let paths = [
        directory.0.join(OsString::from_vec(vec![b'f', 0xfe])),
        directory.0.join(OsString::from_vec(vec![b'f', 0xff])),
    ];

    for path in &paths {
        fs::write(path, "raw name").unwrap();
    }

    files_mut(&mut desktop, id).refresh();
    settle(&mut desktop);

    for path in &paths {
        item_mouse(
            &mut desktop,
            id,
            0,
            path,
            MouseButton::Left,
            KeyModifiers::CONTROL,
        );
    }

    assert_eq!(files(&desktop, id).panels[0].selection_count(), 2);
    files_mut(&mut desktop, id).refresh();
    settle(&mut desktop);
    let selected: Vec<_> = files(&desktop, id).panels[0]
        .selected_entries()
        .map(|entry| entry.path.clone())
        .collect();
    assert_eq!(selected, paths);
    fs::remove_file(&paths[0]).unwrap();
    files_mut(&mut desktop, id).refresh();
    settle(&mut desktop);
    assert_eq!(files(&desktop, id).panels[0].selection_count(), 1);
    assert_eq!(
        files(&desktop, id).panels[0]
            .selected_entries()
            .next()
            .unwrap()
            .path,
        paths[1]
    );
}
