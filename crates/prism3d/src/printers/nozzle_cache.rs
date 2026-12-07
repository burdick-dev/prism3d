//! Nozzle details a protocol reads once per connection, such as Klipper's configured
//! `nozzle_diameter`, matched to heaters by their label. The lookup is optional, so it has its own
//! short deadline: a slow or failed lookup leaves the status as it was, and is not repeated on
//! every poll.

use std::future::Future;
use std::time::Duration;

use super::status::NozzleInfo;
use super::status::PrinterStatus;

/// How long a poll waits for the optional nozzle lookup.
const LOOKUP: Duration = Duration::from_secs(2);

/// Each nozzle by the label of the heater it belongs to, such as `T1`.
pub type Labelled = Vec<(String, NozzleInfo)>;

#[derive(Debug, Default)]
pub struct NozzleCache {
    /// `None` until read on this connection. A failed read is kept as empty until reconnection.
    read: Option<Labelled>,
}

impl NozzleCache {
    /// Forgets what was read, after a failed poll: the printer may restart with new nozzles.
    pub fn forget(&mut self) {
        self.read = None;
    }

    /// Puts the nozzles on the status's heaters, reading them with `lookup` first if needed.
    /// A poll without heater readings forgets them, as a failed poll does.
    pub async fn fit(
        &mut self,
        status: &mut PrinterStatus,
        lookup: impl Future<Output = Option<Labelled>>,
    ) {
        if status.readings.is_none() {
            self.forget();
            return;
        }
        if self.read.is_none() {
            let found = tokio::time::timeout(LOOKUP, lookup).await.ok().flatten();
            self.read = Some(found.unwrap_or_default());
        }
        status.fit_nozzles(self.read.as_deref().unwrap_or_default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printers::status::Readings;
    use crate::printers::status::Toolhead;

    fn polled(labels: &[&str]) -> PrinterStatus {
        PrinterStatus {
            state: "connected".to_string(),
            job_state: None,
            job_name: None,
            job_progress: None,
            print_duration: None,
            remaining_seconds: None,
            readings: Some(Readings {
                toolheads: labels
                    .iter()
                    .map(|label| Toolhead {
                        label: (*label).to_string(),
                        ..Toolhead::default()
                    })
                    .collect(),
                ..Readings::default()
            }),
        }
    }

    fn sized(mm: f64) -> NozzleInfo {
        NozzleInfo {
            diameter: Some(mm),
            ..NozzleInfo::default()
        }
    }

    #[tokio::test]
    async fn nozzles_go_to_the_heater_with_their_label_even_when_one_is_missing() {
        let mut cache = NozzleCache::default();
        let mut status = polled(&["T2"]);
        let config = vec![
            ("T1".to_string(), sized(0.4)),
            ("T2".to_string(), sized(0.6)),
        ];
        cache.fit(&mut status, async { Some(config) }).await;
        let toolheads = &status.readings.unwrap().toolheads;
        assert_eq!(toolheads[0].nozzle.as_ref().unwrap().diameter, Some(0.6));
    }

    #[tokio::test]
    async fn a_poll_without_heaters_forgets_and_the_next_reads_again() {
        let mut cache = NozzleCache::default();
        cache
            .fit(&mut polled(&["T1"]), async {
                Some(vec![("T1".to_string(), sized(0.4))])
            })
            .await;
        let mut empty = polled(&[]);
        empty.readings = None;
        cache.fit(&mut empty, async { None }).await;
        let mut status = polled(&["T1"]);
        cache
            .fit(&mut status, async {
                Some(vec![("T1".to_string(), sized(0.8))])
            })
            .await;
        assert_eq!(
            status.readings.unwrap().toolheads[0]
                .nozzle
                .as_ref()
                .unwrap()
                .diameter,
            Some(0.8)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_lookup_is_given_up_and_not_repeated_until_reconnection() {
        let mut cache = NozzleCache::default();
        let mut status = polled(&["T1"]);
        cache.fit(&mut status, std::future::pending()).await;
        assert!(
            status.readings.as_ref().unwrap().toolheads[0]
                .nozzle
                .is_none()
        );
        let mut next = polled(&["T1"]);
        cache
            .fit(&mut next, async { panic!("looked up again") })
            .await;
        assert!(next.readings.unwrap().toolheads[0].nozzle.is_none());
    }
}
