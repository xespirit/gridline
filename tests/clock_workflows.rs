mod support;

use std::process::Command;

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use gridline::{
    clock::{Clock, ClockMode, format_time},
    terminal::TerminalSession,
};
use portable_pty::CommandBuilder;
use ratatui::{Terminal, backend::TestBackend};

use support::{TempDirectory, wait_until};

fn screen(clock: &Clock, seconds: u64, width: u16, height: u16) -> ratatui::buffer::Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| clock.render(frame, seconds)).unwrap();

    terminal.backend().buffer().clone()
}

#[test]
fn utc_time_wraps_at_midnight_and_formats_each_component() {
    for (seconds, expected) in [
        (0, "00:00:00"),
        (9, "00:00:09"),
        (3600 + 2 * 60 + 3, "01:02:03"),
        (86399, "23:59:59"),
        (86400, "00:00:00"),
        (u64::MAX, "07:00:15"),
    ] {
        assert_eq!(format_time(seconds), expected);
    }
}

#[test]
fn clock_controls_switch_modes_and_exit_without_treating_key_releases_as_input() {
    let mut clock = Clock::default();
    clock.event(Event::Resize(80, 24));

    let mut release = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);
    release.kind = KeyEventKind::Release;
    clock.event(Event::Key(release));
    assert!(!clock.quit);

    for (code, mode) in [
        (KeyCode::Char('A'), ClockMode::Analog),
        (KeyCode::Tab, ClockMode::Digital),
        (KeyCode::Tab, ClockMode::Analog),
        (KeyCode::Char('D'), ClockMode::Digital),
        (KeyCode::Null, ClockMode::Digital),
    ] {
        clock.event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
        assert_eq!(clock.mode, mode);
    }

    for (code, modifiers) in [
        (KeyCode::Char('q'), KeyModifiers::NONE),
        (KeyCode::Char('Q'), KeyModifiers::SHIFT),
        (KeyCode::Esc, KeyModifiers::NONE),
        (KeyCode::Char('c'), KeyModifiers::CONTROL),
    ] {
        clock.quit = false;
        clock.event(Event::Key(KeyEvent::new(code, modifiers)));
        assert!(clock.quit);
    }
}

#[test]
fn digital_time_changes_pixels_and_analog_mode_changes_the_dial() {
    let clock = Clock::default();
    let first = screen(&clock, 12 * 3600 + 34 * 60 + 56, 100, 30);
    let second = screen(&clock, 12 * 3600 + 34 * 60 + 57, 100, 30);
    assert_ne!(first, second);

    let lit = first
        .content
        .iter()
        .filter(|cell| cell.bg == gridline::theme::ACCENT)
        .count();

    assert!(lit > 100);

    let clock = Clock {
        mode: ClockMode::Analog,
        quit: false,
    };

    let analog = screen(&clock, 12 * 3600 + 34 * 60 + 56, 100, 30);
    let text: String = analog.content.iter().map(|cell| cell.symbol()).collect();
    assert!(text.contains("12:34:56 UTC"));
    assert_ne!(analog, screen(&clock, 3600, 100, 30));
}

#[test]
fn both_clock_modes_fit_small_terminals_and_compact_time_remains_readable() {
    for mode in [ClockMode::Digital, ClockMode::Analog] {
        let clock = Clock { mode, quit: false };

        for (width, height) in [
            (0, 0),
            (1, 1),
            (5, 3),
            (22, 8),
            (30, 10),
            (80, 24),
            (200, 60),
        ] {
            let buffer = screen(&clock, 45296, width, height);

            if width == 22 && height == 8 {
                let text: String = buffer.content.iter().map(|cell| cell.symbol()).collect();
                assert!(text.contains("12:34:56"));
            }
        }
    }
}

#[test]
fn clock_command_line_explains_usage_and_rejects_unknown_arguments() {
    let binary = env!("CARGO_BIN_EXE_gridline-clock");
    let help = Command::new(binary).arg("--help").output().unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8(help.stdout).unwrap().contains("--analog"));

    let invalid = Command::new(binary).arg("--unknown").output().unwrap();
    assert!(!invalid.status.success());
    assert!(
        String::from_utf8(invalid.stderr)
            .unwrap()
            .contains("Usage:")
    );
}

#[test]
fn standalone_clock_switches_modes_resizes_and_restores_the_terminal_on_exit() {
    let directory = TempDirectory::new();

    for mode in ["--analog", "--digital"] {
        let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_gridline-clock"));
        command.arg(mode);

        let mut terminal = TerminalSession::command(&directory.0, command).unwrap();
        wait_clock(&mut terminal, "startup", |terminal| {
            terminal
                .parser
                .screen()
                .contents()
                .contains("GRIDLINE CLOCK / UTC")
        });
        assert!(terminal.parser.screen().alternate_screen());
        terminal.resize(18, 65).unwrap();
        wait_clock_frame(&mut terminal, 18, 65);
        terminal.write(b"a").unwrap();
        wait_clock(&mut terminal, "analog after resize", |terminal| {
            terminal
                .parser
                .screen()
                .contents()
                .lines()
                .any(|line| line.contains(':') && line.contains(" UTC"))
        });
        terminal.resize(6, 22).unwrap();
        wait_clock_frame(&mut terminal, 6, 22);
        terminal.write(b"d").unwrap();
        wait_clock(&mut terminal, "compact after resize", |terminal| {
            terminal.parser.screen().contents().contains(':')
        });
        terminal.write(b"q").unwrap();
        wait_until(|| {
            terminal.poll().unwrap();

            terminal.exited
        });
        assert_eq!(terminal.status, "exited 0");
        assert!(!terminal.parser.screen().alternate_screen());
        assert!(!terminal.parser.screen().bracketed_paste());
        assert!(!terminal.parser.screen().hide_cursor());
    }
}

fn wait_clock(
    terminal: &mut TerminalSession,
    stage: &str,
    mut ready: impl FnMut(&TerminalSession) -> bool,
) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);

    loop {
        terminal.poll().unwrap();

        if ready(terminal) {
            return;
        }

        assert!(
            std::time::Instant::now() < deadline,
            "Clock {stage}, {}:\n{}",
            terminal.status,
            terminal.parser.screen().contents()
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn wait_clock_frame(terminal: &mut TerminalSession, rows: u16, columns: u16) {
    wait_clock(terminal, "frame at new size", |terminal| {
        let screen = terminal.parser.screen();

        screen
            .cell(0, columns - 1)
            .is_some_and(|cell| cell.contents() == "╗")
            && screen
                .cell(rows - 1, columns - 1)
                .is_some_and(|cell| cell.contents() == "╝")
    });
}
