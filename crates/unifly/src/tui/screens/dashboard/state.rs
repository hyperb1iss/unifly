use std::sync::Arc;
use std::time::{Duration, Instant};

use jiff::Timestamp;

use crate::tui::action::Action;
use crate::tui::widgets::hyperchart::axis;
use unifly_api::DeviceType;

use super::attention::Alarms;
use super::standing;
use super::subsystems::Health;
use super::{
    BANDWIDTH_SCALE_PERCENTILE, BANDWIDTH_SCALE_WINDOW_SAMPLES, BANDWIDTH_TICK_COUNT,
    DashboardScreen, LIVE_CHART_SAMPLE_INTERVAL, LIVE_CHART_WINDOW_SAMPLES, MIN_BANDWIDTH_SCALE,
};

impl DashboardScreen {
    /// Format the data age as a human-readable string for the title bar.
    pub(super) fn refresh_age_str(&self) -> String {
        match self.last_data_update {
            Some(t) => {
                let secs = t.elapsed().as_secs();
                if secs < 5 {
                    "just now".into()
                } else if secs < 60 {
                    format!("{secs}s ago")
                } else {
                    format!("{}m ago", secs / 60)
                }
            }
            None => "no data".into(),
        }
    }

    /// Whether the data-age label would read differently than it was last
    /// drawn, so a quiet dashboard still counts its age up.
    fn age_label_changed(&self) -> bool {
        *self.age_drawn.borrow() != self.refresh_age_str()
    }

    /// Record a bandwidth sample into the chart data ring buffer.
    #[allow(clippy::cast_precision_loss, clippy::as_conversions)]
    pub(super) fn push_bandwidth_sample(&mut self, tx_bps: u64, rx_bps: u64) -> bool {
        self.sample_counter += 1.0;
        self.bandwidth_tx.push((self.sample_counter, tx_bps as f64));
        self.bandwidth_rx.push((self.sample_counter, rx_bps as f64));
        let peak_changed = self.update_peaks(tx_bps, rx_bps);

        if self.bandwidth_tx.len() > LIVE_CHART_WINDOW_SAMPLES {
            self.bandwidth_tx.remove(0);
            self.bandwidth_rx.remove(0);
        }

        let visible_tx = Self::bandwidth_scale_reference(&self.bandwidth_tx);
        let visible_rx = Self::bandwidth_scale_reference(&self.bandwidth_rx);
        self.chart_tx_y_max = axis::stable_upper_bound(
            self.chart_tx_y_max,
            visible_tx,
            BANDWIDTH_TICK_COUNT,
            MIN_BANDWIDTH_SCALE,
        );
        self.chart_rx_y_max = axis::stable_upper_bound(
            self.chart_rx_y_max,
            visible_rx,
            BANDWIDTH_TICK_COUNT,
            MIN_BANDWIDTH_SCALE,
        );
        peak_changed
    }

    fn update_peaks(&mut self, tx_bps: u64, rx_bps: u64) -> bool {
        let previous_peak = self.peak_tx.max(self.peak_rx);
        self.peak_tx = self.peak_tx.max(tx_bps);
        self.peak_rx = self.peak_rx.max(rx_bps);
        self.peak_tx.max(self.peak_rx) > previous_peak
    }

    /// The pulse for a rate that just arrived and tops the ones before it.
    fn pulse_on_new_peak(&mut self) -> Option<Action> {
        let (tx_bps, rx_bps) = self.wan_rate.latest()?;
        let peak = self.update_peaks(tx_bps, rx_bps);
        (peak && self.focused).then_some(Action::ChartPeak)
    }

    pub(super) fn bandwidth_scale_reference(series: &[(f64, f64)]) -> f64 {
        let mut values: Vec<f64> = series
            .iter()
            .rev()
            .take(BANDWIDTH_SCALE_WINDOW_SAMPLES)
            .map(|&(_, value)| value)
            .filter(|value| *value > 0.0)
            .collect();

        if values.is_empty() {
            return 0.0;
        }

        values.sort_by(f64::total_cmp);
        let percentile_index =
            ((values.len().saturating_sub(1)) * BANDWIDTH_SCALE_PERCENTILE) / 100;
        let percentile_value = values[percentile_index];
        let current_value = series.last().map_or(0.0, |&(_, value)| value);

        percentile_value.max(current_value)
    }

    /// How long ago the WAN rate was last measured, when there is none now.
    pub(super) fn bandwidth_missing_for(&self, now: Instant) -> Option<Duration> {
        if self.live_bandwidth(now).is_some() {
            return None;
        }
        self.wan_rate.age(now)
    }

    /// What the chart's title says in place of a stale rate: that the
    /// controller is gone, or how long the rate has been missing.
    pub(super) fn stale_rate_text(&self, age: Duration) -> String {
        if let Some(waiting) = self.link.waiting() {
            return waiting.to_lowercase();
        }
        match age.as_secs() {
            secs if secs < 60 => format!("no rate for {secs}s"),
            secs => format!(
                "no rate for {}",
                crate::tui::widgets::bytes_fmt::fmt_uptime(secs)
            ),
        }
    }

    /// The WAN rate right now. One that stopped updating is not, and none
    /// is once the controller is gone.
    pub(super) fn live_bandwidth(&self, now: Instant) -> Option<(u64, u64)> {
        self.wan_rate.live(now).filter(|_| self.link.reachable())
    }

    #[allow(clippy::cast_precision_loss, clippy::as_conversions)]
    pub(super) fn sample_bandwidth_if_due(&mut self, now: Instant) -> Option<bool> {
        let due = self
            .last_chart_sample_at
            .map_or(now, |last| last + LIVE_CHART_SAMPLE_INTERVAL);
        if now < due {
            return None;
        }

        // A stale rate is not sampled: repeating it would draw a flat
        // line that reads as a measurement.
        let Some((tx_bps, rx_bps)) = self.live_bandwidth(now) else {
            self.chart_stalled |= !self.bandwidth_tx.is_empty();
            return None;
        };
        // What the chart held is from before the gap, so it starts over
        // rather than joining the two with a line across the outage.
        if std::mem::take(&mut self.chart_stalled) {
            self.bandwidth_tx.clear();
            self.bandwidth_rx.clear();
        }
        let peak_changed = self.push_bandwidth_sample(tx_bps, rx_bps);
        // Kept to a schedule. Counted from the tick that took it, a sample
        // whose tick came a moment early waits for the next, and the
        // chart's seconds stretch.
        let on_time = now.duration_since(due) < LIVE_CHART_SAMPLE_INTERVAL;
        self.last_chart_sample_at = Some(if on_time { due } else { now });
        Some(peak_changed)
    }

    pub(super) fn apply_action(&mut self, action: &Action) -> Option<Action> {
        let follow_up = self.take(action);
        if matches!(
            action,
            Action::DevicesUpdated(_)
                | Action::ClientsUpdated(_)
                | Action::HealthUpdated(_)
                | Action::HealthFailed
                | Action::AlarmsLoaded(_)
                | Action::AlarmsFailed(_)
                | Action::AccessUpdated(_)
                | Action::Connecting
                | Action::Connected
                | Action::Reconnecting { .. }
                | Action::Disconnected(_)
        ) {
            self.review();
        }
        follow_up
    }

    fn take(&mut self, action: &Action) -> Option<Action> {
        match action {
            Action::Tick => {
                // Sample regardless of focus so the history stays continuous.
                // The chart moves with its samples and holds still between
                // them: every picture of it is a new image to send.
                let now = Instant::now();
                let stalled = self.chart_stalled;
                let sampled = self.sample_bandwidth_if_due(now);
                if self.focused {
                    if sampled == Some(true) {
                        return Some(Action::ChartPeak);
                    }
                    if sampled.is_some()
                        || self.chart_stalled != stalled
                        || self.age_label_changed()
                    {
                        return Some(Action::Invalidate);
                    }
                }
            }
            Action::DevicesUpdated(devices) => {
                self.devices = Arc::clone(devices);
                self.devices_loaded = true;
                let now = Instant::now();
                self.last_data_update = Some(now);
                let gateway = self
                    .devices
                    .iter()
                    .find(|device| device.device_type == DeviceType::Gateway);
                self.wan_rate.take_gateway(gateway.and_then(|gateway| {
                    let rate = gateway.stats.uplink_bandwidth?;
                    let measured = gateway.stats.uplink_measured_at;
                    let measured = measured.map_or(now, |at| instant_of(at, now));
                    Some(((rate.tx_bytes_per_sec, rate.rx_bytes_per_sec), measured))
                }));
                return self.pulse_on_new_peak();
            }
            Action::ClientsUpdated(clients) => {
                self.clients = Arc::clone(clients);
                self.busiest = standing::busiest(clients);
                self.on_networks = standing::on_networks(&self.networks, clients);
            }
            Action::NetworksUpdated(networks) => {
                self.networks = Arc::clone(networks);
                self.on_networks = standing::on_networks(networks, &self.clients);
            }
            Action::EventReceived(event) => {
                self.events.insert(Arc::clone(event));
            }
            Action::AccessUpdated(access) => self.access = Some(*access),
            Action::AlarmsLoaded(alarms) => {
                let active = alarms.iter().filter(|alarm| !alarm.archived);
                self.alarms = Alarms {
                    active: Some(active.cloned().collect()),
                    failed: false,
                };
            }
            // What was read before still stands: a failed read clears no
            // alarm.
            Action::AlarmsFailed(_) => self.alarms.failed = true,
            Action::Connecting
            | Action::Connected
            | Action::Reconnecting { .. }
            | Action::Disconnected(_) => self.link.follow(action),
            Action::ControllerChanged => {
                *self = Self {
                    focused: self.focused,
                    focus: self.focus,
                    anchor: self.anchor,
                    ..Self::new()
                };
            }
            Action::HealthUpdated(health) => {
                self.health = Health {
                    reports: Arc::clone(health),
                    failed: false,
                };
                let now = Instant::now();
                self.last_data_update = Some(now);
                let wan = health.iter().find(|health| health.subsystem == "wan");
                let rate = wan.and_then(|wan| wan.tx_bytes_r.zip(wan.rx_bytes_r));
                self.wan_rate.take_health(rate.map(|rate| (rate, now)));
                return self.pulse_on_new_peak();
            }
            // The old report still stands: a failed read clears no problem.
            Action::HealthFailed => self.health.failed = true,
            _ => {}
        }

        None
    }
}

/// When `at` was on the clock that `now` reads, which cannot go back past
/// the start of the machine.
fn instant_of(at: Timestamp, now: Instant) -> Instant {
    let age = Timestamp::now().duration_since(at).unsigned_abs();
    now.checked_sub(age).unwrap_or(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replayed_backlog_leaves_one_copy_of_each_recent_event() {
        use crate::tui::screens::events::feed::tests::event;
        use crate::tui::table::render_lines;

        let mut screen = DashboardScreen::new();
        // Twice over, and newest first, as a reconnect and a refresh
        // batch deliver them.
        for _ in 0..2 {
            for minute in (0..4).rev() {
                screen.apply_action(&Action::EventReceived(event(minute)));
            }
        }

        assert_eq!(screen.events.len(), 4);
        let rows = render_lines(140, 60, |frame, area| screen.render_dashboard(frame, area));
        let shown: Vec<_> = rows
            .iter()
            .filter(|row| row.contains(" connected"))
            .collect();
        assert_eq!(shown.len(), 4, "{shown:?}");
        assert!(shown[0].contains("client-03"), "newest first: {shown:?}");
        assert!(shown[3].contains("client-00"), "{shown:?}");
    }

    #[test]
    fn switching_controllers_drops_everything_the_old_one_reported() {
        use crate::tui::screens::events::feed::tests::event;

        let mut screen = DashboardScreen::new();
        screen.focused = true;
        screen.apply_action(&Action::EventReceived(event(1)));
        screen.push_bandwidth_sample(10_000, 20_000);
        screen.wan_rate.take_health(Some(((1, 2), Instant::now())));

        screen.apply_action(&Action::ControllerChanged);

        assert!(screen.events.is_empty());
        assert!(screen.bandwidth_tx.is_empty() && screen.wan_rate.latest().is_none());
        assert_eq!(screen.peak_rx, 0);
        assert!(screen.focused, "focus is the app's, not the controller's");
    }

    #[test]
    fn bandwidth_scaling_uses_recent_visible_samples() {
        let mut screen = DashboardScreen::new();
        for idx in 1..=4 {
            screen
                .bandwidth_tx
                .push((f64::from(idx), f64::from(idx * 1000)));
            screen
                .bandwidth_rx
                .push((f64::from(idx), f64::from(idx * 500)));
        }

        let reference = DashboardScreen::bandwidth_scale_reference(&screen.bandwidth_tx);
        assert!(reference >= 4_000.0);
    }

    #[test]
    fn bandwidth_scaling_keeps_tx_and_rx_independent() {
        let mut screen = DashboardScreen::new();

        screen.push_bandwidth_sample(20_000, 2_000_000);

        assert!(screen.chart_rx_y_max > screen.chart_tx_y_max);
        assert!(screen.chart_tx_y_max < 1_000_000.0);
    }

    #[test]
    fn focused_tick_pulses_on_new_peak_after_sampling() {
        let mut screen = DashboardScreen::new();
        screen.apply_action(&Action::Connected);
        screen.focused = true;
        let now = Instant::now();
        screen.wan_rate.take_gateway(Some(((10_000, 40_000), now)));

        let action = screen.apply_action(&Action::Tick);

        assert!(matches!(action, Some(Action::ChartPeak)));
        assert_eq!(screen.bandwidth_tx.len(), 1);
        assert_eq!(screen.bandwidth_rx.len(), 1);
    }

    #[test]
    fn samples_keep_to_one_a_second_between_ticks() {
        let mut screen = DashboardScreen::new();
        screen.apply_action(&Action::Connected);
        let start = Instant::now();
        // Ticks that come a millisecond short of every quarter second.
        for tick in 0..=160 {
            let now = start + Duration::from_millis(249) * tick;
            screen.wan_rate.take_gateway(Some(((1, 1), now)));
            screen.sample_bandwidth_if_due(now);
        }

        assert_eq!(screen.bandwidth_tx.len(), 40);
    }

    #[test]
    fn a_tick_between_samples_draws_nothing() {
        let mut screen = DashboardScreen::new();
        screen.apply_action(&Action::Connected);
        screen.focused = true;
        screen
            .wan_rate
            .take_gateway(Some(((10_000, 40_000), Instant::now())));
        assert!(screen.apply_action(&Action::Tick).is_some());
        screen.age_drawn.replace(screen.refresh_age_str());

        assert!(screen.apply_action(&Action::Tick).is_none());
    }

    #[test]
    fn a_rate_that_stops_is_drawn_as_stopped() {
        let mut screen = DashboardScreen::new();
        screen.apply_action(&Action::Connected);
        screen.focused = true;
        screen
            .wan_rate
            .take_gateway(Some(((10_000, 40_000), Instant::now())));
        assert!(screen.apply_action(&Action::Tick).is_some());
        screen.age_drawn.replace(screen.refresh_age_str());

        screen.wan_rate = crate::tui::screens::dashboard::WanRate::default();
        screen.last_chart_sample_at = None;

        assert!(matches!(
            screen.apply_action(&Action::Tick),
            Some(Action::Invalidate)
        ));
    }

    #[test]
    fn focused_tick_invalidates_without_new_peak() {
        let mut screen = DashboardScreen::new();
        screen.apply_action(&Action::Connected);
        screen.focused = true;
        let now = Instant::now();
        screen.peak_tx = 100_000;
        screen.peak_rx = 100_000;
        screen.wan_rate.take_gateway(Some(((10_000, 40_000), now)));

        let action = screen.apply_action(&Action::Tick);

        assert!(matches!(action, Some(Action::Invalidate)));
    }
}
