use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

use crossterm::event::KeyModifiers;
use ratatui::layout::{Position, Rect};

use crate::{
    background::DesktopBackground,
    editor::Editor,
    files::{Files, Operation},
    geometry::{self, Layout},
    terminal::TerminalSession,
};

mod commands;
mod context;
mod file_dialog;
mod file_drag;
mod file_mouse;
mod file_transfer;
mod input;
mod launcher;
mod pointer;
mod resize;
mod terminal;
mod time;

pub use terminal::{TERMINAL_ACTIONS, TerminalContextMenu};

pub use context::{FileContextMenu, FileContextTarget};
pub use file_dialog::FileDialog;
pub use launcher::{DesktopIconLayout, DesktopLauncher};
pub use pointer::PointerShape;
use resize::{Drag, KeyboardResize, TiledArrangement};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct AppId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowId(pub u64);

pub enum App {
    Files(Box<Files>),
    Editor(Box<Editor>),
    Terminal(Box<TerminalSession>),
    Dashboard,
}

impl App {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Files(_) => "Files",
            Self::Editor(_) => "Editor",
            Self::Terminal(_) => "Terminal",
            Self::Dashboard => "System",
        }
    }

    pub fn action_menu(&self) -> Option<usize> {
        match self {
            Self::Files(_) => Some(FILES_MENU),
            Self::Editor(_) => Some(EDITOR_MENU),
            _ => None,
        }
    }

    pub fn title(&self) -> String {
        match self {
            Self::Files(files) => format!("Files · {}", files.panels[files.active].path.display()),
            Self::Editor(editor) => format!(
                "Editor · {}{}",
                editor
                    .path
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "untitled".into()),
                if editor.dirty() { " ●" } else { "" }
            ),

            Self::Terminal(terminal) => format!("{} · {}", terminal.label, terminal.status),
            Self::Dashboard => "System · live telemetry".into(),
        }
    }

    fn busy(&self) -> bool {
        match self {
            Self::Files(files) => files.busy,
            Self::Editor(editor) => editor.saving || editor.loading,
            _ => false,
        }
    }

    fn dirty(&self) -> bool {
        matches!(self, Self::Editor(editor) if editor.dirty())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    Tiled,
    Floating,
}

pub struct Window {
    pub id: WindowId,
    pub app: AppId,
    pub rect: Rect,
    pub floating: Rect,
    pub placement: Placement,
    pub minimized: bool,
    pub maximized: bool,
}

impl Window {
    pub fn is_floating(&self, layout: Layout) -> bool {
        self.placement == Placement::Floating || layout == Layout::Floating
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Files,
    Editor,
    Terminal,
    FloatingTerminal,
    Dashboard,
    Open,
    OpenSelected,
    EditFile,
    NewFile,
    NewDocument,
    EditorStart,
    EditorEnd,
    Find,
    FindNext,
    FindPrevious,
    Replace,
    RunFile,
    TerminalHere,
    FloatingTerminalHere,
    Icons,
    Details,
    HiddenFiles,
    GoParent,
    GoHome,
    GoLocation,
    Save,
    SaveAs,
    CopyFile,
    MoveFile,
    CancelDrop,
    Mkdir,
    Delete,
    Refresh,
    SetBackground(DesktopBackground),
    Arrange(Layout),
    Next,
    Minimize,
    MinimizeAll,
    Restore,
    Maximize,
    Resize,
    Close,
    Help,
    Quit,
    Undo,
    Redo,
    Cut,
    CopyText,
    PasteText,
    TerminalCopy,
    TerminalPaste,
}

pub const MENUS: &[&str] = &["Apps", "Desktop", "Layout", "Window", "Help"];
pub const APPS_MENU: usize = 0;
pub const DESKTOP_MENU: usize = 1;
pub const LAYOUT_MENU: usize = 2;
pub const DEFAULT_DESKTOP_AREA: Rect = Rect::new(0, 0, 120, 40);
pub const FILES_MENU: usize = 5;
pub const EDITOR_MENU: usize = 6;
pub const HELP_MENU: usize = 4;
pub const FILES_EDIT_MENU: usize = 7;
pub const FILES_VIEW_MENU: usize = 8;
pub const FILES_GO_MENU: usize = 9;
pub const EDITOR_EDIT_MENU: usize = 10;
pub const EDITOR_VIEW_MENU: usize = 11;
pub const FILE_MENUS: &[(&str, usize)] = &[
    ("File", FILES_MENU),
    ("Edit", FILES_EDIT_MENU),
    ("View", FILES_VIEW_MENU),
    ("Go", FILES_GO_MENU),
];
pub const EDITOR_MENUS: &[(&str, usize)] = &[
    ("File", EDITOR_MENU),
    ("Edit", EDITOR_EDIT_MENU),
    ("View", EDITOR_VIEW_MENU),
];

pub fn app_menus(menu: usize) -> Option<&'static [(&'static str, usize)]> {
    [FILE_MENUS, EDITOR_MENUS]
        .into_iter()
        .find(|menus| menus.iter().any(|(_, index)| *index == menu))
}

impl Command {
    pub fn menu_key(self) -> char {
        match self {
            Self::Terminal => 't',
            Self::TerminalHere => 't',
            Self::FloatingTerminal | Self::FloatingTerminalHere => 'w',
            Self::RunFile => 'r',
            Self::Files => 'f',
            Self::NewFile => 'f',
            Self::NewDocument => 'n',
            Self::EditorStart => 'b',
            Self::EditorEnd => 'e',
            Self::Find => 'f',
            Self::FindNext => 'n',
            Self::FindPrevious => 'b',
            Self::Replace => 'l',
            Self::Editor => 'e',
            Self::Dashboard | Self::Delete | Self::Details => 'd',
            Self::Quit => 'q',
            Self::SetBackground(background) => background.menu_key(),
            Self::Minimize | Self::MoveFile => 'm',
            Self::MinimizeAll => 'a',
            Self::Arrange(layout) => match layout {
                Layout::Commander => 'c',
                Layout::Editing => 'e',
                Layout::Dashboard => 'd',
                Layout::Floating => 'f',
                Layout::Grid => 'g',
            },

            Self::Next | Self::Mkdir => 'n',
            Self::Restore | Self::Refresh | Self::Redo => 'r',
            Self::Maximize => 'z',
            Self::Close | Self::CopyFile | Self::CopyText => 'c',
            Self::TerminalCopy => 'c',
            Self::TerminalPaste => 'p',
            Self::Help | Self::GoHome | Self::HiddenFiles => 'h',
            Self::Open | Self::OpenSelected => 'o',
            Self::EditFile => 'e',
            Self::Icons => 'i',
            Self::GoParent => 'p',
            Self::GoLocation => 'l',
            Self::Save | Self::Resize => 's',
            Self::SaveAs => 'a',
            Self::Undo => 'u',
            Self::Cut => 'x',
            Self::CancelDrop => 'a',
            Self::PasteText => 'p',
        }
    }
}

pub fn menu_items(index: usize) -> Vec<(&'static str, Command)> {
    use Command::*;

    match index {
        APPS_MENU => vec![
            ("Terminal", Terminal),
            ("Floating terminal", FloatingTerminal),
            ("File manager", Files),
            ("Text Editor", Editor),
            ("System dashboard", Dashboard),
            ("Quit desktop", Quit),
        ],

        DESKTOP_MENU => DesktopBackground::ALL
            .into_iter()
            .map(|background| (background.name(), SetBackground(background)))
            .collect(),

        LAYOUT_MENU => vec![
            ("Floating desktop", Arrange(Layout::Floating)),
            ("Commander", Arrange(Layout::Commander)),
            ("Editing", Arrange(Layout::Editing)),
            ("Dashboard", Arrange(Layout::Dashboard)),
            ("Grid", Arrange(Layout::Grid)),
        ],

        3 => vec![
            ("Next window", Next),
            ("Minimize", Minimize),
            ("Minimize all", MinimizeAll),
            ("Restore all", Restore),
            ("Maximize / restore", Maximize),
            ("Resize window", Resize),
            ("Close window", Close),
        ],

        HELP_MENU => vec![("Shortcuts / about", Help)],
        FILES_MENU => vec![
            ("Open selected      Enter", OpenSelected),
            ("New file          Ctrl+N", NewFile),
            ("New directory         F7", Mkdir),
            ("Delete                F8", Delete),
            ("Close Files", Close),
            ("Exit desktop           Q", Quit),
        ],

        FILES_EDIT_MENU => vec![
            ("Edit selected         F4", EditFile),
            ("Copy file             F5", CopyFile),
            ("Move file             F6", MoveFile),
        ],

        FILES_VIEW_MENU => vec![
            ("Icons             Ctrl+2", Icons),
            ("Details           Ctrl+1", Details),
            ("Refresh               F2", Refresh),
            ("Show hidden files", HiddenFiles),
        ],

        FILES_GO_MENU => vec![
            ("Parent         Backspace", GoParent),
            ("Home directory", GoHome),
            ("Location…         Ctrl+L", GoLocation),
            ("Open terminal here", Terminal),
            ("Floating terminal here", FloatingTerminal),
        ],

        EDITOR_MENU => vec![
            ("New                 Ctrl+N", NewDocument),
            ("Open file…         Ctrl+O", Open),
            ("Save               Ctrl+S", Save),
            ("Save as…     Ctrl+Shift+S", SaveAs),
            ("Close editor", Close),
        ],

        EDITOR_EDIT_MENU => vec![
            ("Undo               Ctrl+Z", Undo),
            ("Redo               Ctrl+Y", Redo),
            ("Cut                Ctrl+X", Cut),
            ("Copy               Ctrl+C", CopyText),
            ("Paste              Ctrl+V", PasteText),
            ("Find…              Ctrl+F", Find),
            ("Find next              F3", FindNext),
            ("Find previous    Shift+F3", FindPrevious),
            ("Replace…           Ctrl+H", Replace),
        ],

        EDITOR_VIEW_MENU => vec![
            ("Beginning        Ctrl+Home", EditorStart),
            ("End               Ctrl+End", EditorEnd),
        ],

        _ => Vec::new(),
    }
}

pub enum Confirm {
    Quit,
    Close(WindowId),
    Operation(AppId, Operation),
    OverwriteEditor(AppId, PathBuf),
}
pub enum Prompt {
    CreateFile {
        app: AppId,
        pane: usize,
        directory: PathBuf,
    },
    Mkdir(AppId),
    Directory(AppId),
}
pub enum Dialog {
    Help,
    Confirm {
        message: String,
        action: Confirm,
    },
    Prompt {
        title: String,
        value: String,
        action: Prompt,
    },
    File(Box<FileDialog>),
}

#[derive(Clone, Default)]
pub struct Metrics {
    pub cpu: f32,
    pub memory: u64,
    pub total: u64,
    pub uptime: u64,
    pub host: String,
    pub user: String,
    pub os: String,
}

pub struct Desktop {
    pub apps: BTreeMap<AppId, App>,
    pub windows: Vec<Window>,
    pub focused: Option<WindowId>,
    pub layout: Layout,
    pub area: Rect,
    pub menu: Option<(usize, usize)>,
    pub dialog: Option<Dialog>,
    pub dialog_accept: bool,
    pub context_menu: Option<FileContextMenu>,
    pub terminal_menu: Option<TerminalContextMenu>,
    pub clipboard: crate::clipboard::Clipboard,
    pub notice: String,
    pub background: DesktopBackground,
    pub desktop_selection: Option<DesktopLauncher>,
    pub tick: u64,
    pub quit: bool,
    pub metrics: Metrics,
    pub prefix: bool,
    pub pointer: Option<Position>,
    pub pointer_modifiers: KeyModifiers,
    cwd: PathBuf,
    next_id: u64,
    base_focus: Option<WindowId>,
    desktop_click: Option<(DesktopLauncher, Instant)>,
    drag: Option<Drag>,
    file_scroll_drag: Option<file_mouse::FileScrollDrag>,
    file_drag: Option<file_drag::FileDrag>,
    resizing: Option<KeyboardResize>,
    tiled_arrangements: Vec<TiledArrangement>,
    metrics_rx: Option<Receiver<Metrics>>,
    clock_text: String,
}

impl Desktop {
    pub fn command_enabled(&self, command: Command) -> bool {
        let focused = self
            .windows
            .iter()
            .find(|window| Some(window.id) == self.focused && !window.minimized);

        match command {
            Command::Next => self
                .windows
                .iter()
                .any(|window| Some(window.id) != self.focused || window.minimized),
            Command::Restore => self.windows.iter().any(|window| window.minimized),
            Command::MinimizeAll => self.windows.iter().any(|window| !window.minimized),
            Command::Minimize | Command::Maximize => focused.is_some(),
            Command::Resize => focused.is_some() && !self.is_resizing(),
            Command::Close => focused
                .and_then(|window| self.apps.get(&window.app))
                .is_some_and(|app| !app.busy()),
            _ => {
                !matches!(
                    command,
                    Command::Save
                        | Command::SaveAs
                        | Command::Undo
                        | Command::Redo
                        | Command::Cut
                        | Command::CopyText
                        | Command::PasteText
                        | Command::Find
                        | Command::FindNext
                        | Command::FindPrevious
                        | Command::Replace
                ) || !self.focused_app().is_some_and(
                    |id| matches!(&self.apps[&id], App::Editor(editor) if editor.read_only()),
                )
            }
        }
    }

    pub fn new(cwd: PathBuf, collect_metrics: bool) -> Self {
        Self::with_area(cwd, collect_metrics, DEFAULT_DESKTOP_AREA)
    }

    pub fn with_area(cwd: PathBuf, collect_metrics: bool, area: Rect) -> Self {
        let mut desktop = Self {
            apps: BTreeMap::new(),
            windows: Vec::new(),
            focused: None,
            layout: Layout::default(),
            area,
            menu: None,
            dialog: None,
            dialog_accept: false,
            context_menu: None,
            terminal_menu: None,
            clipboard: crate::clipboard::Clipboard::default(),
            notice: "Ready".into(),
            background: DesktopBackground::default(),
            desktop_selection: None,
            tick: 0,
            quit: false,
            metrics: Metrics::default(),
            prefix: false,
            pointer: None,
            pointer_modifiers: KeyModifiers::NONE,
            cwd,
            next_id: 0,
            base_focus: None,
            desktop_click: None,
            drag: None,
            file_scroll_drag: None,
            file_drag: None,
            resizing: None,
            tiled_arrangements: Vec::new(),
            metrics_rx: None,
            clock_text: time::current_clock(),
        };

        if collect_metrics {
            desktop.start_metrics();
        }

        desktop
    }

    fn start_metrics(&mut self) {
        let (sender, receiver) = mpsc::sync_channel(1);
        self.metrics_rx = Some(receiver);

        thread::spawn(move || {
            let mut system = sysinfo::System::new();
            let host = sysinfo::System::host_name().unwrap_or_else(|| "localhost".into());
            let user = std::env::var("USER")
                .ok()
                .filter(|value| !value.is_empty())
                .or_else(|| {
                    std::env::var("LOGNAME")
                        .ok()
                        .filter(|value| !value.is_empty())
                })
                .unwrap_or_else(local_username);

            let os = sysinfo::System::name().unwrap_or_else(|| std::env::consts::OS.into());

            loop {
                system.refresh_cpu_usage();
                system.refresh_memory();

                let metrics = Metrics {
                    cpu: system.global_cpu_usage(),
                    memory: system.used_memory(),
                    total: system.total_memory(),
                    uptime: sysinfo::System::uptime(),
                    host: host.clone(),
                    user: user.clone(),
                    os: os.clone(),
                };

                if sender.send(metrics).is_err() {
                    break;
                }

                thread::sleep(Duration::from_secs(1));
            }
        });
    }

    pub fn add(&mut self, app: App) -> WindowId {
        self.add_window(app, Placement::Tiled)
    }

    pub fn add_floating(&mut self, app: App) -> WindowId {
        self.add_window(app, Placement::Floating)
    }

    fn add_window(&mut self, app: App, placement: Placement) -> WindowId {
        self.next_id += 1;

        let id = WindowId(self.next_id);
        let app_id = AppId(self.next_id);
        self.apps.insert(app_id, app);

        let area = geometry::workspace(self.area);
        let mut floating = if placement == Placement::Floating {
            geometry::centered(area)
        } else {
            geometry::cascade(area, self.windows.len())
        };

        if placement == Placement::Tiled && matches!(self.apps[&app_id], App::Files(_)) {
            floating.width = geometry::commander_width(area);
            floating = geometry::clamp(floating, area);
        }

        self.windows.push(Window {
            id,
            app: app_id,
            rect: floating,
            floating,
            placement,
            minimized: false,
            maximized: false,
        });
        self.focused = Some(id);
        self.reflow();

        id
    }

    pub fn focused_app(&self) -> Option<AppId> {
        self.windows
            .iter()
            .find(|window| Some(window.id) == self.focused)
            .map(|window| window.app)
    }

    fn clear_clicks(&mut self) {
        self.desktop_click = None;

        for app in self.apps.values_mut() {
            if let App::Files(files) = app {
                files.clear_click();
            }
        }
    }

    pub fn focus(&mut self, id: WindowId) {
        if self.focused != Some(id) {
            self.file_scroll_drag = None;
            self.file_drag = None;
            self.context_menu = None;
            self.terminal_menu = None;
            self.clear_clicks();
        }

        if let Some(index) = self.windows.iter().position(|window| window.id == id) {
            self.windows[index].minimized = false;
            self.focused = Some(id);

            if self.windows[index].is_floating(self.layout) {
                let window = self.windows.remove(index);
                self.windows.push(window);
            }

            self.reflow();
        }
    }

    pub fn resize(&mut self, area: Rect) {
        if self.area == area {
            return;
        }

        if self.drag.take().is_some() {
            self.notice = "Window adjustment ended after terminal resize".into();
        }

        self.file_scroll_drag = None;
        self.file_drag = None;
        self.clear_clicks();
        self.context_menu = None;
        self.terminal_menu = None;
        self.area = area;
        self.reflow();
    }

    pub fn visible(&self) -> Vec<WindowId> {
        let visible: Vec<_> = self
            .windows
            .iter()
            .filter(|window| !window.minimized)
            .map(|window| window.id)
            .collect();

        if let Some(focused) = self.focused
            && (self.area.width < 70
                || self.area.height < 20
                || self.windows.iter().any(|window| {
                    window.id == focused && window.maximized && window.is_floating(self.layout)
                }))
        {
            return visible.into_iter().filter(|id| *id == focused).collect();
        }

        if self.layout == Layout::Floating {
            return visible;
        }

        let tiled: Vec<_> = self
            .windows
            .iter()
            .filter(|window| !window.minimized && window.placement == Placement::Tiled)
            .map(|window| window.id)
            .collect();

        let area = geometry::workspace(self.area);
        let crowded = self.tiled_rectangles(area, &tiled).iter().any(|rect| {
            rect.width < geometry::MIN_WINDOW_WIDTH || rect.height < geometry::MIN_WINDOW_HEIGHT
        });

        let base = self
            .focused
            .filter(|id| tiled.contains(id))
            .or(self.base_focus.filter(|id| tiled.contains(id)))
            .or_else(|| tiled.last().copied());

        let maximized = self
            .windows
            .iter()
            .any(|window| Some(window.id) == base && window.maximized);

        if crowded || maximized {
            return visible
                .into_iter()
                .filter(|id| Some(*id) == base || !tiled.contains(id))
                .collect();
        }

        visible
    }

    pub fn reflow(&mut self) {
        let area = geometry::workspace(self.area);

        if self.layout != Layout::Floating {
            self.windows
                .sort_by_key(|window| window.placement == Placement::Floating);
        }

        if self
            .windows
            .iter()
            .any(|window| Some(window.id) == self.focused && window.placement == Placement::Tiled)
        {
            self.base_focus = self.focused;
        }

        let visible = self.visible();
        let mut ordered: Vec<_> = self
            .windows
            .iter()
            .filter(|window| visible.contains(&window.id) && !window.is_floating(self.layout))
            .map(|window| window.id)
            .collect();

        let tiled_count = self
            .windows
            .iter()
            .filter(|window| !window.minimized && !window.is_floating(self.layout))
            .count();

        if self.layout != Layout::Floating && self.layout != Layout::Grid {
            ordered.sort_by_key(|id| {
                let window = self
                    .windows
                    .iter()
                    .find(|window| window.id == *id)
                    .expect("visible window");

                match (&self.apps[&window.app], self.layout) {
                    (App::Files(_), Layout::Commander | Layout::Editing)
                    | (App::Dashboard, Layout::Dashboard) => 0,

                    (App::Editor(_), Layout::Editing) => 1,
                    _ => 2,
                }
            });
        }

        let rectangles = self.tiled_rectangles(area, &ordered);
        let base = self
            .focused
            .filter(|id| ordered.contains(id))
            .or(self.base_focus.filter(|id| ordered.contains(id)));

        for window in &mut self.windows {
            if !visible.contains(&window.id) {
                continue;
            }

            let floating = window.is_floating(self.layout);
            let zoomed = !floating && ordered.len() == 1 && tiled_count > 1;
            let maximized = window.maximized
                && (Some(window.id) == self.focused || !floating && Some(window.id) == base);

            if self.area.width < 70 || self.area.height < 20 || maximized || zoomed {
                window.rect = area;
            } else if floating {
                window.rect = geometry::clamp(window.floating, area);
            } else {
                let index = ordered
                    .iter()
                    .position(|id| *id == window.id)
                    .expect("tiled window");

                window.rect = rectangles[index];
            }

            let content = geometry::content(window.rect);

            if let Some(App::Terminal(terminal)) = self.apps.get_mut(&window.app)
                && let Err(error) = terminal.resize(content.height, content.width)
            {
                self.notice = format!("Cannot resize terminal: {error:#}");
            }
        }
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = self.poll_file_dialog();
        changed |= self.poll_clipboard();
        let mut written = Vec::new();

        for (id, app) in &mut self.apps {
            match app {
                App::Files(files) => {
                    let (update, notice) = files.poll();
                    changed |= update;
                    written.extend(files.take_written_path().map(|path| (*id, path)));

                    if let Some(notice) = notice {
                        self.notice = notice;
                    }
                }

                App::Editor(editor) => {
                    let (update, notice) = editor.poll();
                    changed |= update;
                    written.extend(editor.take_written_path().map(|path| (*id, path)));

                    if let Some(notice) = notice {
                        self.notice = notice;
                    }
                }

                App::Terminal(terminal) => match terminal.poll() {
                    Ok(update) => changed |= update,
                    Err(error) => {
                        self.notice = format!("Terminal error: {error:#}");
                        changed = true;
                    }
                },

                App::Dashboard => {}
            }
        }

        for (writer, path) in written {
            if let Some(directory) = path.parent() {
                for (id, app) in &mut self.apps {
                    if *id != writer
                        && let App::Files(files) = app
                    {
                        files.refresh_directory(directory);
                    }
                }
            }
        }

        if let Some(receiver) = &self.metrics_rx {
            while let Ok(metrics) = receiver.try_recv() {
                self.metrics = metrics;
                changed = true;
            }
        }

        changed
    }

    pub fn tick(&mut self) {
        self.tick = self.tick.wrapping_add(1);
        self.clock_text = time::current_clock();
    }

    pub fn clock(&self) -> String {
        self.clock_text.clone()
    }

    fn directory(&self) -> PathBuf {
        self.focused_app()
            .and_then(|id| match &self.apps[&id] {
                App::Files(files) => Some(files.panels[files.active].path.clone()),
                App::Editor(editor) => editor
                    .path
                    .as_ref()
                    .and_then(|path| path.parent().map(ToOwned::to_owned)),

                _ => None,
            })
            .unwrap_or_else(|| self.cwd.clone())
    }

    fn close(&mut self, id: WindowId) {
        if let Some(index) = self.windows.iter().position(|window| window.id == id) {
            let window = self.windows.remove(index);
            self.apps.remove(&window.app);
            self.focused = self
                .windows
                .iter()
                .rev()
                .find(|window| !window.minimized)
                .map(|window| window.id);
            self.reflow();
        }
    }
}

fn local_username() -> String {
    #[cfg(unix)]
    {
        use std::{ffi::CStr, mem::MaybeUninit, ptr};

        let mut storage = [0u8; 16_384];
        let mut record = MaybeUninit::<libc::passwd>::uninit();
        let mut found = ptr::null_mut();
        // This runs once in the telemetry worker; NSS lookup never blocks input.
        let result = unsafe {
            libc::getpwuid_r(
                libc::geteuid(),
                record.as_mut_ptr(),
                storage.as_mut_ptr().cast(),
                storage.len(),
                &mut found,
            )
        };

        if result == 0 && !found.is_null() {
            // A successful lookup points inside our initialized record/storage.
            return unsafe { CStr::from_ptr((*found).pw_name) }
                .to_string_lossy()
                .into_owned();
        }
    }

    "unknown".into()
}
