use super::*;

#[test]
fn a_bad_retained_progress_value_does_not_hide_readable_job_metadata() {
    let at = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
    let row = Summary {
        name: Some("Fixture".into()),
        printer_name: Some("Workbench".into()),
        started_at: at,
        ended_at: None,
        latest_event: None,
        usage_progress: Some(f64::NAN),
    };
    let job = row.into_contract(Uuid::nil().into());
    assert_eq!(job.name.as_deref(), Some("Fixture"));
    assert_eq!(job.state, JobState::Printing);
    assert_eq!(job.reported_progress, None);
}
