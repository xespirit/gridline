use gridline::{terminal::TerminalSession, ui};

use crate::support::wait_until;

pub fn wait_for_header_clock(host: &mut TerminalSession, columns: u16) {
    let clock_end = columns.saturating_sub(ui::HEADER_RIGHT_PADDING + 1);
    wait_until(|| {
        host.poll().unwrap();

        host.parser
            .screen()
            .cell(ui::HEADER_TEXT_ROW, clock_end)
            .is_some_and(|cell| !cell.contents().trim().is_empty())
    });
}
