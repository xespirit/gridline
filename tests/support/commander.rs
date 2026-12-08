use std::path::PathBuf;

use gridline::{
    desktop::{Command, Desktop},
    geometry::Layout,
};
use ratatui::layout::Rect;

/// Existing app workflows opt into their own Files/Commander fixture.
pub fn with_area(cwd: PathBuf, collect_metrics: bool, area: Rect) -> Desktop {
    let mut desktop = Desktop::with_area(cwd, collect_metrics, area);
    desktop.command(Command::Arrange(Layout::Commander));
    desktop.command(Command::Files);

    desktop
}
