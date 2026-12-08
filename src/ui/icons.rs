use ratatui::style::Color;

pub(crate) const ICON_HEIGHT: u16 = 4;
pub(super) const FOLDER_ICON: &str = "╭──┬────╮\n├──┘    │\n│       │\n╰───────╯";
pub(super) const TERMINAL_ICON: &str = "╭──────╮\n├──────┤\n│  >_  │\n╰──────╯";
pub(super) const DOCUMENT_ICON: &str = "╭───┬╮\n│   ╰┤\n│ ≡  │\n╰────╯";
pub(super) const EDITOR_ICON: &str = "╭───┬╮\n│ ─ ╰┤\n│ ≡╱ │\n╰────╯";
pub(super) const FOLDER_COLOR: Color = Color::Rgb(91, 190, 218);
pub(super) const TERMINAL_COLOR: Color = Color::Rgb(143, 197, 157);
pub(super) const SOURCE_COLOR: Color = Color::Rgb(180, 155, 228);
pub(super) const FOLDER_MARKER: &str = "▸";
pub(super) const TERMINAL_MARKER: &str = ">_";
pub(super) const EDITOR_MARKER: &str = "≡";
