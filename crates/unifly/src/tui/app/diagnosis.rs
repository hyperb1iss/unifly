//! Each overlay owns its fetch. Closing it cancels the request and drops
//! its receiver, so even a late result cannot land on another client.

use crossterm::event::KeyCode;
use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use unifly_api::MacAddress;

use super::App;
use crate::cli::diagnosis::collect;
use crate::tui::action::{Action, Notification};
use crate::tui::theme;
use crate::tui::widgets::wrap;

pub(super) struct Panel {
    request: JoinHandle<()>,
    reply: oneshot::Receiver<Vec<String>>,
    lines: Vec<String>,
    scroll: usize,
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.request.abort();
    }
}

impl App {
    pub(super) fn diagnose_client(&mut self, shown: &MacAddress) {
        let Some(controller) = self.controller.clone() else {
            self.show_notification(Notification::error("Not connected"));
            return;
        };
        let sanitizer = self.sanitizer.clone();
        let mac = match &sanitizer {
            None => shown.clone(),
            Some(s) => {
                let Some(real) = s.client_mac(shown) else {
                    self.show_notification(Notification::info(
                        "Cannot identify this redacted client",
                    ));
                    return;
                };
                real
            }
        };
        let tx = self.action_tx.clone();
        let (send, reply) = oneshot::channel();
        let request = tokio::spawn(async move {
            let report = collect(&controller, mac, 168, sanitizer.as_deref()).await;
            if send.send(report.lines()).is_ok() {
                let _ = tx.send(Action::Invalidate);
            }
        });
        self.diagnosis = Some(Panel {
            request,
            reply,
            scroll: 0,
            lines: Vec::new(),
        });
    }
}

impl Panel {
    pub(super) fn scroll(&mut self, rows: isize) {
        self.scroll = self.scroll.saturating_add_signed(rows);
    }

    /// Returns true when the panel should close.
    pub(super) fn key(&mut self, key: KeyCode) -> bool {
        match key {
            KeyCode::Esc | KeyCode::Char('q' | 'D') => return true,
            KeyCode::Down | KeyCode::Char('j') => self.scroll(1),
            KeyCode::Up | KeyCode::Char('k') => self.scroll(-1),
            KeyCode::Home | KeyCode::Char('g') => self.scroll = 0,
            KeyCode::End | KeyCode::Char('G') => self.scroll = usize::MAX,
            _ => {}
        }
        false
    }

    pub(super) fn render(&mut self, frame: &mut Frame, area: Rect) {
        let area = area.inner(Margin {
            horizontal: area.width.saturating_sub(112) / 2,
            vertical: u16::from(area.height > 12),
        });
        let block = Block::bordered()
            .title(" Client diagnosis · 7d ")
            .title_bottom(" j/k scroll · Esc close ")
            .title_style(theme::title_style())
            .border_style(theme::border_focused())
            .style(
                Style::default()
                    .bg(theme::bg_base())
                    .fg(theme::text_primary()),
            );
        let inner = block.inner(area);
        frame.render_widget(Clear, area);
        frame.render_widget(block, area);
        if self.lines.is_empty() {
            match self.reply.try_recv() {
                Ok(lines) => self.lines = lines,
                Err(oneshot::error::TryRecvError::Closed) => {
                    self.lines.push("Diagnosis unavailable".into());
                }
                Err(oneshot::error::TryRecvError::Empty) => {
                    frame.render_widget(
                        Paragraph::new("Reading site events and roam history…"),
                        inner,
                    );
                    return;
                }
            }
        }
        let lines: Vec<_> = self
            .lines
            .iter()
            .enumerate()
            .flat_map(|(index, text)| {
                let color = match index {
                    0 => theme::accent_secondary(),
                    2 => theme::text_secondary(),
                    _ if text.contains(" unavailable ") => theme::warning(),
                    _ => theme::text_primary(),
                };
                wrap::wrap(text, usize::from(inner.width))
                    .into_iter()
                    .map(move |s| Line::styled(s, Style::default().fg(color)))
            })
            .collect();
        self.scroll = self
            .scroll
            .min(lines.len().saturating_sub(usize::from(inner.height)));
        frame.render_widget(
            Paragraph::new(
                lines
                    .into_iter()
                    .skip(self.scroll)
                    .take(usize::from(inner.height))
                    .collect::<Vec<_>>(),
            ),
            inner,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::table::render_lines;
    use unifly_api::{Controller, DemoFleetOptions};

    #[tokio::test]
    async fn diagnosis_resolves_the_real_mac_and_displays_only_stand_ins() {
        use crate::config::DemoConfig;
        use crate::sanitizer::Sanitizer;

        let controller = Controller::demo(DemoFleetOptions::with_seed(42));
        controller
            .connect_inventory()
            .await
            .expect("synthetic inventory");
        let sanitizer = Sanitizer::new(&DemoConfig {
            redact_macs: true,
            redact_ssids: true,
            redact_names: vec!["mbp-edit-13".into(), "ap-edit".into()],
            ..DemoConfig::default()
        });
        let mac = MacAddress::new("76:39:62:22:97:c5");
        let shown = sanitizer.sanitize_mac(&mac);
        assert_eq!(sanitizer.client_mac(&shown), Some(mac.clone()));
        let report = collect(&controller, mac, 168, Some(&sanitizer)).await;
        let text = report.lines().join("\n");
        assert!(text.contains(shown.as_str()));
        assert!(text.contains("CLIENT_ROAMED"));
        for needle in ["76:39:62:22:97:c5", "mbp-edit-13", "ap-edit", "NeonHarbor"] {
            assert!(!text.contains(needle), "exposed {needle} in {text}");
        }
        controller.disconnect().await;
    }

    #[tokio::test]
    async fn diagnosis_matches_the_demo_and_esc_returns_to_the_original_screen() {
        let controller = Controller::demo(DemoFleetOptions::with_seed(42));
        controller
            .connect_inventory()
            .await
            .expect("synthetic inventory");
        let mut app = App::new(Some(controller.clone()), None, false, false);
        let original = app.active_screen;
        app.process_action(&Action::DiagnoseClient(MacAddress::new(
            "76:39:62:22:97:c5",
        )))
        .expect("open");
        let panel = app.diagnosis.as_mut().expect("panel");
        (&mut panel.request).await.expect("request");
        let text = render_lines(112, 30, |f, a| panel.render(f, a)).join("\n");
        for needle in [
            "76:39:62:22:97:c5",
            "mbp-edit-13",
            "ap-beacon via sw-core",
            "Insufficient evidence",
        ] {
            assert!(text.contains(needle), "{text}");
        }
        let last_roam = text.find("ap-render to ap-edit").expect("roam");
        let event = text.find("ap-lounge to ap-gallery").expect("site event");
        assert!(last_roam < event);
        panel.key(KeyCode::End);
        let narrow = render_lines(42, 10, |f, a| panel.render(f, a)).join("\n");
        assert!(narrow.contains("Current signal"), "{narrow}");
        assert!(narrow.contains("Esc close"), "{narrow}");
        app.handle_key_event(KeyCode::Esc.into()).expect("escape");
        assert!(app.diagnosis.is_none());
        assert_eq!(app.active_screen, original);
        controller.disconnect().await;
    }
}
