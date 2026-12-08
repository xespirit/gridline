use super::selection::{confirm_mouse, context_action_mouse, item_mouse, selected};
use super::*;
use gridline::desktop::{Command, FileContextTarget, PointerShape};

fn mouse(desktop: &mut Desktop, kind: MouseEventKind, point: Position, modifiers: KeyModifiers) {
    desktop.event(Event::Mouse(MouseEvent {
        kind,
        column: point.x,
        row: point.y,
        modifiers,
    }));
}

fn pane_header(desktop: &Desktop, id: AppId, pane: usize) -> Position {
    let area = ui::file_panels(content(desktop, id))[pane];

    Position::new(area.x + 1, area.y)
}

fn start_drag(
    desktop: &mut Desktop,
    id: AppId,
    pane: usize,
    path: &Path,
    target: Position,
    modifiers: KeyModifiers,
) {
    let source = cell(desktop, id, pane, path);
    mouse(
        desktop,
        MouseEventKind::Down(MouseButton::Left),
        Position::new(source.x + 1, source.y),
        modifiers,
    );
    mouse(
        desktop,
        MouseEventKind::Drag(MouseButton::Left),
        target,
        modifiers,
    );
}

#[test]
fn dragging_a_selected_group_copies_or_moves_it_between_panes_in_both_views() {
    for view in [FileView::Icons, FileView::Details] {
        for pane in 0..2 {
            for moving in [false, true] {
                let (source, mut desktop, id) = fixture(0);
                let destination = TempDirectory::new();
                fs::create_dir(source.0.join("alpha/nested")).unwrap();
                fs::write(source.0.join("alpha/nested/inside.txt"), "nested").unwrap();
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

                let target = pane_header(&desktop, id, 1 - pane);
                let modifiers = if moving {
                    KeyModifiers::SHIFT
                } else {
                    KeyModifiers::CONTROL
                };
                start_drag(
                    &mut desktop,
                    id,
                    pane,
                    &source.0.join("note.txt"),
                    target,
                    modifiers,
                );
                assert_eq!(selected(&desktop, id, pane), ["alpha", "note.txt"]);
                assert_eq!(desktop.pointer_shape(), PointerShape::Move);
                let highlight = desktop.file_drag_highlight(id).unwrap();
                let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
                terminal
                    .draw(|frame| ui::render(frame, &mut desktop))
                    .unwrap();
                assert_eq!(
                    terminal.backend().buffer()[(highlight.x, highlight.y)].bg,
                    gridline::theme::TITLE_ACTIVE
                );
                mouse(
                    &mut desktop,
                    MouseEventKind::Up(MouseButton::Left),
                    target,
                    modifiers,
                );
                assert!(desktop.context_menu.is_none());
                assert!(desktop.dialog.is_some());
                confirm_mouse(&mut desktop, true);
                settle(&mut desktop);
                assert_eq!(
                    fs::read_to_string(destination.0.join("alpha/nested/inside.txt")).unwrap(),
                    "nested"
                );
                assert!(destination.0.join("note.txt").exists());
                assert_eq!(source.0.join("note.txt").exists(), !moving);
                assert_eq!(source.0.join("alpha").exists(), !moving);
            }
        }
    }
}

#[test]
fn an_unmodified_drop_offers_copy_move_and_mouse_cancel_and_can_target_a_folder() {
    for view in [FileView::Icons, FileView::Details] {
        for command in [Command::CopyFile, Command::MoveFile, Command::CancelDrop] {
            let (directory, mut desktop, id) = fixture(0);
            files_mut(&mut desktop, id).panels[0].set_view(view);
            let target = cell(&desktop, id, 1, &directory.0.join("alpha"));
            let point = Position::new(target.x + 1, target.y);
            start_drag(
                &mut desktop,
                id,
                0,
                &directory.0.join("note.txt"),
                point,
                KeyModifiers::NONE,
            );
            mouse(
                &mut desktop,
                MouseEventKind::Up(MouseButton::Left),
                point,
                KeyModifiers::NONE,
            );
            let context = desktop.context_menu.as_ref().unwrap();
            assert!(
                matches!(&context.target, FileContextTarget::Drop(path) if path == &directory.0.join("alpha"))
            );
            assert!(render(&mut desktop).contains("Drop 1 item"));
            context_action_mouse(&mut desktop, command);

            if command == Command::CancelDrop {
                assert!(desktop.dialog.is_none());
                assert!(!directory.0.join("alpha/note.txt").exists());
            } else {
                confirm_mouse(&mut desktop, true);
                settle(&mut desktop);
                assert!(directory.0.join("alpha/note.txt").exists());
            }

            assert_eq!(
                directory.0.join("note.txt").exists(),
                command != Command::MoveFile
            );
        }
    }
}

#[test]
fn files_can_be_dropped_into_a_folder_or_onto_the_parent_in_the_same_pane() {
    for view in [FileView::Icons, FileView::Details] {
        let (directory, mut desktop, id) = fixture(0);
        files_mut(&mut desktop, id).panels[0].set_view(view);
        let target = cell(&desktop, id, 0, &directory.0.join("alpha"));
        let point = Position::new(target.x + 1, target.y);
        start_drag(
            &mut desktop,
            id,
            0,
            &directory.0.join("note.txt"),
            point,
            KeyModifiers::CONTROL,
        );
        mouse(
            &mut desktop,
            MouseEventKind::Up(MouseButton::Left),
            point,
            KeyModifiers::CONTROL,
        );
        confirm_mouse(&mut desktop, true);
        settle(&mut desktop);
        files_mut(&mut desktop, id).navigate(0, directory.0.join("alpha"));
        settle(&mut desktop);
        let target = cell(&desktop, id, 0, &directory.0);
        let point = Position::new(target.x + 1, target.y);
        start_drag(
            &mut desktop,
            id,
            0,
            &directory.0.join("alpha/note.txt"),
            point,
            KeyModifiers::CONTROL,
        );
        mouse(
            &mut desktop,
            MouseEventKind::Up(MouseButton::Left),
            point,
            KeyModifiers::CONTROL,
        );
        confirm_mouse(&mut desktop, false);
        assert!(directory.0.join("alpha/note.txt").exists());
        assert_eq!(
            fs::read_to_string(directory.0.join("note.txt")).unwrap(),
            "hello from the native editor"
        );
    }
}

#[test]
fn same_directory_copy_duplicates_and_move_is_a_no_op_for_menus_and_drops() {
    for view in [FileView::Icons, FileView::Details] {
        let (directory, mut desktop, id) = fixture(0);
        files_mut(&mut desktop, id).panels[0].set_view(view);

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
            &directory.0.join("note.txt"),
            MouseButton::Right,
            KeyModifiers::NONE,
        );
        context_action_mouse(&mut desktop, Command::MoveFile);
        assert!(desktop.dialog.is_none());
        assert!(desktop.notice.contains("already in this directory"));
        item_mouse(
            &mut desktop,
            id,
            0,
            &directory.0.join("note.txt"),
            MouseButton::Right,
            KeyModifiers::NONE,
        );
        context_action_mouse(&mut desktop, Command::CopyFile);
        let Some(Dialog::Confirm { message, .. }) = &desktop.dialog else {
            panic!("expected duplication confirmation");
        };
        assert!(message.contains("unique names"));
        confirm_mouse(&mut desktop, true);
        settle(&mut desktop);
        assert!(directory.0.join("alpha (copy)").is_dir());
        assert!(directory.0.join("note (copy).txt").exists());
        let target = pane_header(&desktop, id, 1);
        start_drag(
            &mut desktop,
            id,
            0,
            &directory.0.join("note.txt"),
            target,
            KeyModifiers::SHIFT,
        );
        mouse(
            &mut desktop,
            MouseEventKind::Up(MouseButton::Left),
            target,
            KeyModifiers::SHIFT,
        );
        assert!(desktop.dialog.is_none());
        assert!(desktop.notice.contains("already in this directory"));
        start_drag(
            &mut desktop,
            id,
            0,
            &directory.0.join("note.txt"),
            target,
            KeyModifiers::CONTROL,
        );
        mouse(
            &mut desktop,
            MouseEventKind::Up(MouseButton::Left),
            target,
            KeyModifiers::CONTROL,
        );
        confirm_mouse(&mut desktop, true);
        settle(&mut desktop);
        assert!(directory.0.join("alpha (copy 2)").is_dir());
        assert!(directory.0.join("note (copy 2).txt").exists());
        assert!(directory.0.join("note.txt").exists());
    }
}

#[test]
fn escape_invalid_targets_and_state_changes_cancel_a_drag_without_changing_files() {
    for cancel in [
        "escape", "resize", "refresh", "view", "focus", "dialog", "outside", "self",
    ] {
        let (directory, mut desktop, id) = fixture(0);
        let point = if cancel == "self" {
            let tile = cell(&desktop, id, 1, &directory.0.join("alpha"));
            Position::new(tile.x + 1, tile.y)
        } else {
            pane_header(&desktop, id, 1)
        };
        start_drag(
            &mut desktop,
            id,
            0,
            &directory.0.join("alpha"),
            point,
            KeyModifiers::SHIFT,
        );

        match cancel {
            "escape" => key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE),
            "resize" => desktop.resize(Rect::new(0, 0, 140, 40)),
            "refresh" => {
                files_mut(&mut desktop, id).refresh();
                settle(&mut desktop);
            }
            "view" => files_mut(&mut desktop, id).panels[0].set_view(FileView::Details),
            "focus" => desktop.command(Command::Editor),
            "dialog" => desktop.dialog = Some(Dialog::Help),
            _ => {}
        }

        let release = if cancel == "outside" {
            Position::new(0, 0)
        } else {
            point
        };
        mouse(
            &mut desktop,
            MouseEventKind::Up(MouseButton::Left),
            release,
            KeyModifiers::SHIFT,
        );
        assert!(desktop.file_drag_highlight(id).is_none());
        assert!(!matches!(desktop.dialog, Some(Dialog::Confirm { .. })));
        assert!(desktop.context_menu.is_none());
        assert!(directory.0.join("alpha").is_dir());
        assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 3);
    }
}

#[test]
fn tiny_motion_is_a_click_and_dragging_cannot_complete_a_double_click() {
    let (directory, mut desktop, id) = fixture(0);
    let path = directory.0.join("note.txt");
    let tile = cell(&desktop, id, 0, &path);
    let point = Position::new(tile.x + 1, tile.y);
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        point,
        KeyModifiers::NONE,
    );
    mouse(
        &mut desktop,
        MouseEventKind::Drag(MouseButton::Left),
        Position::new(point.x + 1, point.y),
        KeyModifiers::NONE,
    );
    assert!(desktop.file_drag_highlight(id).is_none());
    mouse(
        &mut desktop,
        MouseEventKind::Up(MouseButton::Left),
        point,
        KeyModifiers::NONE,
    );
    let target = pane_header(&desktop, id, 1);
    start_drag(&mut desktop, id, 0, &path, target, KeyModifiers::NONE);
    mouse(
        &mut desktop,
        MouseEventKind::Up(MouseButton::Left),
        target,
        KeyModifiers::NONE,
    );
    context_action_mouse(&mut desktop, Command::CancelDrop);
    assert_eq!(desktop.apps.len(), 1);
    item_mouse(
        &mut desktop,
        id,
        0,
        &path,
        MouseButton::Left,
        KeyModifiers::NONE,
    );
    assert_eq!(desktop.apps.len(), 1);
}

#[test]
fn real_host_mouse_modifiers_copy_in_place_and_move_into_a_folder_then_resize_and_exit() {
    use gridline::terminal::TerminalSession;
    use portable_pty::CommandBuilder;

    let (directory, mut desktop, id) = fixture(0);
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_gridline"));
    command.env("SHELL", "/bin/sh");
    let mut host = TerminalSession::command(&directory.0, command).unwrap();
    host.resize(50, 200).unwrap();
    launch::commander(&mut host);
    wait_until(|| {
        host.poll().unwrap();

        host.parser.screen().contents().matches("note.txt").count() >= 2
    });

    let source = cell(&desktop, id, 0, &directory.0.join("note.txt"));
    let target = pane_header(&desktop, id, 1);

    for (kind, point, modifiers) in [
        (
            MouseEventKind::Down(MouseButton::Left),
            Position::new(source.x + 1, source.y),
            KeyModifiers::NONE,
        ),
        (
            MouseEventKind::Drag(MouseButton::Left),
            target,
            KeyModifiers::CONTROL,
        ),
        (
            MouseEventKind::Up(MouseButton::Left),
            target,
            KeyModifiers::CONTROL,
        ),
    ] {
        host.mouse(
            MouseEvent {
                kind,
                column: point.x,
                row: point.y,
                modifiers,
            },
            point.x,
            point.y,
        )
        .unwrap();
    }

    wait_until(|| {
        host.poll().unwrap();

        host.parser.screen().contents().contains("Duplicate")
    });
    host.write(b"y").unwrap();
    wait_until(|| {
        host.poll().unwrap();

        directory.0.join("note (copy).txt").exists()
            && host.parser.screen().contents().contains("note (copy).txt")
    });
    files_mut(&mut desktop, id).refresh();
    settle(&mut desktop);
    let source = cell(&desktop, id, 1, &directory.0.join("note (copy).txt"));
    wait_until(|| {
        host.poll().unwrap();
        let row: String = (source.x..source.right())
            .filter_map(|x| host.parser.screen().cell(source.y, x))
            .map(|cell| cell.contents())
            .collect();

        row.contains("note (copy)")
    });

    let target = cell(&desktop, id, 0, &directory.0.join("alpha"));
    let point = Position::new(target.x + 1, target.y);

    for (kind, point, modifiers) in [
        (
            MouseEventKind::Down(MouseButton::Left),
            Position::new(source.x + 1, source.y),
            KeyModifiers::NONE,
        ),
        (
            MouseEventKind::Drag(MouseButton::Left),
            point,
            KeyModifiers::SHIFT,
        ),
        (
            MouseEventKind::Up(MouseButton::Left),
            point,
            KeyModifiers::SHIFT,
        ),
    ] {
        host.mouse(
            MouseEvent {
                kind,
                column: point.x,
                row: point.y,
                modifiers,
            },
            point.x,
            point.y,
        )
        .unwrap();
    }

    wait_until(|| {
        host.poll().unwrap();

        host.parser.screen().contents().contains("Move")
            && host.parser.screen().contents().contains("Confirm action")
    });
    host.write(b"y").unwrap();
    wait_until(|| {
        host.poll().unwrap();

        directory.0.join("alpha/note (copy).txt").exists()
            && !directory.0.join("note (copy).txt").exists()
            && host.parser.screen().contents().contains("Moved ")
    });
    assert!(directory.0.join("note.txt").exists());
    host.resize(40, 140).unwrap();
    host.write(b"\x07qy").unwrap();
    wait_until(|| {
        host.poll().unwrap();

        host.exited && !host.parser.screen().alternate_screen()
    });
    assert!(host.status.contains("exited 0"));
}
