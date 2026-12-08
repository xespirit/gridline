#[path = "support/commander.rs"]
mod commander;
mod support;

use crossterm::event::{Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use gridline::{
    desktop::{App, Command, Desktop, Dialog, PointerShape},
    geometry::Layout,
    theme, ui,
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

fn mouse(desktop: &mut Desktop, kind: MouseEventKind, x: u16, y: u16) {
    modified_mouse(desktop, kind, x, y, KeyModifiers::NONE);
}

fn modified_mouse(
    desktop: &mut Desktop,
    kind: MouseEventKind,
    x: u16,
    y: u16,
    modifiers: KeyModifiers,
) {
    desktop.event(Event::Mouse(MouseEvent {
        kind,
        column: x,
        row: y,
        modifiers,
    }));
}

#[test]
fn real_host_emits_resize_shapes_without_duplicate_commands_and_resets_on_exit() {
    let directory = TempDirectory::new();
    let output = std::process::Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/support/pointer_host.py"
        ))
        .arg(env!("CARGO_BIN_EXE_gridline"))
        .current_dir(&directory.0)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn exit_discards_queued_mouse_reports_and_preserves_the_next_shell_input() {
    let directory = TempDirectory::new();
    let output = std::process::Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/support/exit_host.py"
        ))
        .arg(env!("CARGO_BIN_EXE_gridline"))
        .current_dir(&directory.0)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn top_and_alt_hover_show_move_while_shift_top_shows_resize() {
    let (_directory, mut desktop) = fixture();
    let id = desktop.windows[0].id;
    desktop.command(Command::Arrange(Layout::Floating));
    desktop.focus(id);

    let rect = desktop
        .windows
        .iter()
        .find(|window| window.id == id)
        .unwrap()
        .rect;

    let x = rect.x + rect.width / 2;
    mouse(&mut desktop, MouseEventKind::Moved, x, rect.y);
    assert_eq!(desktop.pointer_shape(), PointerShape::Move);
    assert!(desktop.resize_hover().is_none());
    modified_mouse(
        &mut desktop,
        MouseEventKind::Moved,
        x,
        rect.y,
        KeyModifiers::SHIFT,
    );
    assert_eq!(desktop.pointer_shape(), PointerShape::Vertical);
    assert_eq!(desktop.resize_hover().unwrap().0, id);

    for (x, y) in [
        (rect.x + 8, rect.y + 5),
        (rect.x, rect.y),
        (rect.right() - 3, rect.y),
    ] {
        modified_mouse(&mut desktop, MouseEventKind::Moved, x, y, KeyModifiers::ALT);
        assert_eq!(desktop.pointer_shape(), PointerShape::Move);
        assert!(desktop.resize_hover().is_none());
    }

    modified_mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        rect.x,
        rect.y + 6,
        KeyModifiers::ALT,
    );
    mouse(
        &mut desktop,
        MouseEventKind::Drag(MouseButton::Left),
        rect.x + 4,
        rect.y + 8,
    );
    assert_eq!(desktop.pointer_shape(), PointerShape::Move);
    assert!(desktop.resize_hover().is_none());
    mouse(
        &mut desktop,
        MouseEventKind::Up(MouseButton::Left),
        rect.x + 4,
        rect.y + 8,
    );
    assert_eq!(desktop.pointer_shape(), PointerShape::Horizontal);
}

#[test]
fn hovering_every_side_and_corner_changes_pointer_and_highlights_without_moving_or_focusing() {
    let (_directory, mut desktop) = fixture();
    let id = desktop.windows[0].id;
    desktop.command(Command::Arrange(Layout::Floating));
    desktop.focus(id);

    let rect = desktop
        .windows
        .iter()
        .find(|window| window.id == id)
        .unwrap()
        .rect;

    let mut terminal = Terminal::new(TestBackend::new(160, 60)).unwrap();

    for (x, y, shape) in [
        (rect.x, rect.y + 6, PointerShape::Horizontal),
        (rect.right() - 1, rect.y + 6, PointerShape::Horizontal),
        (rect.x + 8, rect.y, PointerShape::Vertical),
        (rect.x + 8, rect.bottom() - 1, PointerShape::Vertical),
        (rect.x, rect.y, PointerShape::DiagonalDown),
        (rect.right() - 1, rect.y, PointerShape::DiagonalUp),
        (rect.x, rect.bottom() - 1, PointerShape::DiagonalUp),
        (
            rect.right() - 1,
            rect.bottom() - 1,
            PointerShape::DiagonalDown,
        ),
    ] {
        let modifiers = if y == rect.y && x > rect.x && x < rect.right() - 1 {
            KeyModifiers::SHIFT
        } else {
            KeyModifiers::NONE
        };

        modified_mouse(&mut desktop, MouseEventKind::Moved, x, y, modifiers);
        assert_eq!(desktop.pointer_shape(), shape);
        assert_eq!(desktop.resize_hover().unwrap().0, id);
        assert_eq!(desktop.focused, Some(id));
        terminal
            .draw(|frame| ui::render(frame, &mut desktop))
            .unwrap();
        assert_eq!(terminal.backend().buffer()[(x, y)].fg, theme::ACCENT);
        assert_eq!(
            desktop
                .windows
                .iter()
                .find(|window| window.id == id)
                .unwrap()
                .rect,
            rect
        );
    }

    mouse(&mut desktop, MouseEventKind::Moved, rect.x + 3, rect.y);
    assert_eq!(desktop.pointer_shape(), PointerShape::Move);
    assert!(desktop.resize_hover().is_none());
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(rect.x + 12, rect.y)].bg, theme::PANEL);
    assert_eq!(buffer[(rect.x + 12, rect.y)].fg, theme::BLUE_MUTED);
    assert_eq!(buffer[(rect.x + 2, rect.y)].symbol(), "F");
}

#[test]
fn tiled_dividers_and_active_drags_keep_the_correct_pointer_direction() {
    let (_directory, mut desktop) = fixture();
    let upper = desktop.windows[1].rect;
    let lower = desktop.windows[2].rect;

    for row in [upper.bottom() - 1, lower.y] {
        let modifiers = if row == lower.y {
            KeyModifiers::SHIFT
        } else {
            KeyModifiers::NONE
        };

        modified_mouse(&mut desktop, MouseEventKind::Moved, 120, row, modifiers);
        assert_eq!(desktop.pointer_shape(), PointerShape::Vertical);
    }

    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        120,
        upper.bottom() - 1,
    );
    mouse(
        &mut desktop,
        MouseEventKind::Drag(MouseButton::Left),
        120,
        upper.bottom() + 3,
    );
    assert_eq!(desktop.pointer_shape(), PointerShape::Vertical);
    mouse(
        &mut desktop,
        MouseEventKind::Up(MouseButton::Left),
        120,
        upper.bottom() + 3,
    );
    mouse(&mut desktop, MouseEventKind::Moved, 95, 10);
    assert_eq!(desktop.pointer_shape(), PointerShape::Horizontal);
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        95,
        10,
    );
    mouse(
        &mut desktop,
        MouseEventKind::Drag(MouseButton::Left),
        100,
        10,
    );
    assert_eq!(desktop.pointer_shape(), PointerShape::Horizontal);
    mouse(&mut desktop, MouseEventKind::Up(MouseButton::Left), 100, 10);
    desktop.command(Command::Arrange(Layout::Floating));

    let id = desktop.focused.unwrap();
    let rect = desktop
        .windows
        .iter()
        .find(|window| window.id == id)
        .unwrap()
        .rect;

    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        rect.x + 4,
        rect.y,
    );
    assert_eq!(desktop.pointer_shape(), PointerShape::Move);
    mouse(
        &mut desktop,
        MouseEventKind::Up(MouseButton::Left),
        rect.x + 4,
        rect.y,
    );
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        rect.x,
        rect.y + 5,
    );
    mouse(
        &mut desktop,
        MouseEventKind::Drag(MouseButton::Left),
        rect.x + 3,
        rect.y + 5,
    );
    assert_eq!(desktop.pointer_shape(), PointerShape::Horizontal);
    assert_eq!(desktop.resize_hover().unwrap().0, id);
}

#[test]
fn overlays_and_covering_windows_suppress_resize_feedback() {
    let (_directory, mut desktop) = fixture();
    assert_eq!(desktop.pointer_shape(), PointerShape::Default);
    desktop.command(Command::Arrange(Layout::Floating));

    let id = desktop.windows[0].id;
    let rect = desktop.windows[0].rect;
    mouse(
        &mut desktop,
        MouseEventKind::Moved,
        rect.right() - 1,
        rect.y + 10,
    );
    assert_eq!(desktop.pointer_shape(), PointerShape::Default);
    desktop.focus(id);
    assert_eq!(desktop.pointer_shape(), PointerShape::Horizontal);
    desktop.menu = Some((0, 0));
    assert_eq!(desktop.pointer_shape(), PointerShape::Default);
    assert!(desktop.resize_hover().is_none());
    desktop.menu = None;
    desktop.dialog = Some(Dialog::Help);
    assert_eq!(desktop.pointer_shape(), PointerShape::Default);
    assert!(desktop.resize_hover().is_none());
    desktop.dialog = None;
    desktop.command(Command::Resize);
    assert_eq!(desktop.pointer_shape(), PointerShape::Default);
    assert!(desktop.resize_hover().is_none());
    assert!(
        desktop
            .apps
            .values()
            .all(|app| matches!(app, App::Files(_) | App::Editor(_)))
    );
}
