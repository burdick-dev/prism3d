use std::num::NonZeroU64;

use chrono::{DateTime, TimeDelta};
use prism3d_contracts::recovery_v1::{RecoveryWindow, Retention, RetentionError, VERSION};

#[test]
fn both_commit_age_and_newer_committed_positions_protect_the_recovery_window() {
    let minimum = NonZeroU64::new(2).unwrap();
    let ten_seconds = TimeDelta::seconds(10);
    let committed = DateTime::from_timestamp(100, 0).unwrap();
    let window = RecoveryWindow::new(ten_seconds, minimum).unwrap();

    assert_eq!(VERSION, 1);
    assert_eq!(
        window.retention(minimum, committed, 4, committed + TimeDelta::seconds(9)),
        Ok(Retention::Keep)
    );
    assert_eq!(
        window.retention(minimum, committed, 3, committed + ten_seconds),
        Ok(Retention::Keep)
    );
    assert_eq!(
        window.retention(minimum, committed, 4, committed + ten_seconds),
        Ok(Retention::Eligible)
    );
}

#[test]
fn invalid_policy_or_unverifiable_tail_or_clock_never_approves_pruning() {
    let position = NonZeroU64::new(2).unwrap();
    let committed = DateTime::from_timestamp(100, 0).unwrap();
    let window = RecoveryWindow::new(TimeDelta::seconds(1), position).unwrap();
    assert_eq!(
        RecoveryWindow::new(TimeDelta::zero(), position),
        Err(RetentionError::InvalidPolicy)
    );
    assert_eq!(
        window.retention(position, committed, 1, committed),
        Err(RetentionError::InvalidEvidence)
    );
    assert_eq!(
        window.retention(position, committed, 6, committed - TimeDelta::seconds(1)),
        Err(RetentionError::InvalidEvidence)
    );
}
