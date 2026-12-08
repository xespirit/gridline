pub mod background;
pub mod clipboard;
pub mod clock;
pub mod desktop;
pub mod editor;
pub mod files;
pub mod geometry;
pub mod terminal;
pub mod theme;
pub mod ui;

use std::{
    io,
    time::{Duration, Instant},
};

use anyhow::Result;
use crossterm::{
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        Event,
    },
    execute,
};

pub(crate) const DOUBLE_CLICK_INTERVAL: Duration = Duration::from_millis(500);

struct HostTerminal;

impl HostTerminal {
    fn enter() -> Result<Self> {
        let guard = Self;

        crossterm::terminal::enable_raw_mode()?;
        execute!(io::stdout(), crossterm::terminal::EnterAlternateScreen)?;

        Ok(guard)
    }
}

impl Drop for HostTerminal {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            DisableBracketedPaste,
            DisableMouseCapture,
            crossterm::style::Print(desktop::PointerShape::Default.escape_sequence()),
            crossterm::cursor::Show,
            crossterm::terminal::LeaveAlternateScreen
        );

        // Report fragments must not become the launching shell's next command.
        flush_pending_input();
        let _ = crossterm::terminal::disable_raw_mode();
    }
}

struct InputCapture;

impl InputCapture {
    fn enter() -> Result<Self> {
        let capture = Self;
        execute!(io::stdout(), EnableMouseCapture, EnableBracketedPaste)?;

        Ok(capture)
    }
}

impl Drop for InputCapture {
    fn drop(&mut self) {
        // This guard drops before apps so reports stop before child shutdown.
        let _ = execute!(io::stdout(), DisableMouseCapture, DisableBracketedPaste);
    }
}

#[cfg(unix)]
fn flush_pending_input() {
    use std::os::fd::AsRawFd;

    // Match the event backend's terminal when stdin has been redirected.
    let tty = std::fs::File::open("/dev/tty").ok();
    let fd = tty.as_ref().map_or(libc::STDIN_FILENO, AsRawFd::as_raw_fd);

    // tcflush only touches unread input; no saved terminal attributes are changed.
    unsafe {
        libc::tcflush(fd, libc::TCIFLUSH);
    }
}

#[cfg(not(unix))]
fn flush_pending_input() {}

fn install_panic_hook() {
    let previous_hook = std::panic::take_hook();

    std::panic::set_hook(Box::new(move |info| {
        // Restore before the panic hook prints, including on a rendering panic.
        drop(HostTerminal);
        previous_hook(info);
    }));
}

pub fn run() -> Result<()> {
    install_panic_hook();

    let _guard = HostTerminal::enter()?;
    let backend = ratatui::backend::CrosstermBackend::new(io::stdout());
    let mut terminal = ratatui::Terminal::new(backend)?;
    let area = terminal.size()?.into();
    let mut desktop = desktop::Desktop::with_area(std::env::current_dir()?, true, area);
    let _input = InputCapture::enter()?;

    let mut dirty = true;
    let mut last_tick = Instant::now();
    let mut pointer = desktop::PointerShape::Default;

    while !desktop.quit {
        dirty |= desktop.poll();

        if last_tick.elapsed() >= Duration::from_secs(1) {
            desktop.tick();
            last_tick = Instant::now();
            dirty = true;
        }

        if dirty {
            terminal.draw(|frame| ui::render(frame, &mut desktop))?;

            let shape = desktop.pointer_shape();

            if shape != pointer {
                execute!(
                    io::stdout(),
                    crossterm::style::Print(shape.escape_sequence())
                )?;
                pointer = shape;
            }

            dirty = false;
        }

        if event::poll(Duration::from_millis(20))? {
            let event = event::read()?;

            if let Event::Resize(width, height) = event {
                desktop.resize(ratatui::layout::Rect::new(0, 0, width, height));
            } else {
                desktop.event(event);
            }

            dirty = true;
        }
    }

    Ok(())
}
