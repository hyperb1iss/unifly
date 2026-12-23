//! Terminal initialization, restoration, and panic-safe cleanup.
//!
//! Wraps the crossterm + ratatui terminal lifecycle so the rest of the app
//! never has to think about raw mode or alternate screen.

use std::io::{Stdout, Write, stderr, stdout};
use std::mem::ManuallyDrop;

use color_eyre::eyre::Result;
use crossterm::{
    ExecutableCommand, QueueableCommand, cursor,
    event::{DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture},
    terminal::{
        self, BeginSynchronizedUpdate, EndSynchronizedUpdate, EnterAlternateScreen,
        LeaveAlternateScreen,
    },
};
use ratatui::{Terminal, backend::CrosstermBackend};

use crate::tui::copy::clipboard_sequence;

pub type Backend = CrosstermBackend<Stdout>;

/// Terminal wrapper that handles setup, teardown, and panic recovery.
pub struct Tui {
    /// Never dropped. ratatui shows the cursor on drop, which [`restore`] has
    /// done by then, and prints to stderr if it cannot. Once the terminal
    /// window is closed that print panics, and quitting would dump core.
    pub terminal: ManuallyDrop<Terminal<Backend>>,
}

impl Tui {
    /// Create a new terminal instance (does NOT enter raw mode yet).
    pub fn new() -> Result<Self> {
        let backend = CrosstermBackend::new(stdout());
        let terminal = ManuallyDrop::new(Terminal::new(backend)?);
        Ok(Self { terminal })
    }

    /// Enter TUI mode: alternate screen, raw mode, mouse capture, hidden cursor.
    pub fn enter(&mut self) -> Result<()> {
        terminal::enable_raw_mode()?;
        stdout().execute(EnterAlternateScreen)?;
        stdout().execute(EnableMouseCapture)?;
        // Pasted text arrives as one event, not as a burst of key presses
        // that would run as shortcuts.
        stdout().execute(EnableBracketedPaste)?;
        stdout().execute(cursor::Hide)?;
        self.terminal.clear()?;
        Ok(())
    }

    /// Exit TUI mode: restore terminal to its original state. Safe to call
    /// more than once.
    #[allow(clippy::unused_self)]
    pub fn exit(&mut self) {
        // Kitty keeps images per screen, so free the chart images while the
        // alternate screen they live on is still active.
        #[cfg(feature = "tui-graphics")]
        if let Some(deletes) = crate::tui::graphics::take_all_image_deletes() {
            let mut out = stdout();
            let _ = out.write_all(deletes.as_bytes());
            let _ = out.flush();
        }

        // Best-effort restoration — don't bail on partial failures
        restore();
    }

    /// Draw a frame using the provided render closure.
    pub fn draw<F>(&mut self, render: F) -> Result<()>
    where
        F: FnOnce(&mut ratatui::Frame),
    {
        let sync = sync_updates_enabled();
        if sync {
            self.terminal.backend_mut().queue(BeginSynchronizedUpdate)?;
        }

        // Close the synchronized update even when the frame fails, so the
        // terminal does not hold back output until its own timeout.
        let result = self.draw_frame(render);

        if sync {
            self.terminal.backend_mut().queue(EndSynchronizedUpdate)?;
        }
        self.terminal.backend_mut().flush()?;

        result
    }

    fn draw_frame<F>(&mut self, render: F) -> Result<()>
    where
        F: FnOnce(&mut ratatui::Frame),
    {
        // New chart images go out ahead of the frame, so no placeholder in it
        // refers to an image the terminal has not received.
        #[cfg(feature = "tui-graphics")]
        for transmit in crate::tui::graphics::take_pending_image_transmits() {
            self.terminal.backend_mut().write_all(transmit.as_bytes())?;
        }

        self.terminal.draw(render)?;

        // Chart images the cache dropped before this frame cannot appear in
        // it, so the frame has replaced their cells; free them in the same
        // update so the terminal's image store does not fill up.
        #[cfg(feature = "tui-graphics")]
        if let Some(deletes) = crate::tui::graphics::take_retired_image_deletes() {
            self.terminal.backend_mut().write_all(deletes.as_bytes())?;
        }

        Ok(())
    }

    /// Put `text` on the terminal's clipboard. This writes through the
    /// backend and flushes, as a frame does, so call it between two of
    /// them. The terminal never answers, so a refusal cannot be seen.
    pub fn copy(&mut self, text: &str) -> Result<()> {
        let sequence = clipboard_sequence(text, std::env::var_os("TMUX").is_some());
        let backend = self.terminal.backend_mut();
        backend.write_all(sequence.as_bytes())?;
        Write::flush(backend)?;
        Ok(())
    }

    /// Get terminal size as (width, height).
    pub fn size(&self) -> Result<(u16, u16)> {
        let size = self.terminal.size()?;
        Ok((size.width, size.height))
    }
}

/// Best-effort restoration of the terminal: partial failures are ignored
/// so the rest still runs.
fn restore() {
    let _ = stdout().execute(cursor::Show);
    let _ = stdout().execute(DisableBracketedPaste);
    let _ = stdout().execute(DisableMouseCapture);
    let _ = stdout().execute(LeaveAlternateScreen);
    let _ = terminal::disable_raw_mode();
}

fn sync_updates_enabled() -> bool {
    sync_updates_enabled_with(|key| std::env::var_os(key).is_some())
}

fn sync_updates_enabled_with<F>(env_contains: F) -> bool
where
    F: Fn(&str) -> bool,
{
    !env_contains("UNIFLY_NO_SYNC")
}

impl Drop for Tui {
    fn drop(&mut self) {
        self.exit();
    }
}

/// Install panic and error hooks that restore the terminal before printing.
///
/// Must be called BEFORE entering the terminal, so panics during init
/// also get clean output.
pub fn install_hooks() -> Result<()> {
    let (panic_hook, eyre_hook) = color_eyre::config::HookBuilder::default()
        .display_env_section(false)
        .into_hooks();

    // color-eyre error report hook
    eyre_hook.install()?;

    // Panic hook: restore terminal, then print the panic
    let panic_hook = panic_hook.into_panic_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();

        // Now print the panic with full context. The report panics in turn
        // when nothing can read it, as after the terminal window closed.
        if writeln!(stderr()).is_ok() {
            panic_hook(info);
        }
    }));

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::sync_updates_enabled_with;

    #[test]
    fn sync_updates_default_on() {
        assert!(sync_updates_enabled_with(|_| false));
    }

    #[test]
    fn sync_updates_can_be_disabled() {
        assert!(!sync_updates_enabled_with(|key| key == "UNIFLY_NO_SYNC"));
    }
}
