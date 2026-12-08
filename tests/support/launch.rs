use gridline::terminal::TerminalSession;

use crate::support::wait_until;

const COMMANDER_APPS: &[u8] = b"\x071\x07f\x07t\x07t\x07\t";

/// File/terminal host tests explicitly open their apps through the real launcher.
pub fn commander(host: &mut TerminalSession) {
    wait_until(|| {
        host.poll().unwrap();

        host.parser.screen().alternate_screen()
            && host.parser.screen().contents().contains("GRIDLINE")
    });
    host.write(COMMANDER_APPS).unwrap();
    wait_until(|| {
        host.poll().unwrap();

        host.parser.screen().contents().contains("3 Terminal")
    });
}
