//! App-side work on SSIDs: reading one in full, and writing a change so
//! that it is checked against what the controller then reports.

use std::sync::Arc;

use color_eyre::eyre::Result;
use tracing::warn;
use unifly_api::model::WifiBroadcast;
use unifly_api::{Command, Controller, EntityId, UpdateWifiBroadcastRequest};

use crate::tui::action::{Action, ConfirmRequest, Notice, Notification, PromptRequest, SsidChange};
use crate::tui::app::App;
use crate::tui::screen::ScreenId;

/// What every SSID change costs before its own effect.
const REPROVISION: &str = "Access points reprovision, so clients may drop for a moment.";

impl App {
    /// An SSID as the screens show it: under redaction its name is the
    /// stand-in the lists use.
    fn shown_wifi(&self, wifi: &WifiBroadcast) -> WifiBroadcast {
        self.sanitizer
            .as_ref()
            .map_or_else(|| wifi.clone(), |sanitizer| sanitizer.sanitize_wifi(wifi))
    }

    fn shown_ssid(&self, name: &str) -> String {
        self.sanitizer.as_ref().map_or_else(
            || name.to_owned(),
            |sanitizer| sanitizer.sanitize_ssid(name),
        )
    }

    /// The SSID `id`'s name on the controller, and the name the screens
    /// show for it.
    fn ssid_names(&self, id: &EntityId) -> Option<(String, String)> {
        let controller = self.controller.as_ref()?;
        let snapshot = controller.wifi_broadcasts_snapshot();
        let ssid = snapshot.iter().find(|ssid| &ssid.id == id)?;
        Some((ssid.name.clone(), self.shown_wifi(ssid).name))
    }

    /// The name the screens show for the SSID `id`, from the store.
    fn shown_ssid_name(&self, id: &EntityId) -> Option<String> {
        self.ssid_names(id).map(|(_, shown)| shown)
    }

    /// Read one SSID's full record for the WiFi screen.
    pub(super) fn fetch_wifi_broadcast_detail(&self, id: &EntityId) {
        let deliveries = self.deliveries();
        let id = id.clone();
        let Some(controller) = self.controller.clone() else {
            deliveries.send(Action::WifiBroadcastDetailFailed {
                id,
                error: "not connected".to_owned(),
            });
            return;
        };
        let sanitizer = self.sanitizer.clone();
        tokio::spawn(async move {
            deliveries.send(match controller.get_wifi_broadcast_detail(&id).await {
                Ok(detail) => Action::WifiBroadcastDetailLoaded {
                    id,
                    detail: Arc::new(
                        sanitizer
                            .as_ref()
                            .map_or_else(|| detail.clone(), |san| san.sanitize_wifi(&detail)),
                    ),
                },
                Err(error) => {
                    let error = error.to_string();
                    Action::WifiBroadcastDetailFailed {
                        id,
                        error: sanitizer
                            .as_ref()
                            .map_or_else(|| error.clone(), |san| san.sanitize_error(&error)),
                    }
                }
            });
        });
    }

    /// Whether a write to the SSID `id` is still running, said in a toast
    /// when one is.
    fn ssid_write_in_flight(&mut self, id: &EntityId, name: &str) -> bool {
        let busy = self.ssid_writes.contains(id);
        if busy {
            self.show_notification(Notification::warning(format!(
                "A change to {name} is still being applied. Try again when it is done."
            )));
        }
        busy
    }

    /// Read from the controller whether the SSID hides its name. The list
    /// does not say, so the toggle's direction comes from this read and
    /// never from what a screen last drew.
    pub(super) fn read_ssid_visibility(&mut self, id: &EntityId) {
        let Some(name) = self.shown_ssid_name(id) else {
            self.report_gone("That SSID");
            return;
        };
        if self.ssid_write_in_flight(id, &name) {
            return;
        }
        let Some(controller) = self.controller.clone() else {
            return;
        };
        // The read can take a moment, and the question follows it.
        let progress = self.begin_progress(&format!("Reading {name}\u{2026}"));
        let deliveries = self.deliveries();
        let id = id.clone();
        tokio::spawn(async move {
            match controller.get_wifi_broadcast_detail(&id).await {
                Ok(detail) => {
                    deliveries.send(Action::DismissToast(progress));
                    deliveries.send(Action::WifiSsidVisibilityRead {
                        id,
                        detail: Arc::new(detail),
                    });
                }
                Err(error) => {
                    warn!(%error, "an SSID could not be read before a visibility change");
                    deliveries.send(Action::OpFinished {
                        progress: Some(progress),
                        notification: Notification::error(format!(
                            "Could not read {name} from the controller"
                        ))
                        .because(error),
                        write: false,
                    });
                }
            }
        });
    }

    /// Ask before flipping the visibility that was just read.
    pub(super) fn confirm_ssid_visibility(
        &mut self,
        id: &EntityId,
        detail: &WifiBroadcast,
    ) -> Result<()> {
        let shown = self.shown_wifi(detail);
        let name = shown.name.clone();
        self.forward_to_screen(
            ScreenId::Wifi,
            &Action::WifiBroadcastDetailLoaded {
                id: id.clone(),
                detail: Arc::new(shown),
            },
        )?;
        // The answer to a key pressed a moment ago on the WiFi screen. It
        // asks nothing once the user has left, and nothing over whatever
        // has opened since: a dialog takes keys ahead of everything, so
        // one arriving under a search or a prompt would read a typed `y`
        // as its answer.
        if self.active_screen != ScreenId::Wifi {
            return Ok(());
        }
        if self.keys_held() {
            self.show_notification(Notification::info(format!(
                "Nothing was changed on {name}. Press H again when nothing else is open."
            )));
            return Ok(());
        }
        let Some(hidden) = detail.hidden else {
            self.show_notification(Notification::error(format!(
                "The controller did not say whether {name} hides its name, so nothing was changed"
            )));
            return Ok(());
        };
        let (prompt, effect, notice) = if hidden {
            (
                format!("Announce {name} again?"),
                "Its name shows up in scans again.",
                Notice::new(
                    format!("Showing {name}\u{2026}"),
                    format!("{name} announces its name again"),
                ),
            )
        } else {
            (
                format!("Hide {name}?"),
                "After that only devices that already know its name can join.",
                Notice::new(
                    format!("Hiding {name}\u{2026}"),
                    format!("{name} is hidden: clients must know its name to join"),
                ),
            )
        };
        let write = Action::WifiSsidWrite {
            id: id.clone(),
            change: SsidChange::Update(Box::new(UpdateWifiBroadcastRequest {
                hide_ssid: Some(!hidden),
                ..Default::default()
            })),
            notice,
        };
        // Opened in this call, behind the checks above, and not through
        // the queue: whatever is handled next finds the dialog up.
        self.open_confirm(
            &ConfirmRequest::new(prompt, write).detail(format!("{REPROVISION} {effect}")),
        );
        Ok(())
    }

    /// Open the rename prompt for the SSID `id`. Under redaction the name
    /// on screen is a stand-in, and a prompt seeded with it would have an
    /// edit of the stand-in written to the controller, so it opens empty.
    pub(super) fn prompt_ssid_rename(&mut self, id: &EntityId, typed: Option<&str>) {
        let Some((real, shown)) = self.ssid_names(id) else {
            self.report_gone("That SSID");
            return;
        };
        let initial = match typed {
            Some(typed) => typed.to_owned(),
            None if real == shown => real,
            None => String::new(),
        };
        self.open_prompt(&PromptRequest {
            title: format!("Rename {shown}"),
            label: "Network name (SSID)".to_owned(),
            initial,
            hint: Some(
                "Up to 32 bytes: 32 plain characters, fewer with accents or emoji. Clients must \
                 rejoin under the new name."
                    .to_owned(),
            ),
            secret: false,
        });
    }

    /// Ask before renaming the SSID `id` to `name`. The name is checked
    /// against the controller's real names, which a screen under
    /// redaction never holds.
    pub(super) fn confirm_ssid_rename(&mut self, id: &EntityId, name: &str) {
        let Some((real, shown)) = self.ssid_names(id) else {
            self.report_gone("That SSID");
            return;
        };
        // The same name again, real or as shown, changes nothing.
        if name == real || name == shown {
            return;
        }
        let taken = self.controller.as_ref().is_some_and(|controller| {
            controller
                .wifi_broadcasts_snapshot()
                .iter()
                .filter(|other| &other.id != id)
                .any(|other| other.name == name || self.shown_wifi(other).name == name)
        });
        if taken {
            let taken = self.shown_ssid(name);
            self.show_notification(Notification::warning(format!(
                "Another SSID is already named {taken}"
            )));
            let _ = self.action_tx.send(Action::RequestSsidRename {
                id: id.clone(),
                typed: Some(name.to_owned()),
            });
            return;
        }
        // The question repeats what was typed, so a slip shows. The toasts
        // stay in the history, and name it as the lists will.
        let renamed = self.shown_ssid(name);
        let write = Action::WifiSsidWrite {
            id: id.clone(),
            change: SsidChange::Update(Box::new(UpdateWifiBroadcastRequest {
                name: Some(name.to_owned()),
                ..Default::default()
            })),
            notice: Notice::new(
                format!("Renaming {shown} to {renamed}\u{2026}"),
                format!("Renamed {shown} to {renamed}"),
            ),
        };
        self.confirm(
            ConfirmRequest::new(format!("Rename {shown} to {name}?"), write).detail(
                "Access points reprovision, and clients drop off until they rejoin under the \
                 new name.",
            ),
        );
    }

    /// Write `change` to the SSID `id`. The toast reports success only
    /// once the controller's own record shows the change.
    pub(super) fn write_ssid(&mut self, id: &EntityId, change: &SsidChange, notice: &Notice) {
        let Some(controller) = self.controller.clone() else {
            self.show_notification(Notification::error("Not connected"));
            return;
        };
        let name = self
            .shown_ssid_name(id)
            .unwrap_or_else(|| "the SSID".to_owned());
        if self.ssid_write_in_flight(id, &name) {
            return;
        }
        self.ssid_writes.insert(id.clone());

        let deliveries = self.deliveries();
        let sanitizer = self.sanitizer.clone();
        let (id, change, done) = (id.clone(), change.clone(), notice.done.clone());
        self.spawn_op(&notice.pending, async move {
            let (notification, read) = apply(&controller, &id, change, &name, done).await;
            let detail = read.map(|detail| {
                Arc::new(
                    sanitizer
                        .as_ref()
                        .map_or_else(|| detail.clone(), |san| san.sanitize_wifi(&detail)),
                )
            });
            deliveries.send(Action::WifiSsidWriteSettled { id, detail });
            notification
        });
    }

    /// A write ended: the SSID takes the next one, and the WiFi screen
    /// takes the record read back, or reads it again.
    pub(super) fn ssid_write_settled(&mut self, id: &EntityId, settled: &Action) -> Result<()> {
        self.ssid_writes.remove(id);
        self.forward_to_screen(ScreenId::Wifi, settled)
    }
}

/// Run one SSID write, refresh the controller's data, and compare what the
/// controller reports afterwards with what was asked for. Returns the toast, and
/// the record read back when there is one.
async fn apply(
    controller: &Controller,
    id: &EntityId,
    change: SsidChange,
    name: &str,
    done: String,
) -> (Notification, Option<WifiBroadcast>) {
    let (command, update) = match change {
        SsidChange::Update(update) => (
            Command::UpdateWifiBroadcast {
                id: id.clone(),
                update: (*update).clone(),
            },
            Some(update),
        ),
        SsidChange::Delete => (
            Command::DeleteWifiBroadcast {
                id: id.clone(),
                force: false,
            },
            None,
        ),
    };
    let result = controller.execute(command).await;
    // The PUT may have succeeded even when its detail read failed.
    let refreshed = controller.full_refresh().await;
    if let Err(error) = &refreshed {
        warn!(%error, "refresh after an SSID write failed");
    }
    let result = match result {
        Ok(result) => result,
        Err(error) => {
            warn!(%error, "an SSID write failed");
            return (Notification::failure(error), None);
        }
    };

    let Some(update) = update else {
        let listed = controller
            .wifi_broadcasts_snapshot()
            .iter()
            .any(|ssid| &ssid.id == id);
        let notification = match refreshed {
            Err(error) => Notification::warning(format!(
                "{done}, but the SSID list could not be read again to check"
            ))
            .because(error),
            Ok(()) if listed => Notification::error(format!(
                "The controller accepted the delete but still lists {name}"
            )),
            Ok(()) => Notification::success(done),
        };
        return (notification, None);
    };
    let detail = match result {
        unifly_api::CommandResult::WifiBroadcast(saved) => Ok(saved),
        _ => controller.get_wifi_broadcast_detail(id).await,
    };
    match detail {
        Ok(detail) => {
            let notification = if let Some(still) = unapplied(&update, &detail) {
                Notification::error(format!(
                    "The controller accepted the change to {name} but still reports {still}"
                ))
            } else if update.hide_ssid.is_some() && detail.hidden.is_none() {
                // Nothing contradicts the write, and nothing confirms it.
                Notification::warning(format!(
                    "{done}, but the controller's record does not say whether the name is hidden"
                ))
            } else if let Some(passphrase) = &update.passphrase {
                passphrase_result(controller, id, passphrase, name, done).await
            } else {
                Notification::success(done)
            };
            (notification, Some(detail))
        }
        Err(error) => (
            Notification::warning(format!("{done}, but it could not be read back to check"))
                .because(error),
            None,
        ),
    }
}

/// The toast for a passphrase change, from the controller's own record of
/// the SSID: success only when that record carries the new passphrase.
async fn passphrase_result(
    controller: &Controller,
    id: &EntityId,
    passphrase: &str,
    name: &str,
    done: String,
) -> Notification {
    match controller.wifi_passphrase_matches(id, passphrase).await {
        Ok(Some(true)) => Notification::success(done),
        Ok(Some(false)) => Notification::error(format!(
            "The controller accepted the change to {name} but still reports its old passphrase"
        )),
        Ok(None) => Notification::warning(format!(
            "{done}, but the controller's record shows no passphrase to check it against"
        )),
        Err(error) => {
            Notification::warning(format!("{done}, but it could not be read back to check"))
                .because(error)
        }
    }
}

/// What `detail` still says against `update`, when the change did not
/// take. A passphrase is checked apart from this: the record's copy
/// stays out of the model.
fn unapplied(update: &UpdateWifiBroadcastRequest, detail: &WifiBroadcast) -> Option<String> {
    if let Some(enabled) = update.enabled
        && detail.enabled != enabled
    {
        return Some(format!("it {}", if detail.enabled { "on" } else { "off" }));
    }
    if let Some(hidden) = update.hide_ssid
        && let Some(reported) = detail.hidden
        && reported != hidden
    {
        return Some(
            if reported {
                "its name hidden"
            } else {
                "its name announced"
            }
            .to_owned(),
        );
    }
    if let Some(name) = update.name.as_ref().or(update.ssid.as_ref())
        && &detail.name != name
    {
        return Some("its old name".to_owned());
    }
    None
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use crossterm::event::{KeyCode, KeyEvent};
    use unifly_api::DemoFleetOptions;

    use super::*;
    use crate::tui::action::{NotificationLevel, WifiSubTab};
    use crate::tui::app::focus::Overlay;

    /// The demo fleet on the WiFi screen's SSIDs tab, with the list the
    /// controller gave: summaries only.
    async fn ssids_app() -> (App, Controller) {
        let controller = Controller::demo(DemoFleetOptions::default());
        controller.connect().await.expect("demo");
        let mut app = App::new(Some(controller.clone()), None, false, true);
        app.active_screen = ScreenId::Wifi;
        app.process_action(&Action::WifiBroadcastsUpdated(
            controller.wifi_broadcasts_snapshot(),
        ))
        .expect("SSIDs reach the screen");
        app.process_action(&Action::WifiSubTab(WifiSubTab::Ssids))
            .expect("sub-tab");
        (app, controller)
    }

    fn drain(app: &mut App) {
        while let Ok(queued) = app.action_rx.try_recv() {
            app.process_action(&queued).expect("queued action");
        }
    }

    /// Handle what comes in until `stop` has been handled, then whatever
    /// that queued.
    async fn handle_until(app: &mut App, stop: fn(&Action) -> bool) {
        loop {
            let action = tokio::time::timeout(Duration::from_secs(10), app.action_rx.recv())
                .await
                .expect("the controller work reports back")
                .expect("the action channel stays open");
            let last = stop(action.inner());
            app.process_action(&action).expect("action");
            if last {
                break;
            }
        }
        drain(app);
    }

    async fn finish_write(app: &mut App) {
        handle_until(app, |action| matches!(action, Action::OpFinished { .. })).await;
    }

    /// Press a key on what is drawn, and handle what it asks for.
    fn press(app: &mut App, key: char) {
        app.frame(120, 30);
        let pressed = app
            .handle_key_event(KeyEvent::from(KeyCode::Char(key)))
            .expect("key")
            .expect("the key does something");
        app.process_action(&pressed).expect("key action");
        drain(app);
    }

    fn say_yes(app: &mut App) {
        let run = app.answer('y').expect("yes runs the write");
        app.process_action(&run).expect("write");
        drain(app);
    }

    fn hide(hidden: bool) -> SsidChange {
        SsidChange::Update(Box::new(UpdateWifiBroadcastRequest {
            hide_ssid: Some(hidden),
            ..Default::default()
        }))
    }

    #[tokio::test]
    async fn an_ssid_key_runs_through_the_app_and_changes_the_controller() {
        let (mut app, controller) = ssids_app().await;

        // The first SSID in name order is enabled, so `E` asks to disable.
        press(&mut app, 'E');
        assert!(app.asked().is_some(), "E asks first");
        say_yes(&mut app);
        finish_write(&mut app).await;

        let disabled: Vec<_> = controller
            .wifi_broadcasts_snapshot()
            .iter()
            .filter(|ssid| !ssid.enabled)
            .map(|ssid| ssid.name.clone())
            .collect();
        assert_eq!(disabled.len(), 1, "{disabled:?}");
        let toast = app.notices.latest().expect("a toast reports the result");
        assert_eq!(toast.message, format!("Disabled {}", disabled[0]));
        assert!(app.ssid_writes.is_empty(), "the SSID takes the next write");
        controller.disconnect().await;
    }

    #[tokio::test]
    async fn hide_reads_the_controller_and_flips_what_it_read_in_both_directions() {
        let (mut app, controller) = ssids_app().await;
        let listed = controller.wifi_broadcasts_snapshot();
        assert!(
            listed.iter().all(|ssid| ssid.hidden.is_none()),
            "the list does not say which SSIDs hide their name"
        );
        let mut crew = None;
        for ssid in listed.iter() {
            let detail = controller
                .get_wifi_broadcast_detail(&ssid.id)
                .await
                .expect("detail");
            if detail.hidden == Some(true) {
                crew = Some(detail);
            }
        }
        let crew = crew.expect("the fleet has one hidden SSID");
        let name = &crew.name;

        for (asks, hidden_after, says) in [
            (
                format!("Announce {name} again?"),
                false,
                "announces its name again",
            ),
            (format!("Hide {name}?"), true, "is hidden"),
        ] {
            app.process_action(&Action::RequestSsidVisibilityToggle(crew.id.clone()))
                .expect("H");
            assert!(app.asked().is_none(), "nothing is asked before the read");
            handle_until(&mut app, |action| {
                matches!(action, Action::WifiSsidVisibilityRead { .. })
            })
            .await;
            let confirm = app.asked().cloned().expect("a confirmation");
            assert_eq!(confirm.prompt, asks);
            assert!(
                confirm
                    .detail
                    .as_deref()
                    .is_some_and(|cost| cost.contains("reprovision")),
                "{:?}",
                confirm.detail
            );
            assert_eq!(
                controller
                    .get_wifi_broadcast_detail(&crew.id)
                    .await
                    .expect("detail")
                    .hidden,
                Some(!hidden_after),
                "nothing is written before the answer"
            );

            say_yes(&mut app);
            finish_write(&mut app).await;
            assert_eq!(
                controller
                    .get_wifi_broadcast_detail(&crew.id)
                    .await
                    .expect("detail")
                    .hidden,
                Some(hidden_after)
            );
            let toast = app.notices.latest().expect("a toast");
            assert_eq!(toast.level, NotificationLevel::Success);
            assert!(toast.message.contains(says), "{}", toast.message);
        }
        controller.disconnect().await;
    }

    /// The SSIDs tab under redaction: every SSID is shown by a stand-in.
    async fn redacted_ssids_app() -> (App, Controller) {
        let controller = Controller::demo(DemoFleetOptions::default());
        controller.connect().await.expect("demo");
        let sanitizer = Arc::new(crate::sanitizer::Sanitizer::new(
            &crate::config::DemoConfig {
                enabled: true,
                ..crate::config::DemoConfig::default()
            },
        ));
        let mut app = App::new(
            Some(controller.clone()),
            Some(Arc::clone(&sanitizer)),
            false,
            true,
        );
        app.active_screen = ScreenId::Wifi;
        app.process_action(&Action::WifiBroadcastsUpdated(
            sanitizer.sanitize_wifi_broadcasts(&controller.wifi_broadcasts_snapshot()),
        ))
        .expect("SSIDs reach the screen");
        app.process_action(&Action::WifiSubTab(WifiSubTab::Ssids))
            .expect("sub-tab");
        (app, controller)
    }

    /// The prompt that is open, closed again as Esc would.
    fn opened_prompt(app: &mut App) -> PromptRequest {
        let request = app.prompted().cloned().expect("a prompt is open");
        app.overlay = None;
        request
    }

    #[tokio::test]
    async fn the_rename_prompt_starts_from_the_real_name_and_never_from_a_stand_in() {
        let (mut app, controller) = ssids_app().await;
        let ssid = controller.wifi_broadcasts_snapshot()[0].clone();
        let rename = |typed: Option<&str>| Action::RequestSsidRename {
            id: ssid.id.clone(),
            typed: typed.map(str::to_owned),
        };
        app.process_action(&rename(None)).expect("N");
        let prompt = opened_prompt(&mut app);
        assert_eq!(prompt.initial, ssid.name);
        assert_eq!(prompt.title, format!("Rename {}", ssid.name));
        controller.disconnect().await;

        let (mut app, controller) = redacted_ssids_app().await;
        app.process_action(&rename(None)).expect("N");
        let prompt = opened_prompt(&mut app);
        assert_eq!(
            prompt.initial, "",
            "an edit of the stand-in would be written as the real name"
        );
        assert!(!prompt.title.contains(&ssid.name), "{}", prompt.title);

        app.process_action(&rename(Some("typed before")))
            .expect("reopened");
        assert_eq!(opened_prompt(&mut app).initial, "typed before");
        controller.disconnect().await;
    }

    #[tokio::test]
    async fn a_new_name_is_checked_against_the_names_on_the_controller() {
        let (mut app, controller) = redacted_ssids_app().await;
        let listed = controller.wifi_broadcasts_snapshot();
        let (ssid, other) = (listed[0].clone(), listed[1].clone());
        let shown = app.shown_wifi(&ssid).name;
        assert_ne!(shown, ssid.name);
        let rename_to = |name: &str| Action::RequestSsidRenameTo {
            id: ssid.id.clone(),
            name: name.to_owned(),
        };

        // Its own name, real or as shown, changes nothing.
        for unchanged in [ssid.name.as_str(), shown.as_str()] {
            app.process_action(&rename_to(unchanged)).expect("rename");
            assert!(app.action_rx.try_recv().is_err(), "{unchanged} queued work");
            assert!(app.notices.latest().is_none());
        }

        // Another SSID's real name is taken, though no screen shows it.
        app.process_action(&rename_to(&other.name)).expect("rename");
        let toast = app.notices.latest().expect("a warning");
        assert!(toast.message.contains("already named"), "{}", toast.message);
        assert!(
            !toast.message.contains(&other.name),
            "the toast shows the stand-in: {}",
            toast.message
        );
        let reopened = app.action_rx.try_recv().expect("the prompt reopens");
        assert!(
            matches!(&reopened, Action::RequestSsidRename { typed: Some(typed), .. }
                if *typed == other.name),
            "{reopened:?}"
        );

        app.process_action(&rename_to("Visitors")).expect("rename");
        let Ok(Action::ShowConfirm(confirm)) = app.action_rx.try_recv() else {
            panic!("a free name is asked about");
        };
        assert_eq!(confirm.prompt, format!("Rename {shown} to Visitors?"));
        let Action::WifiSsidWrite {
            change: SsidChange::Update(update),
            notice,
            ..
        } = *confirm.action
        else {
            panic!("yes renames it");
        };
        assert_eq!(update.name.as_deref(), Some("Visitors"));
        // The toasts stay in the history, where the name is one more SSID.
        let listed_as = app.shown_ssid("Visitors");
        assert_ne!(listed_as, "Visitors");
        assert_eq!(notice.done, format!("Renamed {shown} to {listed_as}"));
        controller.disconnect().await;
    }

    #[tokio::test]
    async fn a_rename_runs_from_the_key_to_the_controller() {
        let (mut app, controller) = ssids_app().await;
        let before = controller.wifi_broadcasts_snapshot();
        let mut names: Vec<&str> = before.iter().map(|ssid| ssid.name.as_str()).collect();
        names.sort_by_key(|name| name.to_lowercase());
        let first = names[0].to_owned();

        press(&mut app, 'N');
        assert_eq!(opened_prompt(&mut app).initial, first);
        app.process_action(&Action::PromptSubmitted("Loft Net".into()))
            .expect("answer");
        drain(&mut app);
        let confirm = app.asked().cloned().expect("a confirmation");
        assert_eq!(confirm.prompt, format!("Rename {first} to Loft Net?"));
        say_yes(&mut app);
        finish_write(&mut app).await;

        let after = controller.wifi_broadcasts_snapshot();
        assert!(after.iter().any(|ssid| ssid.name == "Loft Net"));
        assert!(after.iter().all(|ssid| ssid.name != first));
        let toast = app.notices.latest().expect("a toast");
        assert_eq!(toast.message, format!("Renamed {first} to Loft Net"));
        controller.disconnect().await;
    }

    #[tokio::test]
    async fn delete_asks_then_removes_the_ssid_and_the_screen_stops_listing_it() {
        let (mut app, controller) = ssids_app().await;
        let before = controller.wifi_broadcasts_snapshot();
        let mut names: Vec<&str> = before.iter().map(|ssid| ssid.name.as_str()).collect();
        names.sort_by_key(|name| name.to_lowercase());
        let first = names[0].to_owned();

        press(&mut app, 'D');
        let confirm = app.asked().cloned().expect("D asks first");
        assert_eq!(confirm.prompt, format!("Delete {first}?"));
        assert_eq!(
            controller.wifi_broadcasts_snapshot().len(),
            before.len(),
            "nothing is deleted before the answer"
        );
        say_yes(&mut app);
        finish_write(&mut app).await;

        let after = controller.wifi_broadcasts_snapshot();
        assert_eq!(after.len(), before.len() - 1);
        assert!(after.iter().all(|ssid| ssid.name != first));
        let toast = app.notices.latest().expect("a toast");
        assert_eq!(toast.level, NotificationLevel::Success);
        assert_eq!(toast.message, format!("Deleted {first}"));
        assert!(app.ssid_writes.is_empty());

        // The store's new list reaches the screen as the data bridge
        // sends it, and the deleted SSID is gone from the table.
        app.process_action(&Action::WifiBroadcastsUpdated(after))
            .expect("the list after the delete");
        let screen = app.screens.get(&ScreenId::Wifi).expect("the WiFi screen");
        let drawn = crate::tui::table::render_lines(120, 20, |frame, area| {
            screen.render(frame, area);
        })
        .join("\n");
        assert!(!drawn.contains(&first), "{drawn}");
        controller.disconnect().await;
    }

    /// The answer to `H` on the demo fleet's first SSID, as it comes back
    /// from the controller, with the "Reading" toast already cleared.
    async fn visibility_answer(app: &mut App, controller: &Controller) -> (Action, String) {
        let ssid = controller.wifi_broadcasts_snapshot()[0].clone();
        app.process_action(&Action::RequestSsidVisibilityToggle(ssid.id.clone()))
            .expect("H");
        assert_eq!(
            app.notices.messages(),
            [format!("Reading {}\u{2026}", ssid.name)],
            "the read shows while it runs"
        );
        loop {
            let action = tokio::time::timeout(Duration::from_secs(10), app.action_rx.recv())
                .await
                .expect("the read reports back")
                .expect("the action channel stays open");
            if matches!(action.inner(), Action::WifiSsidVisibilityRead { .. }) {
                assert!(app.notices.messages().is_empty(), "the toast is cleared");
                return (action, ssid.name.clone());
            }
            app.process_action(&action).expect("action");
        }
    }

    #[tokio::test]
    async fn a_visibility_answer_asks_nothing_over_what_opened_while_it_was_out() {
        type Open = (&'static str, fn(&mut App));
        let opened: [Open; 5] = [
            ("the search bar", |app| app.search_active = true),
            ("the help", |app| app.open(Overlay::Help)),
            ("the notification list", |app| app.open(Overlay::Notices)),
            ("a prompt", |app| {
                app.open_prompt(&PromptRequest {
                    title: "Rename".into(),
                    ..PromptRequest::default()
                });
            }),
            ("another question", |app| {
                app.open_confirm(&ConfirmRequest::new("Delete it?", Action::Invalidate));
            }),
        ];
        for (what, open) in opened {
            let (mut app, controller) = ssids_app().await;
            let (answer, name) = visibility_answer(&mut app, &controller).await;
            open(&mut app);
            app.process_action(&answer).expect("the answer");
            drain(&mut app);

            let asked = app.asked().map(|confirm| confirm.prompt.clone());
            assert!(
                asked.as_deref().is_none_or(|prompt| prompt == "Delete it?"),
                "over {what} the answer asked {asked:?}"
            );
            let toast = app.notices.latest().expect("a toast says why");
            assert!(
                toast.message.contains(&name) && toast.message.contains("Press H again"),
                "{what}: {}",
                toast.message
            );
            controller.disconnect().await;
        }

        // On another screen it asks nothing and says nothing.
        let (mut app, controller) = ssids_app().await;
        let (answer, _) = visibility_answer(&mut app, &controller).await;
        app.active_screen = ScreenId::Devices;
        app.process_action(&answer).expect("the answer");
        drain(&mut app);
        assert!(app.asked().is_none());
        assert!(app.notices.latest().is_none());
        controller.disconnect().await;
    }

    #[tokio::test]
    async fn a_prompt_asked_for_behind_a_question_does_not_open_under_it() {
        let (mut app, controller) = ssids_app().await;
        let ssid = controller.wifi_broadcasts_snapshot()[0].clone();
        let (answer, _) = visibility_answer(&mut app, &controller).await;

        // `N` and `P` were pressed in the same pass the answer arrived in:
        // the answer is handled first and their requests after it.
        app.process_action(&answer).expect("the answer");
        assert!(app.asked().is_some(), "the question is up at once");
        app.process_action(&Action::RequestSsidRename {
            id: ssid.id.clone(),
            typed: None,
        })
        .expect("N");
        app.process_action(&Action::RequestSsidPrompt(PromptRequest {
            title: "Passphrase".into(),
            secret: true,
            ..PromptRequest::default()
        }))
        .expect("P");
        drain(&mut app);
        assert!(
            app.prompted().is_none(),
            "a prompt under the question would lose its keys to it"
        );
        controller.disconnect().await;
    }

    #[tokio::test]
    async fn a_passphrase_change_is_reported_from_the_record_read_back() {
        let (mut app, controller) = ssids_app().await;
        let ssid = controller
            .wifi_broadcasts_snapshot()
            .iter()
            .find(|ssid| ssid.preshared_key_count == 0)
            .cloned()
            .expect("an SSID with one passphrase");
        app.process_action(&Action::WifiSsidWrite {
            id: ssid.id.clone(),
            change: SsidChange::Update(Box::new(UpdateWifiBroadcastRequest {
                passphrase: Some("correct horse".into()),
                ..Default::default()
            })),
            notice: Notice::new("Changing\u{2026}", "Changed the passphrase"),
        })
        .expect("write");
        finish_write(&mut app).await;

        let toast = app.notices.latest().expect("a toast");
        assert_eq!(toast.level, NotificationLevel::Success, "{}", toast.message);
        assert_eq!(
            controller
                .wifi_passphrase_matches(&ssid.id, "correct horse")
                .await
                .expect("read back"),
            Some(true)
        );
        controller.disconnect().await;
    }

    #[tokio::test]
    async fn a_late_end_of_the_old_controllers_write_does_not_free_the_new_ones() {
        let (mut app, controller) = ssids_app().await;
        let ssid = controller.wifi_broadcasts_snapshot()[0].clone();
        let old = app.generation;
        app.process_action(&Action::ControllerChanged)
            .expect("switch");
        app.ssid_writes.insert(ssid.id.clone());

        app.process_action(&Action::FromController {
            generation: old,
            action: Box::new(Action::WifiSsidWriteSettled {
                id: ssid.id.clone(),
                detail: None,
            }),
        })
        .expect("a late end");
        assert!(
            app.ssid_writes.contains(&ssid.id),
            "the write in flight on this controller still holds the SSID"
        );
        controller.disconnect().await;
    }

    #[tokio::test]
    async fn a_second_write_to_an_ssid_waits_for_the_first() {
        let (mut app, controller) = ssids_app().await;
        let ssid = controller.wifi_broadcasts_snapshot()[0].clone();
        let write = |hidden| Action::WifiSsidWrite {
            id: ssid.id.clone(),
            change: hide(hidden),
            notice: Notice::new("Changing\u{2026}", "Changed"),
        };

        app.process_action(&write(true)).expect("first write");
        app.process_action(&write(false)).expect("second write");
        let refused = app.notices.latest().expect("the second is refused");
        assert_eq!(refused.level, NotificationLevel::Warning);
        assert!(
            refused.message.contains("still being applied"),
            "{}",
            refused.message
        );
        // Reading for a toggle waits too: its answer would be stale.
        app.process_action(&Action::RequestSsidVisibilityToggle(ssid.id.clone()))
            .expect("H during a write");

        finish_write(&mut app).await;
        assert!(app.asked().is_none(), "no toggle was read meanwhile");
        assert_eq!(
            controller
                .get_wifi_broadcast_detail(&ssid.id)
                .await
                .expect("detail")
                .hidden,
            Some(true),
            "only the first write ran"
        );

        app.process_action(&write(false)).expect("a later write");
        finish_write(&mut app).await;
        assert_eq!(
            controller
                .get_wifi_broadcast_detail(&ssid.id)
                .await
                .expect("detail")
                .hidden,
            Some(false)
        );
        controller.disconnect().await;
    }

    #[tokio::test]
    async fn a_controller_switch_forgets_the_writes_of_the_old_one() {
        let (mut app, controller) = ssids_app().await;
        let ssid = controller.wifi_broadcasts_snapshot()[0].clone();
        app.process_action(&Action::WifiSsidWrite {
            id: ssid.id.clone(),
            change: hide(true),
            notice: Notice::new("Changing\u{2026}", "Changed"),
        })
        .expect("write");
        assert!(app.ssid_writes.contains(&ssid.id));

        app.process_action(&Action::ControllerChanged)
            .expect("switch");
        assert!(app.ssid_writes.is_empty());
        finish_write(&mut app).await;
        controller.disconnect().await;
    }

    const SITE: &str = "550e8400-e29b-41d4-a716-446655440000";
    const SSID: &str = "7a1d0c7e-52c7-4b7e-9d0a-2f3b9d6a4c11";
    /// The Integration API as the cloud connector serves it.
    const BASE: &str = "/v1/connector/consoles/console-1/proxy/network/integration/v1";

    fn page(data: &serde_json::Value) -> serde_json::Value {
        let count = data.as_array().map_or(0, Vec::len);
        serde_json::json!({
            "offset": 0, "limit": 200, "count": count, "totalCount": count, "data": data,
        })
    }

    /// A controller on `server`, connected as far as knowing its site.
    async fn http_controller(server: &wiremock::MockServer) -> Controller {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, ResponseTemplate};

        Mock::given(method("GET"))
            .and(path(format!("{BASE}/sites")))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(page(&serde_json::json!([
                    { "id": SITE, "internalReference": "default", "name": "Default" }
                ]))),
            )
            .mount(server)
            .await;
        let controller = Controller::new(unifly_api::ControllerConfig {
            url: server.uri().parse().expect("mock server URL"),
            auth: unifly_api::AuthCredentials::Cloud {
                api_key: "cloud-key".to_owned().into(),
                host_id: "console-1".into(),
            },
            site: "default".into(),
            timeout: Duration::from_secs(5),
            refresh_interval_secs: 0,
            websocket_enabled: false,
            ..unifly_api::ControllerConfig::default()
        });
        controller
            .connect_lightweight()
            .await
            .expect("the connector resolves the site");
        controller
    }

    /// Serve one hidden SSID the way a controller does: a list entry that
    /// says nothing of `hideName`, and a record that carries it and takes
    /// writes. Returns the record's `hideName`.
    async fn serve_a_hidden_ssid(
        server: &wiremock::MockServer,
    ) -> Arc<std::sync::atomic::AtomicBool> {
        use std::sync::atomic::{AtomicBool, Ordering};
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, Request, ResponseTemplate};

        let empty = page(&serde_json::json!([]));
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(empty))
            .with_priority(10)
            .mount(server)
            .await;
        // The overview of the 11.0.97 spec: no hideName.
        Mock::given(method("GET"))
            .and(path(format!("{BASE}/sites/{SITE}/wifi/broadcasts")))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(page(&serde_json::json!([{
                    "type": "STANDARD", "id": SSID, "name": "Backstage", "enabled": true,
                    "metadata": {"origin": "USER_DEFINED"},
                    "securityConfiguration": {"type": "OPEN"},
                    "broadcastingFrequenciesGHz": [5]
                }]))),
            )
            .mount(server)
            .await;
        let detail = |hide_name: bool| {
            serde_json::json!({
                "type": "STANDARD", "id": SSID, "name": "Backstage", "enabled": true,
                "metadata": {"origin": "USER_DEFINED"}, "hideName": hide_name,
                "clientIsolationEnabled": true,
                "securityConfiguration": {"type": "OPEN"},
                "broadcastingFrequenciesGHz": [5]
            })
        };
        let hidden = Arc::new(AtomicBool::new(true));
        let record = format!("{BASE}/sites/{SITE}/wifi/broadcasts/{SSID}");
        let state = Arc::clone(&hidden);
        Mock::given(method("GET"))
            .and(path(&record))
            .respond_with(move |_: &Request| {
                ResponseTemplate::new(200).set_body_json(detail(state.load(Ordering::SeqCst)))
            })
            .mount(server)
            .await;
        let state = Arc::clone(&hidden);
        Mock::given(method("PUT"))
            .and(path(&record))
            .respond_with(move |request: &Request| {
                let body: serde_json::Value =
                    serde_json::from_slice(&request.body).unwrap_or_default();
                let hide_name = body["hideName"].as_bool().unwrap_or(true);
                state.store(hide_name, Ordering::SeqCst);
                ResponseTemplate::new(200).set_body_json(detail(hide_name))
            })
            .expect(1)
            .mount(server)
            .await;
        hidden
    }

    /// `H` only reads until it is answered, so a read that fails once the
    /// session is on another controller is no change that went missing.
    #[tokio::test]
    async fn a_visibility_read_that_fails_behind_a_switch_says_nothing() {
        let server = wiremock::MockServer::start().await;
        serve_a_hidden_ssid(&server).await;
        let controller = http_controller(&server).await;
        controller.full_refresh().await.expect("the lists load");
        let ssid = controller.wifi_broadcasts_snapshot()[0].id.clone();
        // From here on every request is refused.
        server.reset().await;
        for switched in [false, true] {
            let mut app = App::new(Some(controller.clone()), None, false, true);
            app.process_action(&Action::RequestSsidVisibilityToggle(ssid.clone()))
                .expect("H");
            if switched {
                app.process_action(&Action::ControllerChanged)
                    .expect("switch");
            }
            finish_write(&mut app).await;
            let toasts = app.notices.messages();
            assert_eq!(toasts.is_empty(), switched, "{toasts:?}");
        }
    }

    /// The whole hide key against a controller over HTTP: the list says
    /// nothing of `hideName`, the record says the SSID is hidden, and the
    /// one write that follows shows it again.
    #[tokio::test]
    async fn the_hide_key_unhides_an_ssid_whose_list_entry_does_not_say_it_is_hidden() {
        let server = wiremock::MockServer::start().await;
        let hidden = serve_a_hidden_ssid(&server).await;
        let controller = http_controller(&server).await;
        controller.full_refresh().await.expect("the lists load");
        let listed = controller.wifi_broadcasts_snapshot();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].hidden, None, "the list does not say");

        let mut app = App::new(Some(controller.clone()), None, false, true);
        app.active_screen = ScreenId::Wifi;
        app.process_action(&Action::WifiBroadcastsUpdated(listed))
            .expect("SSIDs reach the screen");
        app.process_action(&Action::WifiSubTab(WifiSubTab::Ssids))
            .expect("sub-tab");

        press(&mut app, 'H');
        assert!(app.asked().is_none(), "H reads before it asks");
        handle_until(&mut app, |action| {
            matches!(action, Action::WifiSsidVisibilityRead { .. })
        })
        .await;
        let confirm = app.asked().cloned().expect("a confirmation");
        assert_eq!(confirm.prompt, "Announce Backstage again?");
        say_yes(&mut app);
        finish_write(&mut app).await;

        let toast = app.notices.latest().expect("a toast");
        assert_eq!(toast.level, NotificationLevel::Success, "{}", toast.message);
        assert_eq!(toast.message, "Backstage announces its name again");
        assert!(!hidden.load(std::sync::atomic::Ordering::SeqCst));
        let writes: Vec<serde_json::Value> = server
            .received_requests()
            .await
            .expect("requests are recorded")
            .iter()
            .filter(|request| request.method.as_str() == "PUT")
            .map(|request| serde_json::from_slice(&request.body).unwrap_or_default())
            .collect();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0]["hideName"], false, "{}", writes[0]);
        assert_eq!(
            writes[0]["clientIsolationEnabled"], true,
            "the rest of the record is sent back as it was read"
        );
        controller.disconnect().await;
        server.verify().await;
    }

    /// A controller that answers every write with 200 and goes on
    /// reporting the SSID as it was.
    #[tokio::test]
    async fn a_write_the_controller_did_not_apply_is_reported_as_a_failure() {
        use wiremock::matchers::{body_partial_json, method, path};
        use wiremock::{Mock, ResponseTemplate};

        let server = wiremock::MockServer::start().await;
        let unchanged = serde_json::json!({
            "type": "STANDARD", "id": SSID, "name": "Studio", "enabled": true,
            "metadata": {"origin": "USER_DEFINED"}, "hideName": false,
            "securityConfiguration": {"type": "OPEN"},
            "broadcastingFrequenciesGHz": [2.4, 5]
        });
        let record = format!("{BASE}/sites/{SITE}/wifi/broadcasts/{SSID}");
        Mock::given(method("GET"))
            .and(path(&record))
            .respond_with(ResponseTemplate::new(200).set_body_json(unchanged.clone()))
            .mount(&server)
            .await;
        Mock::given(method("PUT"))
            .and(path(&record))
            .and(body_partial_json(serde_json::json!({"hideName": true})))
            .respond_with(ResponseTemplate::new(200).set_body_json(unchanged))
            .expect(1)
            .mount(&server)
            .await;
        let controller = http_controller(&server).await;
        let mut app = App::new(Some(controller), None, false, true);
        app.active_screen = ScreenId::Wifi;

        app.process_action(&Action::WifiSsidWrite {
            id: EntityId::from(SSID),
            change: hide(true),
            notice: Notice::new("Hiding Studio\u{2026}", "Studio is hidden"),
        })
        .expect("write");
        finish_write(&mut app).await;

        let toast = app.notices.latest().expect("a toast");
        assert_eq!(toast.level, NotificationLevel::Error, "{}", toast.message);
        assert!(
            toast.message.contains("still reports its name announced"),
            "{}",
            toast.message
        );
        server.verify().await;
    }

    #[tokio::test]
    async fn a_failed_verification_still_refreshes_the_ssid_list() {
        use serde_json::json;
        use wiremock::matchers::{body_partial_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        let controller = http_controller(&server).await;
        let mut row = json!({
            "type": "STANDARD", "id": SSID, "name": "Studio", "enabled": true,
            "metadata": {"origin": "USER_DEFINED"}, "securityConfiguration": {"type":"OPEN"}
        });
        let list = format!("{BASE}/sites/{SITE}/wifi/broadcasts");
        let record = format!("{list}/{SSID}");
        Mock::given(method("GET"))
            .and(path(&record))
            .respond_with(ResponseTemplate::new(200).set_body_json(&row))
            .up_to_n_times(1)
            .expect(1)
            .mount(&server)
            .await;
        row["enabled"] = json!(false);
        Mock::given(method("PUT"))
            .and(path(&record))
            .and(body_partial_json(json!({"enabled":false})))
            .respond_with(ResponseTemplate::new(200).set_body_json(&row))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(&record))
            .respond_with(ResponseTemplate::new(503))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(&list))
            .respond_with(ResponseTemplate::new(200).set_body_json(page(&json!([row]))))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(page(&json!([]))))
            .with_priority(10)
            .mount(&server)
            .await;

        let change = SsidChange::Update(Box::new(UpdateWifiBroadcastRequest {
            enabled: Some(false),
            ..Default::default()
        }));
        let (notice, _) = apply(
            &controller,
            &EntityId::from(SSID),
            change,
            "Studio",
            "disabled".into(),
        )
        .await;
        assert_eq!(notice.level, NotificationLevel::Error);
        let rows = controller.wifi_broadcasts_snapshot();
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].enabled);
        server.verify().await;
    }

    /// A controller that answers a passphrase change with 200 and keeps
    /// the old passphrase.
    #[tokio::test]
    async fn a_passphrase_the_controller_did_not_take_is_reported_as_a_failure() {
        use wiremock::matchers::{body_partial_json, method, path};
        use wiremock::{Mock, ResponseTemplate};

        let server = wiremock::MockServer::start().await;
        let unchanged = serde_json::json!({
            "type": "STANDARD", "id": SSID, "name": "Studio", "enabled": true,
            "metadata": {"origin": "USER_DEFINED"}, "hideName": false,
            "securityConfiguration": {"type": "WPA2_PERSONAL", "passphrase": "the old one"},
            "broadcastingFrequenciesGHz": [2.4, 5]
        });
        let record = format!("{BASE}/sites/{SITE}/wifi/broadcasts/{SSID}");
        Mock::given(method("GET"))
            .and(path(&record))
            .respond_with(ResponseTemplate::new(200).set_body_json(unchanged.clone()))
            .mount(&server)
            .await;
        Mock::given(method("PUT"))
            .and(path(&record))
            .and(body_partial_json(serde_json::json!({
                "securityConfiguration": {"type": "WPA2_PERSONAL", "passphrase": "correct horse"}
            })))
            .respond_with(ResponseTemplate::new(200).set_body_json(unchanged))
            .expect(1)
            .mount(&server)
            .await;
        let controller = http_controller(&server).await;
        let mut app = App::new(Some(controller), None, false, true);
        app.active_screen = ScreenId::Wifi;

        app.process_action(&Action::WifiSsidWrite {
            id: EntityId::from(SSID),
            change: SsidChange::Update(Box::new(UpdateWifiBroadcastRequest {
                passphrase: Some("correct horse".into()),
                ..Default::default()
            })),
            notice: Notice::new("Changing\u{2026}", "Changed the passphrase for Studio"),
        })
        .expect("write");
        finish_write(&mut app).await;

        let toast = app.notices.latest().expect("a toast");
        assert_eq!(toast.level, NotificationLevel::Error, "{}", toast.message);
        assert!(
            toast.message.contains("still reports its old passphrase"),
            "{}",
            toast.message
        );
        assert!(
            !toast.message.contains("correct horse") && !toast.message.contains("the old one"),
            "no passphrase is drawn: {}",
            toast.message
        );
        server.verify().await;
    }

    #[test]
    fn what_did_not_take_is_named_and_a_change_that_took_is_not() {
        let detail: WifiBroadcast = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::nil().to_string(), "name": "Studio", "enabled": true,
            "broadcast_type": "Standard", "security": "Open", "network_id": null,
            "frequencies_ghz": [], "hidden": false, "hotspot_enabled": false, "origin": null
        }))
        .expect("SSID fixture should deserialize");
        let update = |json: serde_json::Value| -> UpdateWifiBroadcastRequest {
            serde_json::from_value(json).expect("update")
        };
        let mut unsaid = detail.clone();
        unsaid.hidden = None;
        assert_eq!(
            unapplied(&update(serde_json::json!({"hide_ssid": true})), &unsaid),
            None,
            "a record that does not say is not a contradiction"
        );
        for (asked, still) in [
            (serde_json::json!({"enabled": false}), Some("it on")),
            (serde_json::json!({"enabled": true}), None),
            (
                serde_json::json!({"hide_ssid": true}),
                Some("its name announced"),
            ),
            (serde_json::json!({"hide_ssid": false}), None),
            (serde_json::json!({"name": "Loft"}), Some("its old name")),
            (serde_json::json!({"name": "Studio"}), None),
            (serde_json::json!({"passphrase": "not compared"}), None),
        ] {
            assert_eq!(
                unapplied(&update(asked.clone()), &detail).as_deref(),
                still,
                "{asked}"
            );
        }
    }
}
