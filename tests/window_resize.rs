#[path = "support/commander.rs"]
mod commander;
mod support;

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use gridline::{
    desktop::{App, Command, Desktop, WindowId},
    geometry::Layout,
    ui,
};
use ratatui::{Terminal, backend::TestBackend, layout::Rect};

use support::{TempDirectory, wait_until};

fn fixture() -> (TempDirectory, Desktop) {
    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(directory.0.clone(), false, Rect::new(0, 0, 160, 60));
    desktop.command(Command::Editor);
    desktop.command(Command::Editor);

    wait_until(|| {
        desktop.poll();

        desktop.apps.values().all(|app| !matches!(app, App::Files(files) if files.panels.iter().any(|panel| panel.loading)))
    });

    (directory, desktop)
}

fn key(desktop: &mut Desktop, code: KeyCode, modifiers: KeyModifiers) {
    desktop.event(Event::Key(KeyEvent::new(code, modifiers)));
}

fn mouse(desktop: &mut Desktop, kind: MouseEventKind, column: u16, row: u16) {
    modified_mouse(desktop, kind, column, row, KeyModifiers::NONE);
}

fn modified_mouse(
    desktop: &mut Desktop,
    kind: MouseEventKind,
    column: u16,
    row: u16,
    modifiers: KeyModifiers,
) {
    desktop.event(Event::Mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers,
    }));
}

fn drag(desktop: &mut Desktop, from: (u16, u16), to: (u16, u16)) {
    modified_drag(desktop, from, to, KeyModifiers::NONE);
}

fn modified_drag(desktop: &mut Desktop, from: (u16, u16), to: (u16, u16), modifiers: KeyModifiers) {
    modified_mouse(
        desktop,
        MouseEventKind::Down(MouseButton::Left),
        from.0,
        from.1,
        modifiers,
    );
    modified_mouse(desktop, MouseEventKind::Moved, from.0, from.1, modifiers);
    modified_mouse(
        desktop,
        MouseEventKind::Drag(MouseButton::Left),
        to.0,
        to.1,
        modifiers,
    );
    mouse(desktop, MouseEventKind::Up(MouseButton::Left), to.0, to.1);
}

fn bounds(desktop: &Desktop, id: WindowId) -> Rect {
    desktop
        .windows
        .iter()
        .find(|window| window.id == id)
        .unwrap()
        .rect
}

#[test]
fn all_top_border_segments_move_windows_in_tiled_and_floating_layouts() {
    for layout in [Layout::Commander, Layout::Floating] {
        for spot in 0..4 {
            let (_directory, mut desktop) = fixture();
            let id = desktop.windows[0].id;
            desktop.command(Command::Arrange(layout));
            desktop.focus(id);

            let before = bounds(&desktop, id);
            let x = [
                before.x + 2,
                before.x + 12,
                before.x + before.width / 2,
                before.right() - 14,
            ][spot];

            assert!(
                ui::window_control_at(before, ratatui::layout::Position::new(x, before.y))
                    .is_none()
            );
            drag(&mut desktop, (x, before.y), (x + 5, before.y + 3));

            let expected_y = if layout == Layout::Floating {
                before.y + 3
            } else {
                before.y
            };

            assert_eq!(
                bounds(&desktop, id),
                Rect::new(before.x + 5, expected_y, before.width, before.height)
            );
            assert_eq!(desktop.layout, Layout::Floating);
            assert_eq!(desktop.focused, Some(id));
            assert_eq!(desktop.windows.len(), 3);
        }
    }
}

#[test]
fn alt_drag_moves_from_app_content_and_controls_without_activating_them() {
    for target in 0..5 {
        let (directory, mut desktop) = fixture();
        let files = desktop.windows[0].id;
        let editor = desktop.windows[1].id;
        let id = if target == 4 { editor } else { files };
        desktop.command(Command::Arrange(Layout::Floating));
        desktop.focus(id);

        if target == 4 {
            desktop.event(Event::Paste("line one\nline two\nline three".into()));
        }

        let editor_cursor = desktop.apps.values().find_map(|app| match app {
            App::Editor(editor) if !editor.contents().is_empty() => Some(editor.text.cursor()),
            _ => None,
        });

        let before = bounds(&desktop, id);
        let content = gridline::geometry::content(before);
        let panel = ui::file_panels(content)[0];
        let from = match target {
            0 => (content.x + 4, content.y),
            1 => (panel.x + 5, panel.y),
            2 => (panel.x + 5, ui::file_entries(panel).y + 1),
            3 => (before.right() - 3, before.y),
            _ => (content.x + 3, content.y + 1),
        };

        let modifiers = if target == 3 {
            KeyModifiers::ALT | KeyModifiers::SHIFT
        } else {
            KeyModifiers::ALT
        };

        modified_mouse(
            &mut desktop,
            MouseEventKind::Down(MouseButton::Left),
            from.0,
            from.1,
            modifiers,
        );
        // The gesture stays captured even if Alt is released before mouse-up.
        mouse(
            &mut desktop,
            MouseEventKind::Drag(MouseButton::Left),
            from.0 + 5,
            from.1 + 3,
        );
        mouse(
            &mut desktop,
            MouseEventKind::Up(MouseButton::Left),
            from.0 + 5,
            from.1 + 3,
        );

        assert_eq!(
            bounds(&desktop, id),
            Rect::new(before.x + 5, before.y + 3, before.width, before.height)
        );
        assert_eq!(desktop.windows.len(), 3);
        assert_eq!(desktop.focused, Some(id));
        assert!(
            desktop.dialog.is_none() && desktop.menu.is_none() && desktop.context_menu.is_none()
        );

        for app in desktop.apps.values() {
            match app {
                App::Files(files) => {
                    assert_eq!(files.panels[0].path, directory.0);
                    assert!(files.panels[0].path_input.is_none());
                }

                App::Editor(editor) if target == 4 && !editor.contents().is_empty() => {
                    assert_eq!(editor.contents(), "line one\nline two\nline three");
                    assert_eq!(Some(editor.text.cursor()), editor_cursor);
                }

                _ => {}
            }
        }
    }
}

#[test]
fn modal_dialogs_and_keyboard_resize_capture_alt_drags_before_windows() {
    let (_directory, mut desktop) = fixture();
    desktop.command(Command::Arrange(Layout::Floating));

    let id = desktop.focused.unwrap();
    let before = bounds(&desktop, id);
    desktop.command(Command::Quit);

    let dialog = ui::dialog_rect(desktop.area, desktop.dialog.as_ref().unwrap());
    modified_drag(
        &mut desktop,
        (dialog.x + 3, dialog.y + 2),
        (dialog.x + 8, dialog.y + 4),
        KeyModifiers::ALT,
    );
    assert!(desktop.dialog.is_some());
    assert_eq!(bounds(&desktop, id), before);
    key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
    desktop.command(Command::Resize);
    modified_drag(
        &mut desktop,
        (before.x + 8, before.y + 5),
        (before.x + 12, before.y + 8),
        KeyModifiers::ALT,
    );
    assert!(desktop.is_resizing());
    assert_eq!(bounds(&desktop, id), before);
    key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
}

#[test]
fn move_shortcuts_are_visible_in_the_status_bar_and_help() {
    let (_directory, mut desktop) = fixture();
    desktop.notice = "A long notice ".repeat(30);

    let mut terminal = Terminal::new(TestBackend::new(80, 40)).unwrap();
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let buffer = terminal.backend().buffer();
    let status: String = (0..80).map(|x| buffer[(x, 39)].symbol()).collect();
    assert!(status.contains("Alt+drag move"));

    let mut terminal = Terminal::new(TestBackend::new(160, 60)).unwrap();
    desktop.command(Command::Help);
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let text: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();

    assert!(text.contains("Alt+left-drag anywhere"));
    assert!(text.contains("Shift+top"));
    assert!(text.contains("Menu letters ignore case"));
}

#[test]
fn tiled_column_resize_updates_all_neighbors_and_survives_layout_and_host_resize() {
    let (_directory, mut desktop) = fixture();
    let files = desktop.windows[0].id;
    drag(&mut desktop, (95, 10), (107, 10));

    assert_eq!(desktop.layout, Layout::Commander);
    assert_eq!(bounds(&desktop, files), Rect::new(0, 3, 108, 55));

    for window in desktop.windows.iter().filter(|window| window.id != files) {
        assert_eq!((window.rect.x, window.rect.width), (108, 52));
    }

    desktop.command(Command::Arrange(Layout::Grid));
    desktop.command(Command::Arrange(Layout::Commander));
    assert_eq!(bounds(&desktop, files).width, 108);
    desktop.resize(Rect::new(0, 0, 240, 90));
    assert_eq!(bounds(&desktop, files).width, 162);
    desktop.resize(Rect::new(0, 0, 60, 15));
    assert_eq!(desktop.visible().len(), 1);
    assert_eq!(bounds(&desktop, desktop.focused.unwrap()).width, 60);
    desktop.resize(Rect::new(0, 0, 160, 60));
    assert_eq!(bounds(&desktop, files).width, 108);
}

#[test]
fn tiled_row_resize_keeps_the_file_manager_and_other_edges_fixed() {
    let (_directory, mut desktop) = fixture();
    let files = desktop.windows[0].id;
    let top = desktop.windows[1].id;
    let bottom = desktop.windows[2].id;
    let file_bounds = bounds(&desktop, files);
    let top_before = bounds(&desktop, top);
    let bottom_before = bounds(&desktop, bottom);
    let edge = top_before.bottom() - 1;
    drag(&mut desktop, (120, edge), (120, edge + 5));

    assert_eq!(desktop.layout, Layout::Commander);
    assert_eq!(bounds(&desktop, files), file_bounds);
    assert_eq!(
        bounds(&desktop, top),
        Rect::new(
            top_before.x,
            top_before.y,
            top_before.width,
            top_before.height + 5
        )
    );
    assert_eq!(
        bounds(&desktop, bottom),
        Rect::new(
            bottom_before.x,
            bottom_before.y + 5,
            bottom_before.width,
            bottom_before.height - 5
        )
    );

    drag(&mut desktop, (95, 10), (65535, 10));
    assert_eq!(bounds(&desktop, top).width, 24);
    assert_eq!(bounds(&desktop, bottom).width, 24);
}

#[test]
fn dividers_are_resizable_in_editing_grid_and_dashboard_presets() {
    for layout in [Layout::Editing, Layout::Grid] {
        let (_directory, mut desktop) = fixture();
        desktop.command(Command::Arrange(layout));

        let id = desktop.windows[0].id;
        let before = bounds(&desktop, id);
        drag(
            &mut desktop,
            (before.right() - 1, 10),
            (before.right() + 9, 10),
        );

        assert_eq!(desktop.layout, layout);
        assert_eq!(bounds(&desktop, id).width, before.width + 10);
    }

    let (_directory, mut desktop) = fixture();
    desktop.command(Command::Arrange(Layout::Dashboard));

    let id = desktop.focused.unwrap();
    let before = bounds(&desktop, id);
    drag(
        &mut desktop,
        (20, before.bottom() - 1),
        (20, before.bottom() + 4),
    );

    assert_eq!(desktop.layout, Layout::Dashboard);
    assert_eq!(bounds(&desktop, id).height, before.height + 5);
}

#[test]
fn floating_left_corners_and_wide_corner_targets_move_the_correct_edges() {
    let (_directory, mut desktop) = fixture();
    let files = desktop.windows[0].id;
    desktop.command(Command::Arrange(Layout::Floating));
    desktop.focus(files);

    let before = bounds(&desktop, files);
    drag(
        &mut desktop,
        (before.x, before.y + 5),
        (before.x + 5, before.y + 5),
    );

    let left = bounds(&desktop, files);

    assert_eq!(left.x, before.x + 5);
    assert_eq!(left.right(), before.right());
    drag(&mut desktop, (left.x, left.y), (left.x + 4, left.y + 3));

    let corner = bounds(&desktop, files);
    assert_eq!(corner.right(), before.right());
    assert_eq!(corner.bottom(), before.bottom());
    assert_eq!(corner.y, left.y + 3);

    drag(
        &mut desktop,
        (corner.right() - 2, corner.bottom() - 1),
        (corner.right() + 6, corner.bottom() + 3),
    );

    let enlarged = bounds(&desktop, files);
    assert_eq!(
        (enlarged.width, enlarged.height),
        (corner.width + 8, corner.height + 4)
    );
    drag(&mut desktop, (enlarged.x, enlarged.y), (65535, 65535));

    let minimum = bounds(&desktop, files);
    assert_eq!((minimum.width, minimum.height), (24, 8));
}

#[test]
fn pointer_resizes_every_floating_edge_and_corner_without_moving_the_opposite_edges() {
    for (left, right, top, bottom) in [
        (true, false, false, false),
        (false, true, false, false),
        (false, false, true, false),
        (false, false, false, true),
        (true, false, true, false),
        (false, true, true, false),
        (true, false, false, true),
        (false, true, false, true),
    ] {
        let (_directory, mut desktop) = fixture();
        let id = desktop.windows[0].id;
        desktop.command(Command::Arrange(Layout::Floating));
        desktop.focus(id);

        let before = bounds(&desktop, id);
        let x = if left {
            before.x
        } else if right {
            before.right() - 1
        } else {
            before.x + before.width / 2
        };

        let y = if top {
            before.y
        } else if bottom {
            before.bottom() - 1
        } else {
            before.y + before.height / 2
        };

        let dx = if right { -4 } else { 4 };
        let dy = if bottom { -3 } else { 3 };
        let modifiers = if top && !left && !right {
            KeyModifiers::SHIFT
        } else {
            KeyModifiers::NONE
        };

        modified_drag(
            &mut desktop,
            (x, y),
            (
                x.checked_add_signed(dx).unwrap(),
                y.checked_add_signed(dy).unwrap(),
            ),
            modifiers,
        );

        let expected = Rect::new(
            before.x + if left { 4 } else { 0 },
            before.y + if top { 3 } else { 0 },
            before.width - if left || right { 4 } else { 0 },
            before.height - if top || bottom { 3 } else { 0 },
        );

        assert_eq!(bounds(&desktop, id), expected, "drag from ({x}, {y})");
        assert_eq!(desktop.windows.len(), 3);
        assert!(
            desktop
                .windows
                .iter()
                .all(|window| !window.minimized && !window.maximized)
        );
    }
}

#[test]
fn shift_top_drag_resizes_the_tiled_divider_and_plain_top_drag_moves_the_window() {
    let (_directory, mut desktop) = fixture();
    let upper = desktop.windows[1].id;
    let lower = desktop.windows[2].id;
    let before = bounds(&desktop, lower);
    let x = before.x + before.width / 2;
    modified_drag(
        &mut desktop,
        (x, before.y),
        (x, before.y + 4),
        KeyModifiers::SHIFT,
    );

    let resized = bounds(&desktop, lower);
    assert_eq!(desktop.layout, Layout::Commander);
    assert_eq!(resized.y, before.y + 4);
    assert_eq!(resized.bottom(), before.bottom());
    assert_eq!(bounds(&desktop, upper).bottom(), resized.y);

    let title_x = resized.x + 3;
    drag(
        &mut desktop,
        (title_x, resized.y),
        (title_x - 3, resized.y - 2),
    );

    assert_eq!(desktop.layout, Layout::Floating);
    assert_eq!(
        bounds(&desktop, lower),
        Rect::new(resized.x - 3, resized.y - 2, resized.width, resized.height)
    );
}

#[test]
fn keyboard_resize_captures_input_and_escape_restores_the_complete_presentation() {
    let (_directory, mut desktop) = fixture();
    let editor = desktop.windows[1].id;
    desktop.focus(editor);

    let original: Vec<_> = desktop
        .windows
        .iter()
        .map(|window| (window.id, window.rect, window.floating, window.maximized))
        .collect();

    key(&mut desktop, KeyCode::Char('g'), KeyModifiers::CONTROL);
    key(&mut desktop, KeyCode::Char('R'), KeyModifiers::SHIFT);

    assert!(desktop.is_resizing());
    assert_eq!(desktop.layout, Layout::Floating);
    key(&mut desktop, KeyCode::Right, KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Down, KeyModifiers::SHIFT);
    key(&mut desktop, KeyCode::Char('x'), KeyModifiers::NONE);
    desktop.event(Event::Paste("must not reach the editor".into()));

    let rect = bounds(&desktop, editor);
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        rect.right() - 3,
        rect.y,
    );
    assert_eq!(desktop.windows.len(), 3);

    let App::Editor(app) = &desktop.apps[&desktop.focused_app().unwrap()] else {
        panic!();
    };

    assert_eq!(app.contents(), "");

    let mut terminal = Terminal::new(TestBackend::new(160, 60)).unwrap();
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let screen: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();

    assert!(screen.contains("RESIZE"));
    assert!(screen.contains("Esc cancels"));
    key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);

    let restored: Vec<_> = desktop
        .windows
        .iter()
        .map(|window| (window.id, window.rect, window.floating, window.maximized))
        .collect();

    assert!(!desktop.is_resizing());
    assert_eq!(desktop.layout, Layout::Commander);
    assert_eq!(restored, original);
}

#[test]
fn keyboard_arrows_commit_sizes_and_cancel_restores_maximized_state() {
    let (_directory, mut desktop) = fixture();
    desktop.command(Command::Arrange(Layout::Floating));

    let id = desktop.focused.unwrap();
    let before = bounds(&desktop, id);
    desktop.menu = Some((3, 0));
    key(&mut desktop, KeyCode::Char('S'), KeyModifiers::SHIFT);
    assert!(desktop.is_resizing());

    for (code, modifiers) in [
        (KeyCode::Right, KeyModifiers::NONE),
        (KeyCode::Right, KeyModifiers::SHIFT),
        (KeyCode::Left, KeyModifiers::NONE),
        (KeyCode::Down, KeyModifiers::NONE),
        (KeyCode::Down, KeyModifiers::SHIFT),
        (KeyCode::Up, KeyModifiers::NONE),
    ] {
        key(&mut desktop, code, modifiers);
    }

    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    assert!(!desktop.is_resizing());

    let after = bounds(&desktop, id);
    assert_eq!(
        (after.width, after.height),
        (before.width + 5, before.height + 5)
    );
    desktop.command(Command::Maximize);

    let maximized = bounds(&desktop, id);
    desktop.command(Command::Resize);
    key(&mut desktop, KeyCode::Left, KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);

    let window = desktop
        .windows
        .iter()
        .find(|window| window.id == id)
        .unwrap();

    assert!(window.maximized);
    assert_eq!(window.rect, maximized);
    assert_eq!(window.floating, after);
}

#[test]
fn dragging_an_outside_border_floats_the_window_and_resize_without_focus_is_safe() {
    let (_directory, mut desktop) = fixture();
    let files = desktop.windows[0].id;
    let before = bounds(&desktop, files);
    drag(
        &mut desktop,
        (before.right() - 2, before.bottom() - 1),
        (before.right() - 12, before.bottom() - 6),
    );

    assert_eq!(desktop.layout, Layout::Floating);

    let after = bounds(&desktop, files);
    assert_eq!(
        (after.width, after.height),
        (before.width - 10, before.height - 5)
    );

    while !desktop.windows.is_empty() {
        desktop.command(Command::Close);
    }

    desktop.command(Command::Resize);
    assert!(!desktop.is_resizing());
}

#[test]
fn minimized_windows_and_interrupted_pointer_drags_do_not_lose_saved_dividers() {
    let (_directory, mut desktop) = fixture();
    let files = desktop.windows[0].id;
    drag(&mut desktop, (95, 10), (105, 10));
    desktop.command(Command::Minimize);
    desktop.command(Command::Restore);
    assert_eq!(bounds(&desktop, files).width, 106);

    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        105,
        10,
    );
    desktop.resize(Rect::new(0, 0, 180, 60));
    desktop.resize(Rect::new(0, 0, 160, 60));
    mouse(
        &mut desktop,
        MouseEventKind::Drag(MouseButton::Left),
        115,
        10,
    );
    assert_eq!(bounds(&desktop, files).width, 106);
}

#[test]
fn frame_size_updates_geometry_and_duplicate_resize_events_keep_drags_active() {
    let (_directory, mut desktop) = fixture();
    let files = desktop.windows[0].id;
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    assert_eq!(desktop.area, Rect::new(0, 0, 120, 40));
    assert_eq!(bounds(&desktop, files).width, 72);
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        71,
        10,
    );
    desktop.event(Event::Resize(120, 40));
    mouse(
        &mut desktop,
        MouseEventKind::Drag(MouseButton::Left),
        81,
        10,
    );
    mouse(&mut desktop, MouseEventKind::Up(MouseButton::Left), 81, 10);

    assert_eq!(desktop.layout, Layout::Commander);
    assert_eq!(bounds(&desktop, files).width, 82);
}
