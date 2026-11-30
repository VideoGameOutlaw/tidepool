//! Entering and leaving the full-screen terminal, whatever happens.

use std::io::{self, Write};
use std::panic;

use crossterm::cursor;
use crossterm::execute;
use crossterm::terminal::{self, ClearType, EnterAlternateScreen, LeaveAlternateScreen};

use crate::AppResult;

/// Restores the terminal when dropped.
pub struct TerminalGuard;

impl TerminalGuard {
    pub fn enter() -> AppResult<Self> {
        install_panic_hook();
        terminal::enable_raw_mode().map_err(|e| e.to_string())?;
        let guard = Self;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            cursor::Hide,
            terminal::Clear(ClearType::All),
        )
        .map_err(|e| e.to_string())?;
        Ok(guard)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore();
    }
}

fn restore() {
    let mut stdout = io::stdout();
    // End any synchronised update that a panic may have cut short.
    let _ = stdout.write_all(b"\x1b[0m\x1b[?2026l");
    let _ = execute!(stdout, cursor::Show, LeaveAlternateScreen);
    let _ = terminal::disable_raw_mode();
}

/// Leave the alternate screen before the panic message is printed, so that the
/// message stays visible.
fn install_panic_hook() {
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        restore();
        previous(info);
    }));
}
