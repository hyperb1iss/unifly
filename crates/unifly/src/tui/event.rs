//! Event system — crossterm event reader running in a background tokio task.
//!
//! Produces terminal events (key, mouse, resize) plus tick/render events
//! at configurable intervals via `tokio::sync::mpsc`.

use std::time::{Duration, Instant};

use crossterm::event::{Event as CrosstermEvent, EventStream, KeyEvent, KeyEventKind, MouseEvent};
use futures::StreamExt;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Events produced by the terminal event reader. Input carries when it was
/// received: it waits in the queue while a frame is drawn, and is about the
/// frame that was on screen by then.
#[derive(Debug)]
pub enum Event {
    /// A key was pressed.
    Key(KeyEvent, Instant),
    /// A mouse action occurred.
    Mouse(MouseEvent, Instant),
    /// Text was pasted (bracketed paste).
    Paste(String, Instant),
    /// The terminal went away or the process was asked to stop.
    Quit,
    /// Terminal was resized to (cols, rows).
    Resize(u16, u16),
    /// Periodic tick for data refresh / animation (4 Hz).
    Tick,
    /// Render tick (~30 FPS).
    Render,
}

impl Event {
    /// What `event` means to the app, received at `at`.
    fn received(event: CrosstermEvent, at: Instant) -> Option<Self> {
        match event {
            // A held key repeats as `Repeat` on terminals that report event
            // types; only a release is not a press.
            CrosstermEvent::Key(key) if key.kind != KeyEventKind::Release => {
                Some(Self::Key(key, at))
            }
            CrosstermEvent::Mouse(mouse) => Some(Self::Mouse(mouse, at)),
            CrosstermEvent::Paste(text) => Some(Self::Paste(text, at)),
            CrosstermEvent::Resize(w, h) => Some(Self::Resize(w, h)),
            _ => None,
        }
    }
}

/// Reads terminal events in a background task and sends them over a channel.
pub struct EventReader {
    rx: mpsc::UnboundedReceiver<Event>,
    cancel: CancellationToken,
}

impl EventReader {
    /// Spawn the background event reader.
    ///
    /// - `tick_rate`: interval for `Event::Tick` (e.g., 250ms = 4 Hz)
    /// - `render_rate`: interval for `Event::Render` (e.g., 33ms ≈ 30 FPS)
    pub fn new(tick_rate: Duration, render_rate: Duration) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let cancel = CancellationToken::new();

        let task_cancel = cancel.clone();
        tokio::spawn(async move {
            let mut event_stream = EventStream::new();
            let mut tick_interval = tokio::time::interval(tick_rate);
            let mut render_interval = tokio::time::interval(render_rate);

            // Don't burst ticks if we fall behind
            tick_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            render_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            let mut stop = stop_signal();

            loop {
                let event = tokio::select! {
                    () = task_cancel.cancelled() => break,

                    () = &mut stop => Event::Quit,

                    _ = tick_interval.tick() => Event::Tick,

                    _ = render_interval.tick() => Event::Render,

                    next = event_stream.next() => {
                        // The input stream ends when the terminal is gone.
                        let Some(next) = next else {
                            let _ = tx.send(Event::Quit);
                            break;
                        };
                        let received = next.ok();
                        match received.and_then(|event| Event::received(event, Instant::now())) {
                            Some(event) => event,
                            None => continue,
                        }
                    }
                };

                let quitting = matches!(event, Event::Quit);

                // If the receiver is dropped, stop.
                if tx.send(event).is_err() || quitting {
                    break;
                }
            }
        });

        Self { rx, cancel }
    }

    /// Receive the next event. Returns `None` if the reader has stopped.
    pub async fn next(&mut self) -> Option<Event> {
        self.rx.recv().await
    }

    /// Signal the background reader to stop.
    pub fn stop(&self) {
        self.cancel.cancel();
    }
}

/// Resolves when the process is asked to stop (SIGTERM, SIGHUP, SIGINT,
/// SIGQUIT), so the
/// app can restore the terminal on its way out. Never resolves where
/// those signals do not exist.
fn stop_signal() -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let signals = [
            SignalKind::terminate(),
            SignalKind::hangup(),
            SignalKind::interrupt(),
            SignalKind::quit(),
        ]
        .into_iter()
        .map(signal)
        .collect::<Result<Vec<_>, _>>();
        match signals {
            Ok(mut signals) => Box::pin(async move {
                let waits = signals.iter_mut().map(|signal| Box::pin(signal.recv()));
                futures::future::select_all(waits).await;
            }),
            Err(_) => Box::pin(std::future::pending()),
        }
    }
    #[cfg(not(unix))]
    {
        Box::pin(std::future::pending())
    }
}

impl Drop for EventReader {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}
