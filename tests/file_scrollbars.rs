#[path = "support/commander.rs"]
mod commander;
#[path = "support/launch.rs"]
mod launch;
mod support;

use std::fs;

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use gridline::{
    desktop::{App, AppId, Command, Desktop, FILES_VIEW_MENU, PointerShape},
    files::{FileScrollbar, FileView, Files, ItemLayout},
    geometry,
    terminal::TerminalSession,
    theme, ui,
};
use portable_pty::CommandBuilder;
use ratatui::{
    Terminal,
    backend::TestBackend,
    buffer::Buffer,
    layout::{Position, Rect},
};

use support::{TempDirectory, wait_until};

fn fixture(count: usize, view: FileView) -> (TempDirectory, Desktop, AppId) {
    let directory = TempDirectory::new();

    for index in 0..count {
        fs::write(directory.0.join(format!("file_{index:03}.txt")), "sample").unwrap();
    }

    let mut desktop = commander::with_area(directory.0.clone(), false, Rect::new(0, 0, 180, 50));
    let id = desktop.focused_app().unwrap();
    settle(&mut desktop);

    for panel in &mut files_mut(&mut desktop, id).panels {
        panel.set_view(view);
    }

    render(&mut desktop);

    (directory, desktop, id)
}

fn files(desktop: &Desktop, id: AppId) -> &Files {
    let App::Files(files) = &desktop.apps[&id] else {
        panic!("expected Files")
    };

    files
}

fn files_mut(desktop: &mut Desktop, id: AppId) -> &mut Files {
    let App::Files(files) = desktop.apps.get_mut(&id).unwrap() else {
        panic!("expected Files")
    };

    files
}

fn settle(desktop: &mut Desktop) {
    wait_until(|| {
        desktop.poll();

        desktop.apps.values().all(|app| !matches!(app, App::Files(files) if files.panels.iter().any(|panel| panel.loading)))
    });
}

fn render(desktop: &mut Desktop) -> Buffer {
    let mut terminal =
        Terminal::new(TestBackend::new(desktop.area.width, desktop.area.height)).unwrap();
    terminal.draw(|frame| ui::render(frame, desktop)).unwrap();

    terminal.backend().buffer().clone()
}

fn pane_area(desktop: &Desktop, id: AppId, pane: usize) -> Rect {
    let window = desktop
        .windows
        .iter()
        .find(|window| window.app == id)
        .unwrap();

    ui::file_panels(geometry::content(window.rect))[pane]
}

fn layout(desktop: &Desktop, id: AppId, pane: usize) -> ItemLayout {
    let panel = &files(desktop, id).panels[pane];

    ItemLayout::for_entries(
        ui::file_entries(pane_area(desktop, id, pane)),
        panel.view,
        panel.entries.len(),
    )
}

fn scrollbar(desktop: &Desktop, id: AppId, pane: usize) -> FileScrollbar {
    let panel = &files(desktop, id).panels[pane];

    layout(desktop, id, pane)
        .scrollbar(panel.entries.len(), panel.selection.offset())
        .unwrap()
}

fn mouse(desktop: &mut Desktop, kind: MouseEventKind, x: u16, y: u16) {
    desktop.event(Event::Mouse(MouseEvent {
        kind,
        column: x,
        row: y,
        modifiers: KeyModifiers::NONE,
    }));
}

fn click(desktop: &mut Desktop, x: u16, y: u16) {
    mouse(desktop, MouseEventKind::Down(MouseButton::Left), x, y);
    mouse(desktop, MouseEventKind::Up(MouseButton::Left), x, y);
}

fn key(desktop: &mut Desktop, code: KeyCode) {
    desktop.event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
}

fn wait_host_listing(host: &mut TerminalSession, desktop: &mut Desktop, id: AppId) {
    let expected = render(desktop);
    let area = ui::file_entries(pane_area(desktop, id, 0));
    wait_until(|| {
        host.poll().unwrap();

        (area.y..area.bottom()).all(|y| {
            (area.x..area.right()).all(|x| {
                host.parser.screen().cell(y, x).is_some_and(|cell| {
                    cell.contents().trim_end() == expected[(x, y)].symbol().trim_end()
                })
            })
        })
    });
}

#[test]
fn scrollbar_geometry_fits_compact_panes_and_maps_both_endpoints_without_overflow() {
    for view in [FileView::Icons, FileView::Details] {
        for width in [0, 1, 3, 4, 10, 14, 28, 42, 57] {
            for height in [0, 1, 2, 3, 6, 11, 12, 25] {
                for count in [0, 1, 5, 80, 501, usize::MAX] {
                    let area = Rect::new(3, 7, width, height);
                    let layout = ItemLayout::for_entries(area, view, count);
                    assert_eq!(
                        layout.scroll_track.is_some(),
                        width >= 4 && height >= 2 && count > layout.columns * layout.rows()
                    );

                    let Some(bar) = layout.scrollbar(count, 0) else {
                        continue;
                    };
                    assert_eq!(layout.area.right() + 2, area.right());
                    assert_eq!(bar.track.right(), area.right());
                    assert_eq!(bar.track.height, height);
                    assert!(bar.thumb.height > 0 && bar.thumb.height < height);
                    assert_eq!(bar.thumb.y, bar.track.y);
                    assert!(
                        layout
                            .hit(Position::new(bar.track.x, bar.track.y), 0, count)
                            .is_none()
                    );
                    assert_eq!(bar.row_at(0, 0), 0);
                    assert_eq!(bar.row_at(u16::MAX, 0), layout.max_scroll_row(count));

                    let maximum = layout.max_scroll_row(count) * layout.columns;
                    let bottom = layout.scrollbar(count, maximum).unwrap();
                    assert_eq!(bottom.thumb.bottom(), bottom.track.bottom());
                    assert_eq!(
                        bottom.row_at(u16::MAX, bottom.thumb.height - 1),
                        layout.max_scroll_row(count)
                    );
                }
            }
        }
    }
}

#[test]
fn scrollbars_only_appear_for_overflow_and_keep_clear_gutters_in_both_views() {
    for view in [FileView::Icons, FileView::Details] {
        let (_directory, desktop, id) = fixture(1, view);

        for pane in 0..2 {
            assert!(layout(&desktop, id, pane).scroll_track.is_none());
        }

        let (_directory, mut desktop, id) = fixture(140, view);
        let buffer = render(&mut desktop);

        for pane in 0..2 {
            let bar = scrollbar(&desktop, id, pane);
            let color = if pane == 0 {
                theme::ACCENT
            } else {
                theme::BLUE_MUTED
            };

            for y in bar.track.y..bar.track.bottom() {
                let cell = &buffer[(bar.track.x, y)];
                assert_eq!(cell.bg, theme::PANEL);

                if bar.thumb.contains(Position::new(bar.track.x, y)) {
                    assert_eq!(cell.fg, color);
                    assert!(matches!(cell.symbol(), "╻" | "┃" | "╹"));
                } else {
                    assert_eq!(cell.fg, theme::BORDER);
                    assert_eq!(cell.symbol(), "│");
                }

                assert_eq!(buffer[(bar.track.x - 1, y)].symbol(), " ");
            }
        }
    }
}

#[test]
fn wheel_scrolls_only_the_hovered_listing_without_changing_selection_or_active_pane() {
    for view in [FileView::Icons, FileView::Details] {
        let (_directory, mut desktop, id) = fixture(140, view);
        let selected = files(&desktop, id).panels[1].selection.selected();
        let grid = layout(&desktop, id, 1);
        mouse(
            &mut desktop,
            MouseEventKind::ScrollDown,
            grid.area.x + 1,
            grid.area.y,
        );
        render(&mut desktop);
        render(&mut desktop);
        assert_eq!(
            files(&desktop, id).panels[1].selection.offset(),
            3 * grid.columns
        );
        assert_eq!(files(&desktop, id).panels[1].selection.selected(), selected);
        assert_eq!(files(&desktop, id).panels[0].selection.offset(), 0);
        assert_eq!(files(&desktop, id).active, 0);

        let header = pane_area(&desktop, id, 1);
        mouse(
            &mut desktop,
            MouseEventKind::ScrollDown,
            header.x + 2,
            header.y,
        );
        assert_eq!(
            files(&desktop, id).panels[1].selection.offset(),
            3 * grid.columns
        );

        for _ in 0..2 {
            mouse(
                &mut desktop,
                MouseEventKind::ScrollUp,
                grid.area.x + 1,
                grid.area.y,
            );
        }

        render(&mut desktop);
        assert_eq!(files(&desktop, id).panels[1].selection.offset(), 0);
    }
}

#[test]
fn track_clicks_page_and_thumb_drag_reaches_endpoints_outside_the_window() {
    for view in [FileView::Icons, FileView::Details] {
        let (_directory, mut desktop, id) = fixture(140, view);
        let original = desktop.windows[0].rect;
        let grid = layout(&desktop, id, 1);
        let selected = files(&desktop, id).panels[1].selection.selected();
        let bar = scrollbar(&desktop, id, 1);
        click(&mut desktop, bar.track.x, bar.track.bottom() - 1);
        render(&mut desktop);
        assert_eq!(
            files(&desktop, id).panels[1].selection.offset(),
            grid.rows() * grid.columns
        );
        assert_eq!(files(&desktop, id).active, 1);

        click(&mut desktop, bar.track.x, bar.track.y);
        render(&mut desktop);
        assert_eq!(files(&desktop, id).panels[1].selection.offset(), 0);
        let bar = scrollbar(&desktop, id, 1);
        let grab = bar.thumb.height / 2;
        mouse(
            &mut desktop,
            MouseEventKind::Down(MouseButton::Left),
            bar.track.x,
            bar.thumb.y + grab,
        );
        assert_eq!(desktop.pointer_shape(), PointerShape::Vertical);
        assert!(desktop.resize_hover().is_none());
        mouse(
            &mut desktop,
            MouseEventKind::Moved,
            bar.track.x,
            bar.thumb.y + grab,
        );
        mouse(
            &mut desktop,
            MouseEventKind::Drag(MouseButton::Left),
            0,
            bar.thumb.y + grab,
        );
        assert_eq!(files(&desktop, id).panels[1].selection.offset(), 0);
        mouse(
            &mut desktop,
            MouseEventKind::Drag(MouseButton::Left),
            0,
            u16::MAX,
        );
        render(&mut desktop);

        let maximum =
            grid.max_scroll_row(files(&desktop, id).panels[1].entries.len()) * grid.columns;
        assert_eq!(files(&desktop, id).panels[1].selection.offset(), maximum);
        let bottom = scrollbar(&desktop, id, 1);
        assert_eq!(bottom.thumb.bottom(), bottom.track.bottom());
        assert_eq!(files(&desktop, id).panels[1].selection.selected(), selected);
        mouse(&mut desktop, MouseEventKind::Drag(MouseButton::Left), 0, 0);
        render(&mut desktop);
        assert_eq!(files(&desktop, id).panels[1].selection.offset(), 0);
        mouse(
            &mut desktop,
            MouseEventKind::Drag(MouseButton::Left),
            0,
            bar.track.y + bar.track.height / 2,
        );
        render(&mut desktop);
        let offset = files(&desktop, id).panels[1].selection.offset();
        assert!(offset > 0 && offset < maximum);
        mouse(
            &mut desktop,
            MouseEventKind::Up(MouseButton::Left),
            0,
            u16::MAX,
        );
        mouse(&mut desktop, MouseEventKind::Drag(MouseButton::Left), 0, 0);
        assert_eq!(files(&desktop, id).panels[1].selection.offset(), offset);
        assert_eq!(desktop.windows[0].rect, original);

        let target = grid.cell(offset, offset).unwrap();
        let expected = files(&desktop, id).panels[1].entries[offset].path.clone();
        click(&mut desktop, target.x + 1, target.y);
        render(&mut desktop);
        assert_eq!(
            files(&desktop, id).panels[1].selected().unwrap().path,
            expected
        );
        assert_eq!(desktop.apps.len(), 1);
        mouse(
            &mut desktop,
            MouseEventKind::Down(MouseButton::Right),
            bar.track.x,
            bar.track.y,
        );
        assert!(desktop.context_menu.is_none());
    }
}

#[test]
fn keyboard_navigation_reveals_selection_after_manual_scrolling() {
    for view in [FileView::Icons, FileView::Details] {
        let (_directory, mut desktop, id) = fixture(140, view);
        let grid = layout(&desktop, id, 0);
        mouse(
            &mut desktop,
            MouseEventKind::ScrollDown,
            grid.area.x,
            grid.area.y,
        );
        render(&mut desktop);
        key(&mut desktop, KeyCode::Down);
        render(&mut desktop);
        let panel = &files(&desktop, id).panels[0];
        assert!(
            grid.cell(
                panel.selection.selected().unwrap(),
                panel.selection.offset()
            )
            .is_some()
        );

        for code in [
            KeyCode::Home,
            KeyCode::End,
            KeyCode::PageUp,
            KeyCode::PageDown,
        ] {
            key(&mut desktop, code);
            render(&mut desktop);
            let panel = &files(&desktop, id).panels[0];
            assert!(
                grid.cell(
                    panel.selection.selected().unwrap(),
                    panel.selection.offset()
                )
                .is_some()
            );
        }
    }
}

#[test]
fn stale_thumb_drags_stop_after_input_navigation_refresh_resize_or_modal_changes() {
    for view in [FileView::Icons, FileView::Details] {
        for change in [
            "key", "resize", "view", "refresh", "navigate", "menu", "dialog", "focus",
        ] {
            let (directory, mut desktop, id) = fixture(140, view);
            let bar = scrollbar(&desktop, id, 0);
            mouse(
                &mut desktop,
                MouseEventKind::Down(MouseButton::Left),
                bar.track.x,
                bar.thumb.y,
            );

            match change {
                "key" => key(&mut desktop, KeyCode::Esc),
                "resize" => desktop.resize(Rect::new(0, 0, 140, 40)),
                "view" => desktop.command(if view == FileView::Icons {
                    Command::Details
                } else {
                    Command::Icons
                }),
                "refresh" => {
                    desktop.command(Command::Refresh);
                    settle(&mut desktop);
                }

                "navigate" => {
                    files_mut(&mut desktop, id).navigate(0, directory.0.clone());
                    settle(&mut desktop);
                }

                "menu" => desktop.menu = Some((FILES_VIEW_MENU, 0)),
                "dialog" => desktop.command(Command::Quit),
                "focus" => {
                    let window = desktop.windows[0].id;
                    desktop.command(Command::Editor);
                    desktop.focus(window);
                }

                _ => unreachable!(),
            }

            render(&mut desktop);
            let offset = files(&desktop, id).panels[0].selection.offset();
            mouse(
                &mut desktop,
                MouseEventKind::Drag(MouseButton::Left),
                0,
                u16::MAX,
            );
            desktop.menu = None;
            desktop.dialog = None;
            mouse(
                &mut desktop,
                MouseEventKind::Drag(MouseButton::Left),
                0,
                u16::MAX,
            );
            render(&mut desktop);
            assert_eq!(
                files(&desktop, id).panels[0].selection.offset(),
                offset,
                "{change}"
            );
        }
    }
}

#[test]
fn refresh_retains_manual_position_then_clamps_and_hides_the_bar_when_entries_shrink() {
    for view in [FileView::Icons, FileView::Details] {
        let (directory, mut desktop, id) = fixture(140, view);
        let grid = layout(&desktop, id, 0);
        files_mut(&mut desktop, id).panels[0].scroll_to(usize::MAX, &grid);
        render(&mut desktop);
        let offset = files(&desktop, id).panels[0].selection.offset();
        files_mut(&mut desktop, id).refresh();
        settle(&mut desktop);
        render(&mut desktop);
        assert_eq!(files(&desktop, id).panels[0].selection.offset(), offset);

        for entry in fs::read_dir(&directory.0).unwrap() {
            fs::remove_file(entry.unwrap().path()).unwrap();
        }

        files_mut(&mut desktop, id).refresh();
        settle(&mut desktop);
        render(&mut desktop);
        assert_eq!(files(&desktop, id).panels[0].selection.offset(), 0);
        assert!(layout(&desktop, id, 0).scroll_track.is_none());
        assert!(layout(&desktop, id, 1).scroll_track.is_none());
    }
}

#[test]
fn real_host_mouse_scrolls_pages_and_drags_the_same_listing_in_both_views() {
    let (directory, mut desktop, id) = fixture(140, FileView::Icons);
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_gridline"));
    command.env("SHELL", "/bin/sh");

    let mut host = TerminalSession::command(&directory.0, command).unwrap();
    host.resize(desktop.area.height, desktop.area.width)
        .unwrap();
    launch::commander(&mut host);
    wait_host_listing(&mut host, &mut desktop, id);

    for view in [FileView::Icons, FileView::Details] {
        if view == FileView::Details {
            host.write(b"\x1bv").unwrap();
            wait_until(|| {
                host.poll().unwrap();

                host.parser.screen().contents().contains("Files · View")
            });

            host.write(b"D").unwrap();
            desktop.command(Command::Details);
            wait_host_listing(&mut host, &mut desktop, id);
        }

        let grid = layout(&desktop, id, 0);
        let bar = scrollbar(&desktop, id, 0);

        for (kind, x, y) in [
            (MouseEventKind::ScrollDown, grid.area.x, grid.area.y),
            (MouseEventKind::ScrollUp, grid.area.x, grid.area.y),
            (
                MouseEventKind::Down(MouseButton::Left),
                bar.track.x,
                bar.track.bottom() - 1,
            ),
            (
                MouseEventKind::Up(MouseButton::Left),
                bar.track.x,
                bar.track.bottom() - 1,
            ),
        ] {
            host.mouse(
                MouseEvent {
                    kind,
                    column: x,
                    row: y,
                    modifiers: KeyModifiers::NONE,
                },
                x,
                y,
            )
            .unwrap();
            mouse(&mut desktop, kind, x, y);
            wait_host_listing(&mut host, &mut desktop, id);
        }

        let bar = scrollbar(&desktop, id, 0);

        for (kind, x, y) in [
            (
                MouseEventKind::Down(MouseButton::Left),
                bar.track.x,
                bar.thumb.y,
            ),
            (MouseEventKind::Drag(MouseButton::Left), 0, 49),
            (MouseEventKind::Drag(MouseButton::Left), 0, 0),
            (MouseEventKind::Up(MouseButton::Left), 0, 0),
        ] {
            host.mouse(
                MouseEvent {
                    kind,
                    column: x,
                    row: y,
                    modifiers: KeyModifiers::NONE,
                },
                x,
                y,
            )
            .unwrap();
            mouse(&mut desktop, kind, x, y);
            wait_host_listing(&mut host, &mut desktop, id);
        }
    }

    host.resize(40, 140).unwrap();
    desktop.resize(Rect::new(0, 0, 140, 40));
    wait_host_listing(&mut host, &mut desktop, id);
    host.write(b"\x07qy").unwrap();
    wait_until(|| {
        host.poll().unwrap();

        host.exited && !host.parser.screen().alternate_screen()
    });
    assert!(host.status.contains("exited 0"));
}
