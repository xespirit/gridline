use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;

use super::{App, AppId, Command, Desktop};

const ITEM_OPERATIONS: [(&str, Command); 3] = [
    ("Copy to other pane         F5", Command::CopyFile),
    ("Move to other pane         F6", Command::MoveFile),
    ("Delete                     F8", Command::Delete),
];
const GROUP_OPERATIONS: [(&str, Command); 3] = [
    ("Copy selected to other pane", Command::CopyFile),
    ("Move selected to other pane", Command::MoveFile),
    ("Delete selected", Command::Delete),
];
const DROP_OPERATIONS: [(&str, Command); 3] = [
    ("Copy here", Command::CopyFile),
    ("Move here", Command::MoveFile),
    ("Cancel / Esc", Command::CancelDrop),
];

pub struct FileContextMenu {
    pub app: AppId,
    pub pane: usize,
    pub target: FileContextTarget,
    pub targets: Vec<PathBuf>,
    pub anchor: Position,
    pub selected: usize,
    pub items: Vec<(&'static str, Command)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileContextTarget {
    Entry(PathBuf),
    Directory(PathBuf),
    Drop(PathBuf),
}

impl Desktop {
    pub(super) fn open_drop_context(
        &mut self,
        app: AppId,
        pane: usize,
        targets: Vec<PathBuf>,
        directory: PathBuf,
        anchor: Position,
    ) {
        self.context_menu = Some(FileContextMenu {
            app,
            pane,
            target: FileContextTarget::Drop(directory),
            targets,
            anchor,
            selected: 0,
            items: DROP_OPERATIONS.to_vec(),
        });
    }

    pub fn open_directory_context(&mut self, app: AppId, pane: usize, anchor: Position) {
        let Some(App::Files(files)) = self.apps.get_mut(&app) else {
            return;
        };

        if files.busy || files.panels[pane].loading {
            return;
        }

        files.clear_click();
        files.active = pane;
        self.menu = None;
        self.prefix = false;
        self.context_menu = Some(FileContextMenu {
            app,
            pane,
            target: FileContextTarget::Directory(files.panels[pane].path.clone()),
            targets: Vec::new(),
            anchor,
            selected: 0,
            items: vec![
                ("New file", Command::NewFile),
                ("New directory              F7", Command::Mkdir),
                ("Icons view", Command::Icons),
                ("Details view", Command::Details),
                ("Show/hide hidden files", Command::HiddenFiles),
                ("Refresh                    F2", Command::Refresh),
                ("Open terminal here", Command::TerminalHere),
                ("Floating terminal here", Command::FloatingTerminalHere),
            ],
        });
    }

    pub fn open_file_context(&mut self, app: AppId, pane: usize, anchor: Position) {
        let Some(App::Files(files)) = self.apps.get_mut(&app) else {
            return;
        };

        files.clear_click();
        files.active = pane;

        let panel = &mut files.panels[pane];

        if files.busy || panel.loading {
            return;
        }

        if let Some(index) = panel.selection.selected()
            && !panel.is_selected(index)
        {
            panel.select_index(Some(index), KeyModifiers::NONE);
        }

        let Some(entry) = panel.selected() else {
            return;
        };

        let multiple = panel.selection_count() > 1;
        let mut items = Vec::new();

        if !multiple {
            items.push(("Open                    Enter", Command::OpenSelected));

            if entry.executable {
                items.push(("Run in new window", Command::RunFile));
            }

            if !entry.directory {
                items.push(("Edit                       F4", Command::EditFile));
            }
        }

        if panel.selection_count() > 0 {
            items.extend_from_slice(if multiple {
                &GROUP_OPERATIONS
            } else {
                &ITEM_OPERATIONS
            });
        }

        items.push(("Open terminal here", Command::TerminalHere));
        items.push(("Floating terminal here", Command::FloatingTerminalHere));
        self.menu = None;
        self.prefix = false;
        self.context_menu = Some(FileContextMenu {
            app,
            pane,
            target: FileContextTarget::Entry(entry.path.clone()),
            targets: panel
                .selected_entries()
                .map(|entry| entry.path.clone())
                .collect(),
            anchor,
            selected: 0,
            items,
        });
    }

    fn run_context_action(&mut self, command: Command) {
        let Some(context) = self.context_menu.take() else {
            return;
        };

        if command == Command::CancelDrop {
            return;
        }

        let window = self
            .windows
            .iter()
            .find(|window| window.app == context.app)
            .map(|window| window.id);

        let Some(window) = window else {
            return;
        };

        self.focus(window);

        let Some(App::Files(files)) = self.apps.get_mut(&context.app) else {
            return;
        };

        let panel = &mut files.panels[context.pane];
        let index = match &context.target {
            FileContextTarget::Entry(path) => {
                panel.entries.iter().position(|entry| &entry.path == path)
            }

            FileContextTarget::Directory(_) | FileContextTarget::Drop(_) => None,
        };

        let valid = match &context.target {
            FileContextTarget::Entry(_) => {
                index.is_some()
                    && panel
                        .selected_entries()
                        .map(|entry| &entry.path)
                        .eq(context.targets.iter())
            }

            FileContextTarget::Directory(path) => &panel.path == path,
            FileContextTarget::Drop(_) => panel
                .selected_entries()
                .map(|entry| &entry.path)
                .eq(context.targets.iter()),
        };

        if panel.loading || files.busy || !valid {
            self.notice = "The selected item changed. Open its menu again.".into();

            return;
        }

        if let FileContextTarget::Drop(destination) = context.target {
            self.request_file_transfer(
                context.app,
                context.pane,
                context.targets,
                destination,
                command == Command::MoveFile,
            );

            return;
        }

        files.active = context.pane;

        if index.is_some() {
            panel.selection.select(index);
        } else {
            panel.select_index(None, KeyModifiers::NONE);
        }

        self.command(command);
    }

    pub(super) fn context_key(&mut self, key: KeyEvent) -> bool {
        if self.context_menu.is_some() && key.modifiers.contains(KeyModifiers::ALT) {
            self.context_menu = None;

            return false;
        }

        if self.context_menu.is_some() && key.modifiers.contains(KeyModifiers::CONTROL) {
            if key.code == KeyCode::Char('g') {
                self.context_menu = None;

                return false;
            }

            return true;
        }

        let Some(context) = &mut self.context_menu else {
            return false;
        };

        let count = context.items.len();
        let mut action = None;

        match key.code {
            KeyCode::Esc => self.context_menu = None,
            KeyCode::Up => context.selected = (context.selected + count - 1) % count,
            KeyCode::Down => context.selected = (context.selected + 1) % count,
            KeyCode::Home => context.selected = 0,
            KeyCode::End => context.selected = count - 1,
            KeyCode::Enter => action = Some(context.items[context.selected].1),
            KeyCode::Char('q' | 'Q') => action = Some(Command::Quit),
            code => {
                action = context.items.iter().find_map(|(_, command)| {
                    let matches = match code {
                        KeyCode::Char(character) => {
                            character.eq_ignore_ascii_case(&command.menu_key())
                        }

                        KeyCode::F(3) | KeyCode::F(4) => *command == Command::EditFile,
                        KeyCode::F(5) => *command == Command::CopyFile,
                        KeyCode::F(2) => *command == Command::Refresh,
                        KeyCode::F(7) => *command == Command::Mkdir,
                        KeyCode::F(6) => *command == Command::MoveFile,
                        KeyCode::F(8) => *command == Command::Delete,
                        _ => false,
                    };

                    matches.then_some(*command)
                });
            }
        }

        if let Some(command) = action {
            if command == Command::Quit {
                self.command(command);
            } else {
                self.run_context_action(command);
            }
        }

        true
    }

    pub(super) fn context_mouse(&mut self, mouse: MouseEvent) -> bool {
        let Some(context) = &mut self.context_menu else {
            return false;
        };

        let rect = crate::ui::context_menu_rect(self.area, context);
        let point = Position::new(mouse.column, mouse.row);
        let inside = rect.contains(point);
        let down = matches!(mouse.kind, MouseEventKind::Down(_));
        let body = crate::ui::menu_body(rect);
        let row = usize::from(mouse.row.saturating_sub(body.y));
        let first = crate::ui::context_first(context, rect);
        let item = body
            .contains(point)
            .then_some(first + row)
            .filter(|index| *index < context.items.len());

        if !inside && down {
            self.context_menu = None;

            return mouse.kind != MouseEventKind::Down(MouseButton::Right);
        }

        if let Some(index) = item {
            context.selected = index;

            if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
                let command = context.items[index].1;
                self.run_context_action(command);
            }
        }

        true
    }
}
