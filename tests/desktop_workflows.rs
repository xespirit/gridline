#[path = "support/commander.rs"]
mod commander;
mod support;

use std::fs;

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

use ratatui::{
    Terminal,
    backend::TestBackend,
    layout::{Position, Rect},
};

use gridline::{
    background::DesktopBackground,
    desktop::{
        App, Command, Desktop, Dialog, EDITOR_MENU, FILES_GO_MENU, FILES_MENU, HELP_MENU, Metrics,
        menu_items,
    },
    geometry::{self, Layout},
    ui,
};

use support::{TempDirectory, wait_until};

const HEADER_TEST_COLUMNS: u16 = 220;
const HEADER_TEST_ROWS: u16 = 50;

fn key(desktop: &mut Desktop, code: KeyCode) {
    desktop.event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
}

fn control(desktop: &mut Desktop, character: char) {
    desktop.event(Event::Key(KeyEvent::new(
        KeyCode::Char(character),
        KeyModifiers::CONTROL,
    )));
}

fn prefix(desktop: &mut Desktop, code: KeyCode) {
    control(desktop, 'g');
    key(desktop, code);
}

fn mouse(desktop: &mut Desktop, kind: MouseEventKind, column: u16, row: u16) {
    desktop.event(Event::Mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }));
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

fn settle_file_choice(desktop: &mut Desktop) {
    wait_until(|| {
        desktop.poll();

        desktop.dialog.is_none()
    });
    settle(desktop);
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

#[test]
fn layouts_preserve_native_apps_buffers_and_restore_geometry() {
    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    desktop.resize(Rect::new(0, 0, 140, 50));
    prefix(&mut desktop, KeyCode::Char('e'));

    let editor_window = desktop.focused.unwrap();
    let editor_id = desktop.focused_app().unwrap();
    desktop.event(Event::Paste("keep this buffer".into()));

    for code in ['1', '2', '3', '4', '5'] {
        prefix(&mut desktop, KeyCode::Char(code));
        assert!(
            desktop
                .windows
                .iter()
                .any(|window| window.id == editor_window)
        );

        let App::Editor(editor) = &desktop.apps[&editor_id] else {
            panic!("editor survives");
        };

        assert_eq!(editor.contents(), "keep this buffer");
    }

    desktop.command(Command::Arrange(Layout::Floating));
    desktop.focus(editor_window);

    let floating = desktop
        .windows
        .iter()
        .find(|window| window.id == editor_window)
        .unwrap()
        .floating;

    desktop.command(Command::Maximize);
    assert_eq!(desktop.visible(), vec![editor_window]);
    desktop.command(Command::Maximize);
    assert_eq!(desktop.windows.last().unwrap().rect, floating);

    prefix(&mut desktop, KeyCode::Char('n'));
    assert!(!desktop.visible().contains(&editor_window));
    desktop.command(Command::Restore);
    assert!(desktop.visible().contains(&editor_window));
    desktop.focus(editor_window);
    prefix(&mut desktop, KeyCode::Tab);
    assert_ne!(desktop.focused, Some(editor_window));

    desktop.resize(Rect::new(0, 0, 30, 10));
    assert_eq!(desktop.visible().len(), 1);
    desktop.resize(Rect::new(0, 0, 140, 50));
    assert!(desktop.visible().len() >= 3);
    assert_eq!(
        desktop
            .windows
            .iter()
            .find(|window| window.id == editor_window)
            .unwrap()
            .floating,
        floating
    );
}

#[test]
fn file_to_editor_save_and_reopen_work_as_one_application() {
    let directory = TempDirectory::new();
    let path = directory.0.join("note.txt");
    fs::write(&path, "original").unwrap();

    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    settle(&mut desktop);

    let files_id = desktop.focused_app().unwrap();
    let App::Files(files) = desktop.apps.get_mut(&files_id).unwrap() else {
        panic!();
    };

    let selected = files.panels[0]
        .entries
        .iter()
        .position(|entry| entry.path == path)
        .unwrap();

    files.panels[0].selection.select(Some(selected));

    key(&mut desktop, KeyCode::F(4));
    settle(&mut desktop);

    let editor_id = desktop.focused_app().unwrap();
    key(&mut desktop, KeyCode::Char('x'));
    desktop.event(Event::Paste("new ".into()));
    control(&mut desktop, 's');
    settle(&mut desktop);

    assert_eq!(fs::read_to_string(&path).unwrap(), "xnew original");

    let count = desktop.apps.len();
    desktop.open_editor(path.clone());
    assert_eq!(desktop.apps.len(), count);
    assert_eq!(desktop.focused_app(), Some(editor_id));

    desktop.command(Command::SaveAs);
    control(&mut desktop, 'u');

    let saved_as = directory.0.join("second.txt");
    desktop.event(Event::Paste(saved_as.display().to_string()));
    key(&mut desktop, KeyCode::Enter);
    settle_file_choice(&mut desktop);
    assert_eq!(fs::read_to_string(saved_as).unwrap(), "xnew original");

    desktop.command(Command::Close);
    assert_eq!(desktop.apps.len(), count - 1);
    assert_eq!(desktop.focused_app(), Some(files_id));
}

#[test]
fn unsaved_changes_require_explicit_discard_and_busy_operations_block_exit() {
    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    
    settle(&mut desktop);
    desktop.command(Command::Editor);
    desktop.event(Event::Paste("unsaved".into()));

    let editor_id = desktop.focused_app().unwrap();

    prefix(&mut desktop, KeyCode::Char('w'));
    assert!(matches!(desktop.dialog, Some(Dialog::Confirm { .. })));
    
    key(&mut desktop, KeyCode::Enter);
    assert!(desktop.apps.contains_key(&editor_id));
    
    desktop.command(Command::Quit);
    key(&mut desktop, KeyCode::Char('n'));
    assert!(!desktop.quit);
    
    desktop.command(Command::Quit);
    key(&mut desktop, KeyCode::Esc);
    assert!(!desktop.quit);

    desktop.command(Command::Close);
    key(&mut desktop, KeyCode::Char('y'));
    assert!(!desktop.apps.contains_key(&editor_id));

    let files_id = desktop.focused_app().unwrap();

    if let App::Files(files) = desktop.apps.get_mut(&files_id).unwrap() {
        files.busy = true;
    }

    desktop.command(Command::Close);
    assert!(desktop.notice.contains("Wait"));
    desktop.command(Command::Quit);
    assert!(!desktop.quit);
    desktop.command(Command::CopyFile);
    assert!(desktop.notice.contains("already running"));

    if let App::Files(files) = desktop.apps.get_mut(&files_id).unwrap() {
        files.busy = false;
    }

    desktop.command(Command::Editor);
    desktop.event(Event::Paste("another unsaved buffer".into()));
    desktop.command(Command::Quit);
    key(&mut desktop, KeyCode::Char('Y'));
    assert!(desktop.quit);
}

#[test]
fn native_file_operations_are_confirmed_and_routed_to_the_selected_panels() {
    let directory = TempDirectory::new();
    let source = directory.0.join("source.txt");
    let destination = directory.0.join("target");
    fs::write(&source, "copy me").unwrap();
    fs::create_dir(&destination).unwrap();

    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    settle(&mut desktop);

    let id = desktop.focused_app().unwrap();

    if let App::Files(files) = desktop.apps.get_mut(&id).unwrap() {
        files.navigate(1, destination.clone());
    }

    settle(&mut desktop);

    if let App::Files(files) = desktop.apps.get_mut(&id).unwrap() {
        let index = files.panels[0]
            .entries
            .iter()
            .position(|entry| entry.path == source)
            .unwrap();

        files.panels[0].selection.select(Some(index));
    }

    key(&mut desktop, KeyCode::F(5));
    key(&mut desktop, KeyCode::Enter);
    
    assert!(!destination.join("source.txt").exists());
    
    key(&mut desktop, KeyCode::F(5));
    key(&mut desktop, KeyCode::Char('y'));
    settle(&mut desktop);
    
    assert_eq!(
        fs::read_to_string(destination.join("source.txt")).unwrap(),
        "copy me"
    );

    key(&mut desktop, KeyCode::F(6));
    key(&mut desktop, KeyCode::Char('y'));
    settle(&mut desktop);
    
    assert!(source.exists(), "collision must preserve the source");
    assert!(desktop.notice.contains("failed"));

    key(&mut desktop, KeyCode::F(8));
    key(&mut desktop, KeyCode::Char('y'));
    settle(&mut desktop);
    
    assert!(!source.exists());
    
    key(&mut desktop, KeyCode::F(7));
    key(&mut desktop, KeyCode::Char('x'));
    key(&mut desktop, KeyCode::Backspace);
    desktop.event(Event::Paste("created\n".into()));
    key(&mut desktop, KeyCode::Enter);
    settle(&mut desktop);
    
    assert!(directory.0.join("created").is_dir());
    desktop.command(Command::Refresh);
    settle(&mut desktop);
}

#[test]
fn menus_prefixes_and_modal_input_have_consistent_focus_rules() {
    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    settle(&mut desktop);

    for menu in 0..=gridline::desktop::EDITOR_VIEW_MENU {
        assert!(!menu_items(menu).is_empty());
        desktop.menu = Some((menu, 0));
        key(&mut desktop, KeyCode::Up);
        key(&mut desktop, KeyCode::Down);
        key(&mut desktop, KeyCode::Left);
        key(&mut desktop, KeyCode::Right);
        key(&mut desktop, KeyCode::Esc);
        assert!(desktop.menu.is_none());
    }

    prefix(&mut desktop, KeyCode::Char('p'));
    assert!(desktop.menu.is_some());
    key(&mut desktop, KeyCode::F(10));
    key(&mut desktop, KeyCode::F(10));
    key(&mut desktop, KeyCode::Esc);
    prefix(&mut desktop, KeyCode::Char('?'));
    assert!(matches!(desktop.dialog, Some(Dialog::Help)));
    control(&mut desktop, 'g');
    key(&mut desktop, KeyCode::Char('q'));
    desktop.event(Event::Paste("must not reach the app".into()));
    assert!(!desktop.quit);
    key(&mut desktop, KeyCode::Enter);
    assert!(desktop.dialog.is_none());

    desktop.menu = Some((HELP_MENU, 0));
    key(&mut desktop, KeyCode::Enter);
    assert!(matches!(desktop.dialog, Some(Dialog::Help)));
    key(&mut desktop, KeyCode::Esc);
    prefix(&mut desktop, KeyCode::Char('!'));
    assert!(!desktop.prefix);

    let release = KeyEvent::new_with_kind(
        KeyCode::Char('g'),
        KeyModifiers::CONTROL,
        KeyEventKind::Release,
    );

    desktop.event(Event::Key(release));
    assert!(!desktop.prefix);
    control(&mut desktop, 'g');
    control(&mut desktop, 'g');
    assert!(!desktop.prefix);

    for code in [
        KeyCode::Up,
        KeyCode::Down,
        KeyCode::PageUp,
        KeyCode::PageDown,
        KeyCode::Home,
        KeyCode::End,
        KeyCode::Tab,
        KeyCode::BackTab,
    ] {
        key(&mut desktop, code);
    }

    desktop.command(Command::Open);
    assert!(matches!(desktop.dialog, Some(Dialog::File(_))));
    control(&mut desktop, 'u');
    key(&mut desktop, KeyCode::Enter);
    assert!(matches!(desktop.dialog, Some(Dialog::File(_))));
    key(&mut desktop, KeyCode::Esc);
    assert!(desktop.dialog.is_none());
    desktop.command(Command::SetBackground(DesktopBackground::Matrix));
    assert_eq!(desktop.background, DesktopBackground::Matrix);
    desktop.tick();
    assert_eq!(desktop.tick, 1);
    assert!(!desktop.clock().contains("LOCAL"));
    assert_eq!(desktop.clock().as_bytes()[2], b':');
}

#[test]
fn editor_menu_actions_and_save_dialog_operate_on_the_focused_buffer() {
    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    desktop.command(Command::Editor);

    let id = desktop.focused_app().unwrap();
    desktop.event(Event::Paste("some text".into()));

    if let App::Editor(editor) = desktop.apps.get_mut(&id).unwrap() {
        editor.text.select_all();
    }

    desktop.command(Command::CopyText);

    if let App::Editor(editor) = desktop.apps.get_mut(&id).unwrap() {
        editor.text.select_all();
    }

    desktop.command(Command::Cut);
    desktop.command(Command::PasteText);
    desktop.command(Command::Undo);
    desktop.command(Command::Redo);

    let App::Editor(editor) = &desktop.apps[&id] else {
        panic!();
    };

    assert_eq!(editor.contents(), "some text");
    control(&mut desktop, 's');
    control(&mut desktop, 'u');

    let path = directory.0.join("saved.txt");
    desktop.event(Event::Paste(path.display().to_string()));
    key(&mut desktop, KeyCode::Enter);
    settle_file_choice(&mut desktop);
    assert_eq!(fs::read_to_string(path).unwrap(), "some text");

    prefix(&mut desktop, KeyCode::Char('f'));
    settle(&mut desktop);
    assert!(matches!(
        desktop.apps[&desktop.focused_app().unwrap()],
        App::Files(_)
    ));
}

#[test]
fn mouse_drags_move_and_resize_windows_and_taskbar_restores_them() {
    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    desktop.resize(Rect::new(0, 0, 150, 55));
    settle(&mut desktop);

    let id = desktop.focused.unwrap();
    desktop.command(Command::Arrange(Layout::Floating));

    let before = desktop.windows[0].rect;

    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        before.x + 3,
        before.y,
    );
    mouse(
        &mut desktop,
        MouseEventKind::Drag(MouseButton::Left),
        before.x + 8,
        before.y + 3,
    );
    mouse(
        &mut desktop,
        MouseEventKind::Up(MouseButton::Left),
        before.x + 8,
        before.y + 3,
    );

    let moved = desktop.windows[0].rect;
    assert_eq!((moved.x, moved.y), (before.x + 5, before.y + 3));

    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        moved.right() - 1,
        moved.bottom() - 1,
    );
    mouse(
        &mut desktop,
        MouseEventKind::Drag(MouseButton::Left),
        moved.right() + 4,
        moved.bottom() + 2,
    );
    mouse(
        &mut desktop,
        MouseEventKind::Up(MouseButton::Left),
        moved.right() + 4,
        moved.bottom() + 2,
    );

    let resized = desktop.windows[0].rect;
    assert_eq!(
        (resized.width, resized.height),
        (moved.width + 5, moved.height + 3)
    );

    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        resized.right() - 6,
        resized.y,
    );
    assert!(desktop.windows[0].maximized);
    desktop.command(Command::Maximize);
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        resized.right() - 10,
        resized.y,
    );
    assert!(desktop.windows[0].minimized);
    mouse(&mut desktop, MouseEventKind::Down(MouseButton::Left), 3, 53);
    assert_eq!(desktop.focused, Some(id));
    assert!(!desktop.windows[0].minimized);

    desktop.command(Command::Arrange(Layout::Commander));

    let title_y = desktop.windows[0].rect.y;
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        4,
        title_y,
    );
    assert_eq!(desktop.layout, Layout::Floating);
    mouse(
        &mut desktop,
        MouseEventKind::Up(MouseButton::Left),
        4,
        title_y,
    );

    let rect = desktop.windows[0].rect;
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        rect.right() - 3,
        rect.y,
    );
    assert!(desktop.windows.is_empty());
    desktop.command(Command::Minimize);
    desktop.command(Command::Maximize);
    desktop.command(Command::Restore);
    desktop.command(Command::Next);
    desktop.command(Command::Close);
    key(&mut desktop, KeyCode::Char('x'));
    desktop.command(Command::Quit);
    assert!(!desktop.quit);
    key(&mut desktop, KeyCode::Char('y'));
    assert!(desktop.quit);
}

#[test]
fn mouse_menus_file_panels_editor_and_dialog_buttons_receive_translated_input() {
    let directory = TempDirectory::new();
    fs::write(directory.0.join("note"), "test").unwrap();

    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    desktop.resize(Rect::new(0, 0, 140, 50));
    settle(&mut desktop);

    mouse(&mut desktop, MouseEventKind::Down(MouseButton::Left), 16, 0);
    assert_eq!(desktop.menu, Some((0, 0)));

    let menu = ui::menu_rect(0, &desktop);
    let editor_row = menu_items(0)
        .iter()
        .position(|(_, command)| *command == Command::Editor)
        .unwrap();

    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        menu.x + 2,
        ui::menu_body(menu).y + editor_row as u16,
    );
    assert!(matches!(
        desktop.apps[&desktop.focused_app().unwrap()],
        App::Editor(_)
    ));

    let window = desktop
        .windows
        .iter()
        .find(|window| Some(window.id) == desktop.focused)
        .unwrap();

    let rect = geometry::content(window.rect);
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        rect.x + 1,
        rect.y + 1,
    );
    mouse(
        &mut desktop,
        MouseEventKind::ScrollUp,
        rect.x + 1,
        rect.y + 1,
    );
    mouse(
        &mut desktop,
        MouseEventKind::ScrollDown,
        rect.x + 1,
        rect.y + 1,
    );
    desktop.event(Event::Paste("mouse editor".into()));

    desktop.command(Command::Help);

    let model = desktop.dialog.as_ref().unwrap();
    let dialog = ui::dialog_rect(desktop.area, model);
    let buttons = ui::dialog_buttons(dialog, model);
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        buttons[0].0.x + 2,
        buttons[0].0.y + 1,
    );
    assert!(desktop.dialog.is_none());
    desktop.command(Command::Close);

    let model = desktop.dialog.as_ref().unwrap();
    let dialog = ui::dialog_rect(desktop.area, model);
    let buttons = ui::dialog_buttons(dialog, model);
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        buttons[1].0.x + 2,
        buttons[1].0.y + 1,
    );
    assert_eq!(desktop.windows.len(), 1);

    let rect = geometry::content(desktop.windows[0].rect);
    let panels = ui::file_panels(rect);
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        panels[0].x + 1,
        panels[0].y,
    );
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        panels[1].x + 1,
        panels[1].y,
    );
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        panels[1].x + 2,
        panels[1].y + 2,
    );
    mouse(
        &mut desktop,
        MouseEventKind::ScrollUp,
        panels[0].x + 2,
        panels[0].y + 2,
    );
    mouse(
        &mut desktop,
        MouseEventKind::ScrollDown,
        panels[0].x + 2,
        panels[0].y + 2,
    );

    let buttons = ui::toolbar_buttons(rect, FILES_MENU);
    let actions = buttons[0].0;
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        actions.x + 2,
        actions.y,
    );
    assert_eq!(desktop.menu, Some((FILES_MENU, 0)));

    let popup = ui::menu_rect(FILES_MENU, &desktop);
    assert_eq!(popup.y, actions.bottom());
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        139,
        48,
    );
    assert!(desktop.menu.is_none());

    let mkdir = buttons
        .iter()
        .find(|(_, _, command)| *command == ui::ToolbarAction::Command(Command::Mkdir))
        .unwrap()
        .0;

    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        mkdir.x + 1,
        mkdir.y,
    );
    assert!(matches!(desktop.dialog, Some(Dialog::Prompt { .. })));
}

#[test]
fn desktop_menus_and_app_actions_are_separate_and_the_file_view_has_one_divider() {
    let directory = TempDirectory::new();
    fs::write(directory.0.join("note.txt"), "sample").unwrap();

    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    settle(&mut desktop);

    if let Some(App::Files(files)) = desktop.apps.get_mut(&desktop.focused_app().unwrap()) {
        for panel in &mut files.panels {
            panel.set_view(gridline::files::FileView::Details);
        }
    }

    let screen = snapshot(&mut desktop, 140, 40);

    assert!(screen.contains("Apps  "));
    assert!(!screen.contains("Left   File   Commands"));
    assert!(screen.contains(" File "));
    assert!(screen.contains(" View "));
    assert!(!menu_items(0).iter().any(|(_, command)| matches!(
        command,
        Command::Save | Command::CopyFile | Command::Delete
    )));

    let mut terminal = Terminal::new(TestBackend::new(140, 40)).unwrap();
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let buffer = terminal.backend().buffer();
    let content = geometry::content(desktop.windows[0].rect);
    let [left, right] = ui::file_panels(content);

    assert_eq!(buffer[(right.x - 1, right.y + 2)].symbol(), "│");
    assert_ne!(buffer[(left.x, left.y)].bg, buffer[(right.x, right.y)].bg);
    assert_ne!(
        buffer[(left.x, left.y + 2)].bg,
        buffer[(left.x, left.y + 3)].bg
    );
    assert_ne!(
        buffer[(right.x, right.y + 2)].bg,
        buffer[(left.x, left.y + 2)].bg
    );

    key(&mut desktop, KeyCode::F(10));
    assert_eq!(desktop.menu, Some((FILES_MENU, 0)));
    key(&mut desktop, KeyCode::Left);
    assert_eq!(desktop.menu, Some((FILES_GO_MENU, 0)));
    key(&mut desktop, KeyCode::Right);
    assert_eq!(desktop.menu, Some((FILES_MENU, 0)));

    let popup = ui::menu_rect(FILES_MENU, &desktop);
    assert_eq!(popup.y, ui::toolbar_area(content, FILES_MENU).bottom());
    assert!(snapshot(&mut desktop, 140, 40).contains("Files · File"));
    key(&mut desktop, KeyCode::Esc);

    prefix(&mut desktop, KeyCode::Char('p'));
    assert_eq!(desktop.menu, Some((0, 0)));
    key(&mut desktop, KeyCode::Esc);
    desktop.command(Command::Editor);
    key(&mut desktop, KeyCode::F(10));
    assert_eq!(desktop.menu, Some((EDITOR_MENU, 0)));
    assert!(snapshot(&mut desktop, 140, 40).contains("Editor · File"));
    key(&mut desktop, KeyCode::Right);
    assert_eq!(desktop.menu, Some((gridline::desktop::EDITOR_EDIT_MENU, 0)));
}

#[test]
fn relative_save_paths_use_the_desktop_directory_and_crowded_layouts_zoom() {
    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    desktop.command(Command::Editor);
    desktop.event(Event::Paste("saved relative to the workspace".into()));
    desktop.command(Command::Save);
    control(&mut desktop, 'u');
    desktop.event(Event::Paste("relative.txt".into()));
    key(&mut desktop, KeyCode::Enter);
    settle_file_choice(&mut desktop);

    assert_eq!(
        fs::read_to_string(directory.0.join("relative.txt")).unwrap(),
        "saved relative to the workspace"
    );

    for _ in 0..10 {
        desktop.command(Command::Editor);
    }

    assert_eq!(desktop.visible(), vec![desktop.focused.unwrap()]);
    desktop.resize(Rect::new(0, 0, 600, 120));
    assert_eq!(desktop.visible().len(), desktop.windows.len());

    let mut column = 1;

    for window in &desktop.windows {
        let name = desktop.apps[&window.app].name();
        let label = format!(" {} {name}    ", window.id.0);
        assert_eq!(ui::task_at(&desktop, column + 1), Some(window.id));
        column += label.len() as u16;
    }
}

#[test]
fn quit_menu_accepts_lowercase_uppercase_and_modified_mnemonics() {
    let directory = TempDirectory::new();

    for (character, modifiers) in [
        ('q', KeyModifiers::NONE),
        ('Q', KeyModifiers::NONE),
        ('Q', KeyModifiers::SHIFT),
        ('q', KeyModifiers::SHIFT),
        ('Q', KeyModifiers::ALT),
        ('q', KeyModifiers::CONTROL),
    ] {
        let mut desktop = commander::with_area(
            directory.0.clone(),
            false,
            gridline::desktop::DEFAULT_DESKTOP_AREA,
        );
        prefix(&mut desktop, KeyCode::Char('P'));
        assert!(snapshot(&mut desktop, 140, 40).contains(" Q Quit desktop"));
        desktop.event(Event::Key(KeyEvent::new(
            KeyCode::Char(character),
            modifiers,
        )));

        assert!(!desktop.quit);
        assert!(matches!(desktop.dialog, Some(Dialog::Confirm { .. })));
        key(&mut desktop, KeyCode::Char('y'));

        assert!(
            desktop.quit,
            "Quit must accept {character:?} with {modifiers:?}"
        );
        assert!(desktop.menu.is_none());
    }
}

#[test]
fn uppercase_prefix_commands_work_from_menus_and_protect_unsaved_edits() {
    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    prefix(&mut desktop, KeyCode::Char('P'));
    desktop.event(Event::Key(KeyEvent::new(
        KeyCode::Char('E'),
        KeyModifiers::SHIFT,
    )));
    assert!(matches!(
        desktop.apps[&desktop.focused_app().unwrap()],
        App::Editor(_)
    ));

    key(&mut desktop, KeyCode::Char('q'));
    desktop.event(Event::Key(KeyEvent::new(
        KeyCode::Char('Q'),
        KeyModifiers::SHIFT,
    )));

    let id = desktop.focused_app().unwrap();
    let App::Editor(editor) = &desktop.apps[&id] else {
        panic!();
    };

    assert_eq!(editor.contents(), "qQ");
    assert!(!desktop.quit);

    key(&mut desktop, KeyCode::F(10));
    key(&mut desktop, KeyCode::Char('Q'));
    assert_eq!(desktop.menu, Some((EDITOR_MENU, 0)));
    control(&mut desktop, 'G');
    desktop.event(Event::Key(KeyEvent::new(
        KeyCode::Char('Q'),
        KeyModifiers::SHIFT,
    )));

    assert!(!desktop.quit);
    assert!(matches!(desktop.dialog, Some(Dialog::Confirm { .. })));
    key(&mut desktop, KeyCode::Char('N'));
    assert!(desktop.dialog.is_none());

    let App::Editor(editor) = &desktop.apps[&id] else {
        panic!();
    };

    assert_eq!(editor.contents(), "qQ");
}

#[test]
fn menu_letters_function_keys_and_editor_shortcuts_activate_their_actions() {
    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    settle(&mut desktop);
    key(&mut desktop, KeyCode::F(10));
    key(&mut desktop, KeyCode::Char('N'));
    assert!(matches!(desktop.dialog, Some(Dialog::Prompt { .. })));
    key(&mut desktop, KeyCode::Esc);
    key(&mut desktop, KeyCode::F(10));
    key(&mut desktop, KeyCode::F(7));
    assert!(matches!(desktop.dialog, Some(Dialog::Prompt { .. })));
    key(&mut desktop, KeyCode::Esc);

    desktop.menu = Some((2, 0));
    key(&mut desktop, KeyCode::Char('5'));
    assert_eq!(desktop.layout, Layout::Grid);
    desktop.menu = Some((3, 0));
    key(&mut desktop, KeyCode::Char('Z'));
    assert!(desktop.windows[0].maximized);

    prefix(&mut desktop, KeyCode::Char('E'));
    desktop.event(Event::Paste("saved through an open menu".into()));
    key(&mut desktop, KeyCode::F(10));
    control(&mut desktop, 's');
    assert!(matches!(desktop.dialog, Some(Dialog::File(_))));
    control(&mut desktop, 'u');
    desktop.event(Event::Paste(
        directory.0.join("menu-save.txt").display().to_string(),
    ));
    key(&mut desktop, KeyCode::Enter);
    settle_file_choice(&mut desktop);

    assert_eq!(
        fs::read_to_string(directory.0.join("menu-save.txt")).unwrap(),
        "saved through an open menu"
    );
}

#[test]
fn every_menu_has_unique_visible_mnemonics() {
    for menu in 0..=FILES_GO_MENU {
        let mut used = std::collections::BTreeSet::new();

        for (_, command) in menu_items(menu) {
            assert!(
                used.insert(command.menu_key()),
                "duplicate accelerator in menu {menu}"
            );
        }
    }
}

#[test]
fn files_start_at_sixty_percent_width_and_only_maximize_on_request() {
    let directory = TempDirectory::new();
    let area = Rect::new(0, 0, 200, 60);
    let mut desktop = commander::with_area(directory.0.clone(), false, area);
    let files = desktop.focused.unwrap();
    assert_eq!(desktop.windows[0].rect.width, 120);
    assert_eq!(desktop.windows[0].floating.width, 120);

    desktop.command(Command::Editor);
    desktop.command(Command::Editor);

    let window = desktop
        .windows
        .iter()
        .find(|window| window.id == files)
        .unwrap();

    assert_eq!(window.rect, Rect::new(0, 3, 120, 55));

    for window in desktop.windows.iter().filter(|window| window.id != files) {
        assert_eq!(window.rect.x, 120);
        assert_eq!(window.rect.width, 80);
    }

    desktop.focus(files);
    desktop.command(Command::Maximize);

    let window = desktop
        .windows
        .iter()
        .find(|window| window.id == files)
        .unwrap();

    assert_eq!(window.rect.width, 200);
    desktop.command(Command::Maximize);
    desktop.command(Command::Arrange(Layout::Floating));

    let window = desktop
        .windows
        .iter()
        .find(|window| window.id == files)
        .unwrap();

    assert_eq!(window.rect.width, 120);
}

#[test]
fn every_layout_and_overlay_renders_at_small_sizes_without_panics() {
    let directory = TempDirectory::new();
    fs::write(directory.0.join("資料 🦀.txt"), "hello").unwrap();

    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    desktop.command(Command::Editor);
    desktop.event(Event::Paste(
        "fn main() {\n    println!(\"Gridline\");\n}\n".into(),
    ));
    desktop.command(Command::Dashboard);
    settle(&mut desktop);

    for (width, height) in [(0, 0), (1, 1), (25, 9), (80, 24), (150, 50)] {
        for layout in [
            Layout::Commander,
            Layout::Editing,
            Layout::Dashboard,
            Layout::Grid,
            Layout::Floating,
        ] {
            desktop.command(Command::Arrange(layout));
            snapshot(&mut desktop, width, height);
            desktop.command(Command::SetBackground(DesktopBackground::Matrix));
            snapshot(&mut desktop, width, height);
        }

        for menu in 0..=FILES_GO_MENU {
            desktop.menu = Some((menu, 0));
            snapshot(&mut desktop, width, height);
        }

        desktop.command(Command::Help);
        snapshot(&mut desktop, width, height);
        key(&mut desktop, KeyCode::Esc);
    }

    desktop.metrics = Metrics {
        cpu: 34.0,
        memory: 1024 * 1024 * 1024,
        total: 4 * 1024 * 1024 * 1024,
        uptime: 3660,
        host: "test-host".into(),
        ..Metrics::default()
    };
    desktop.command(Command::Arrange(Layout::Dashboard));

    let screen = snapshot(&mut desktop, 150, 50);
    assert!(screen.contains("GRIDLINE"));
    assert!(screen.contains("LIVE SYSTEM TELEMETRY"));
    assert!(screen.contains("test-host"));
    assert!(screen.contains("Files"));

    for (bytes, expected) in [
        (1, "1"),
        (1024, "1.0K"),
        (1024 * 1024, "1.0M"),
        (1024 * 1024 * 1024, "1.0G"),
    ] {
        assert_eq!(ui::human_size(bytes), expected);
    }
}

#[test]
fn decorated_desktop_backgrounds_keep_the_blue_gradient_and_logo_behind_opaque_windows() {
    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(directory.0.clone(), false, Rect::new(0, 0, 120, 40));
    desktop.command(Command::Close);
    desktop.command(Command::SetBackground(DesktopBackground::Stars));

    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let buffer = terminal.backend().buffer();
    let blue = |color| match color {
        ratatui::style::Color::Rgb(red, green, blue) => {
            assert!(blue > green && green > red);

            blue
        }

        _ => panic!("expected the desktop palette"),
    };

    assert!(blue(buffer[(0, 20)].bg) > blue(buffer[(0, 3)].bg));
    assert_eq!(buffer[(0, 3)].bg, buffer[(0, 37)].bg);

    let all: String = buffer.content.iter().map(|cell| cell.symbol()).collect();
    assert!(all.contains("/ ___|"));
    assert!(all.contains("T E R M I N A L   W O R K S P A C E"));
    desktop.command(Command::SetBackground(DesktopBackground::Matrix));
    assert!(snapshot(&mut desktop, 120, 40).contains("____"));
    desktop.command(Command::Files);
    settle(&mut desktop);
    desktop.command(Command::Maximize);

    let covered = snapshot(&mut desktop, 120, 40);
    assert!(!covered.contains("T E R M I N A L   W O R K S P A C E"));
    assert!(!covered.contains("/ ___|"));
    desktop.command(Command::Close);
    desktop.command(Command::SetBackground(DesktopBackground::Stars));
    assert!(snapshot(&mut desktop, 40, 20).contains("Terminal"));
}

#[test]
fn matrix_covers_the_workspace_in_blue_and_animates_without_empty_columns_or_logo_bands() {
    use ratatui::style::Color;

    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    desktop.command(Command::Close);
    desktop.command(Command::SetBackground(DesktopBackground::Matrix));

    for (width, height) in [(40, 20), (120, 40)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| ui::render(frame, &mut desktop))
            .unwrap();

        let before = terminal.backend().buffer().clone();
        let area = geometry::workspace(Rect::new(0, 0, width, height));
        let icons = gridline::desktop::DesktopIconLayout::new(area);

        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                if icons
                    .items
                    .iter()
                    .any(|(_, rect)| rect.contains((x, y).into()))
                {
                    continue;
                }

                let cell = &before[(x, y)];
                assert!(
                    !cell.symbol().trim().is_empty(),
                    "blank Matrix cell at {x},{y}"
                );

                let Color::Rgb(red, green, blue) = cell.fg else {
                    panic!("expected blue Matrix shades")
                };

                assert!(blue > green && green > red);
                assert_eq!(ratatui::text::Line::from(cell.symbol()).width(), 1);
            }
        }

        for _ in 0..3 {
            desktop.tick();
        }

        terminal
            .draw(|frame| ui::render(frame, &mut desktop))
            .unwrap();
        assert_ne!(before, *terminal.backend().buffer());

        let after = terminal.backend().buffer();
        let mut changes = 0;

        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                assert_eq!(before[(x, y)].fg, after[(x, y)].fg);
                assert_eq!(before[(x, y)].bg, after[(x, y)].bg);
                changes += usize::from(before[(x, y)].symbol() != after[(x, y)].symbol());
            }
        }

        let cells = usize::from(area.width) * usize::from(area.height);
        assert!(changes > 0);
        assert!(
            changes * 5 < cells,
            "Matrix should retain most symbols across three seconds"
        );
    }
}

#[test]
fn padded_desktop_and_compact_files_menus_leave_titles_separate_and_show_system_information() {
    use gridline::theme;

    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        Rect::new(0, 0, HEADER_TEST_COLUMNS, HEADER_TEST_ROWS),
    );
    desktop.metrics = Metrics {
        user: "dev".into(),
        host: "machine".into(),
        os: "Linux".into(),
        cpu: 25.0,
        memory: 40,
        total: 100,
        ..Metrics::default()
    };
    settle(&mut desktop);

    let mut terminal =
        Terminal::new(TestBackend::new(HEADER_TEST_COLUMNS, HEADER_TEST_ROWS)).unwrap();
    terminal
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let buffer = terminal.backend().buffer();
    let line = |y| -> String {
        (0..HEADER_TEST_COLUMNS)
            .map(|x| buffer[(x, y)].symbol())
            .collect()
    };
    assert!(line(0).trim().is_empty());
    assert!(line(ui::HEADER_TEXT_ROW).contains("dev@machine"));
    assert!(!line(ui::HEADER_TEXT_ROW).contains("kernel"));
    assert!(line(ui::HEADER_TEXT_ROW).contains("CPU  25%"));
    assert!(line(ui::HEADER_TEXT_ROW).contains("RAM  40%"));
    assert!(line(geometry::DESKTOP_BAR_HEIGHT - 1).trim().is_empty());

    let window = &desktop.windows[0];
    let title = (window.rect.x + 2, window.rect.y);
    assert_eq!(buffer[title].symbol(), "F");
    assert_eq!(buffer[title].fg, theme::BLUE_LIGHT);

    let top_border = (window.rect.x + 12, window.rect.y);
    assert_eq!(buffer[top_border].symbol(), "─");
    assert_eq!(buffer[top_border].fg, theme::BLUE_MUTED);
    assert_eq!(buffer[top_border].bg, buffer[title].bg);
    assert_eq!(buffer[title].bg, theme::PANEL);

    let content = geometry::content(window.rect);
    assert_eq!(content.y, window.rect.y + 1);

    let menus = ui::toolbar_area(content, FILES_MENU);
    assert_eq!(menus.y, content.y);
    assert_eq!(menus.height, 1);
    assert_eq!(ui::file_panels(content)[0].y, menus.bottom());

    let button = ui::toolbar_buttons(content, FILES_MENU)[0].0;
    assert_eq!(button.height, 1);
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        button.x + 1,
        button.y,
    );

    let popup = ui::menu_rect(FILES_MENU, &desktop);
    assert_eq!(popup.y, menus.bottom());
    assert_eq!(ui::menu_body(popup).y, popup.y + 2);
    assert_eq!(desktop.menu, Some((FILES_MENU, 0)));
    key(&mut desktop, KeyCode::Esc);

    for width in 0..120 {
        let label = ui::system_label(&desktop, width);
        assert!(ratatui::text::Line::from(label.as_str()).width() <= usize::from(width));
    }

    desktop.metrics.total = 0;
    assert!(ui::system_label(&desktop, 180).contains("RAM   0%"));
}

#[test]
fn header_fields_keep_their_positions_and_local_time_has_its_own_color() {
    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        Rect::new(0, 0, HEADER_TEST_COLUMNS, HEADER_TEST_ROWS),
    );
    desktop.metrics = Metrics {
        user: "dev".into(),
        host: "machine".into(),
        os: "Linux".into(),
        total: 100,
        ..Metrics::default()
    };
    let mut terminal =
        Terminal::new(TestBackend::new(HEADER_TEST_COLUMNS, HEADER_TEST_ROWS)).unwrap();
    let mut positions = None;

    for (cpu, memory, total) in [
        (0.0, 0, 100),
        (9.0, 9, 100),
        (10.0, 10, 100),
        (99.0, 99, 100),
        (100.0, 100, 100),
        (200.0, 200, 100),
        (-1.0, 0, 100),
        (f32::NAN, 0, 0),
        (f32::INFINITY, u64::MAX, u64::MAX),
    ] {
        desktop.metrics.cpu = cpu;
        desktop.metrics.memory = memory;
        desktop.metrics.total = total;
        terminal
            .draw(|frame| ui::render(frame, &mut desktop))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let line: String = (0..HEADER_TEST_COLUMNS)
            .map(|x| buffer[(x, ui::HEADER_TEXT_ROW)].symbol())
            .collect();
        let clock = desktop.clock();
        let current = (
            ["dev@machine", "Linux", "CPU", "RAM"].map(|label| line.find(label).unwrap()),
            line.find(clock.as_str()).unwrap(),
        );

        if let Some(expected) = positions {
            assert_eq!(current, expected);
        } else {
            positions = Some(current);
        }

        assert!(!line.contains("kernel"));

        let clock_end = HEADER_TEST_COLUMNS - ui::HEADER_RIGHT_PADDING;
        let clock_start = clock_end - ratatui::text::Line::from(clock).width() as u16;

        for x in clock_start..clock_end {
            assert_eq!(buffer[(x, ui::HEADER_TEXT_ROW)].fg, gridline::theme::CLOCK);
        }

        assert_eq!(
            buffer[(clock_start - 1, ui::HEADER_TEXT_ROW)].fg,
            gridline::theme::MUTED
        );
    }

    assert!(ui::system_label(&desktop, 180).contains("RAM 100%"));

    for width in 0..160 {
        desktop.metrics.cpu = 9.0;
        desktop.metrics.memory = 9;
        desktop.metrics.total = 100;
        let first = ui::system_label(&desktop, width);
        desktop.metrics.cpu = 100.0;
        desktop.metrics.memory = 100;
        let second = ui::system_label(&desktop, width);
        assert_eq!(first.len(), second.len(), "width {width}");
        assert!(ratatui::text::Line::from(second).width() <= usize::from(width));
    }
}

fn file_dialog_row(desktop: &mut Desktop, label: &str) -> Position {
    let mut position = None;

    wait_until(|| {
        desktop.poll();

        let dialog = desktop.dialog.as_ref().expect("file dialog stays open");
        let rect = ui::dialog_rect(desktop.area, dialog);
        let mut terminal = Terminal::new(TestBackend::new(desktop.area.width, desktop.area.height)).unwrap();
        terminal.draw(|frame| ui::render(frame, desktop)).unwrap();

        let buffer = terminal.backend().buffer();
        
        position = (rect.y + 1..rect.bottom() - 1).find_map(|row| {
            let text: String = (rect.x + 1..rect.right() - 1)
                .map(|column| buffer[(column, row)].symbol())
                .collect();

            (text.trim_end().trim_start() == label).then(|| Position::new(rect.x + 2, row))
        });

        position.is_some()
    });

    position.unwrap()
}

fn click_file_dialog(desktop: &mut Desktop, position: Position) {
    mouse(
        desktop,
        MouseEventKind::Down(MouseButton::Left),
        position.x,
        position.y,
    );
    mouse(
        desktop,
        MouseEventKind::Up(MouseButton::Left),
        position.x,
        position.y,
    );
}

#[test]
fn editor_open_browses_directories_and_opens_selected_rows_with_keyboard_and_mouse() {
    let directory = TempDirectory::new();
    let folder = directory.0.join("folder");
    fs::create_dir(&folder).unwrap();
    
    fs::write(folder.join("inside.txt"), "nested document").unwrap();
    fs::write(directory.0.join("draft.txt"), "root document").unwrap();

    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    desktop.command(Command::Editor);
    let blank = desktop.focused_app().unwrap();
    
    control(&mut desktop, 'o');
    file_dialog_row(&mut desktop, "folder/");
    key(&mut desktop, KeyCode::Enter);
    file_dialog_row(&mut desktop, "inside.txt");
    key(&mut desktop, KeyCode::Backspace);

    let draft = file_dialog_row(&mut desktop, "draft.txt");
    click_file_dialog(&mut desktop, draft);
    assert_eq!(desktop.focused_app(), Some(blank));
    
    key(&mut desktop, KeyCode::Enter);
    settle_file_choice(&mut desktop);

    let opened = desktop.focused_app().unwrap();
    assert!(
        matches!(&desktop.apps[&opened], App::Editor(editor) if editor.contents() == "root document")
    );

    desktop.command(Command::Open);
    let draft = file_dialog_row(&mut desktop, "draft.txt");
    let count = desktop.apps.len();
    
    click_file_dialog(&mut desktop, draft);
    click_file_dialog(&mut desktop, draft);
    settle_file_choice(&mut desktop);
    
    assert_eq!(desktop.focused_app(), Some(opened));
    assert_eq!(desktop.apps.len(), count);
}

#[test]
fn editor_save_as_creates_a_new_file_and_confirms_replacing_a_selected_file() {
    let directory = TempDirectory::new();
    let existing = directory.0.join("existing.txt");
    fs::write(&existing, "keep until confirmed").unwrap();

    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    
    desktop.command(Command::Editor);
    desktop.event(Event::Paste("new document".into()));

    control(&mut desktop, 's');
    file_dialog_row(&mut desktop, "existing.txt");
    desktop.event(Event::Paste("資料.txt\nignored".into()));
    key(&mut desktop, KeyCode::Enter);
    settle_file_choice(&mut desktop);
    
    let created = directory.0.join("資料.txt");
    assert_eq!(fs::read_to_string(&created).unwrap(), "new document");

    for confirm in [false, true] {
        desktop.event(Event::Key(KeyEvent::new(
            KeyCode::Char('S'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        )));
        
        let row = file_dialog_row(&mut desktop, "existing.txt");
        click_file_dialog(&mut desktop, row);
        
        let dialog = desktop.dialog.as_ref().unwrap();
        let rect = ui::dialog_rect(desktop.area, dialog);
        let (button, _) = ui::dialog_buttons(rect, dialog)
            .into_iter()
            .find(|(_, accept)| *accept)
            .unwrap();
        
        click_file_dialog(&mut desktop, Position::new(button.x, button.y));
        wait_until(|| {
            desktop.poll();

            matches!(desktop.dialog, Some(Dialog::Confirm { .. }))
        });
        
        assert_eq!(
            fs::read_to_string(&existing).unwrap(),
            "keep until confirmed"
        );

        if confirm {
            key(&mut desktop, KeyCode::Char('y'));
        } else {
            key(&mut desktop, KeyCode::Enter);
            assert_eq!(
                fs::read_to_string(&existing).unwrap(),
                "keep until confirmed"
            );
        }

        settle(&mut desktop);
    }

    assert_eq!(fs::read_to_string(&existing).unwrap(), "new document");
    assert_eq!(fs::read_to_string(created).unwrap(), "new document");
    
    let id = desktop.focused_app().unwrap();
    
    assert!(
        matches!(&desktop.apps[&id], App::Editor(editor) if editor.path.as_ref() == Some(&existing) && !editor.dirty())
    );

    desktop.command(Command::NewDocument);
    desktop.event(Event::Paste("another buffer".into()));
    desktop.command(Command::SaveAs);
    
    let row = file_dialog_row(&mut desktop, "existing.txt");
    
    click_file_dialog(&mut desktop, row);
    key(&mut desktop, KeyCode::Enter);
    wait_until(|| {
        desktop.poll();
        snapshot(&mut desktop, 95, 24).contains("This file is open in another editor")
    });
    key(&mut desktop, KeyCode::Esc);
    
    assert_eq!(fs::read_to_string(existing).unwrap(), "new document");
}

#[test]
fn editor_file_dialog_keeps_the_list_usable_after_a_failed_path() {
    let directory = TempDirectory::new();
    
    for index in 0..25 {
        fs::write(directory.0.join(format!("file-{index:02}.txt")), "contents").unwrap();
    }

    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    
    desktop.command(Command::Editor);
    control(&mut desktop, 'o');
    file_dialog_row(&mut desktop, "file-00.txt");
    key(&mut desktop, KeyCode::Tab);
    desktop.event(Event::Paste("missing.txt".into()));
    key(&mut desktop, KeyCode::Enter);
    
    wait_until(|| {
        desktop.poll();
        snapshot(&mut desktop, 95, 24).contains("No such file")
    });

    key(&mut desktop, KeyCode::Tab);
    key(&mut desktop, KeyCode::PageDown);
    key(&mut desktop, KeyCode::End);
    let last = file_dialog_row(&mut desktop, "file-24.txt");

    mouse(&mut desktop, MouseEventKind::ScrollUp, last.x, last.y);
    key(&mut desktop, KeyCode::Enter);
    settle_file_choice(&mut desktop);

    let id = desktop.focused_app().unwrap();
    let expected = directory.0.join("file-23.txt");
    
    assert!(
        matches!(&desktop.apps[&id], App::Editor(editor) if editor.path.as_ref() == Some(&expected))
    );

    desktop.command(Command::Open);
    for (width, height) in [(1, 1), (6, 4), (15, 7), (15, 10)] {
        snapshot(&mut desktop, width, height);
    }

    key(&mut desktop, KeyCode::Esc);
    assert!(desktop.dialog.is_none());
}
