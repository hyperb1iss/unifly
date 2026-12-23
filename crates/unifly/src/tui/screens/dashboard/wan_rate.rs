//! The WAN rate, from the two places that report one: the gateway's own
//! record and the site's health.

use std::time::{Duration, Instant};

/// A measurement this close to the last one is the same one, sent again.
const SAME_READING: Duration = Duration::from_millis(500);
/// How long a rate stays live before two readings have set the pace.
const STALE_DEFAULT: Duration = Duration::from_secs(45);
/// A rate is live for at least this long, however fast readings come.
const STALE_FLOOR: Duration = Duration::from_secs(15);
/// A rate is stale after this long, however slowly readings come.
const STALE_CEILING: Duration = Duration::from_mins(3);

/// Bytes per second out and in, as `(tx, rx)`.
pub(super) type Rate = (u64, u64);

#[derive(Clone, Copy)]
struct Sample {
    rate: Rate,
    measured_at: Instant,
}

#[derive(Default)]
struct Source {
    /// What the last report said, or `None` when it had no rate.
    sample: Option<Sample>,
    /// When the newest rate was measured, and the gap to the one before.
    seen_at: Option<Instant>,
    gap: Option<Duration>,
}

impl Source {
    fn take(&mut self, sample: Option<Sample>) {
        self.sample = sample;
        let Some(at) = sample.map(|sample| sample.measured_at) else {
            return;
        };
        if let Some(seen) = self.seen_at {
            let gap = at.saturating_duration_since(seen);
            if gap < SAME_READING {
                return;
            }
            self.gap = Some(gap);
        }
        self.seen_at = Some(at);
    }

    /// The rate, unless three readings are missing at this source's pace.
    /// One that is late does not end it.
    fn live(&self, now: Instant) -> Option<Sample> {
        let limit = self.gap.map_or(STALE_DEFAULT, |gap| {
            (gap * 3).clamp(STALE_FLOOR, STALE_CEILING)
        });
        self.sample
            .filter(|sample| now.saturating_duration_since(sample.measured_at) <= limit)
    }
}

/// Each source ages at its own pace. The gateway can report every second
/// and health twice a minute, so neither can vouch for the other's rate.
#[derive(Default)]
pub(super) struct WanRate {
    gateway: Source,
    health: Source,
}

impl WanRate {
    pub(super) fn take_gateway(&mut self, reading: Option<(Rate, Instant)>) {
        self.gateway.take(reading.map(sample));
    }

    pub(super) fn take_health(&mut self, reading: Option<(Rate, Instant)>) {
        self.health.take(reading.map(sample));
    }

    /// The newest rate held, however old it is.
    pub(super) fn latest(&self) -> Option<Rate> {
        newest([self.gateway.sample, self.health.sample])
    }

    /// The newest rate that still describes the link.
    pub(super) fn live(&self, now: Instant) -> Option<Rate> {
        newest([self.gateway.live(now), self.health.live(now)])
    }

    /// How long ago a rate was last measured, whether or not it is held.
    pub(super) fn age(&self, now: Instant) -> Option<Duration> {
        let seen_at = self.gateway.seen_at.max(self.health.seen_at)?;
        Some(now.saturating_duration_since(seen_at))
    }
}

fn sample((rate, measured_at): (Rate, Instant)) -> Sample {
    Sample { rate, measured_at }
}

fn newest(samples: [Option<Sample>; 2]) -> Option<Rate> {
    let newest = samples
        .into_iter()
        .flatten()
        .max_by_key(|sample| sample.measured_at)?;
    Some(newest.rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn the_newest_rate_wins_whichever_source_it_is_from() {
        let start = Instant::now();
        let mut wan = WanRate::default();
        wan.take_gateway(Some(((10, 20), start)));
        wan.take_health(Some(((30, 40), start + SECOND)));
        assert_eq!(wan.latest(), Some((30, 40)));
        assert_eq!(wan.live(start + SECOND), Some((30, 40)));
        wan.take_gateway(Some(((50, 60), start + SECOND * 2)));
        assert_eq!(wan.live(start + SECOND * 2), Some((50, 60)));
    }

    /// The gateway kept its rate coming while health had none to give, so
    /// the one health rate there is has long stopped being the rate now.
    #[test]
    fn an_old_health_rate_does_not_stand_in_for_a_gateway_rate_that_is_lost() {
        let start = Instant::now();
        let mut wan = WanRate::default();
        wan.take_health(Some(((1, 1), start)));
        for second in 0..=60 {
            wan.take_gateway(Some(((9, 9), start + SECOND * second)));
        }
        let now = start + SECOND * 61;
        assert_eq!(wan.live(now), Some((9, 9)));

        wan.take_gateway(None);
        assert_eq!(wan.live(now), None);
        assert_eq!(wan.age(now), Some(SECOND));
    }

    /// Health twice a minute is on time, though the gateway was faster.
    #[test]
    fn a_health_rate_on_its_own_pace_stands_in_for_a_lost_gateway_rate() {
        let start = Instant::now();
        let mut wan = WanRate::default();
        for second in 0..=30 {
            wan.take_gateway(Some(((9, 9), start + SECOND * second)));
        }
        wan.take_health(Some(((1, 1), start)));
        wan.take_health(Some(((2, 2), start + SECOND * 30)));
        wan.take_gateway(None);
        assert_eq!(wan.live(start + SECOND * 55), Some((2, 2)));
        assert_eq!(wan.live(start + SECOND * 121), None);
    }
}
