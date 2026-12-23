use super::*;
use crate::printers::models::find;

const SERIAL: &str = "22E-TEST";
const RUNOUT: u32 = 0x0700_8011;
const EXTRUSION: u32 = 0x07FF_8007;

fn ready(code: u32) -> Value {
    json!({"print": {
        "command":"push_status", "gcode_state":"PAUSE", "job_id":"123", "job_attr":0,
        "print_error":code, "hms":[], "home_flag":0,
    }})
}

fn observe(recovery: &mut Recovery, value: Value, full: bool, now: Instant) {
    recovery.observe(&value, full, true, now);
}

fn model() -> &'static Model {
    find("bambu-p2s").unwrap()
}

fn offer(recovery: &mut Recovery, now: Instant) -> Uuid {
    match recovery.view(model(), SERIAL, true, now) {
        View::Offered { offer, .. } => offer,
        other => panic!("expected an offer: {other:?}"),
    }
}

fn start(recovery: &mut Recovery, code: u32, action: Action, now: Instant) -> (Request, Value) {
    observe(recovery, ready(code), true, now);
    let request = Request {
        offer: offer(recovery, now),
        action,
    };
    let mut wire = Value::Null;
    let view = recovery.send(model(), SERIAL, request, now, |value| {
        wire = value;
        Ok(())
    });
    assert!(matches!(view, Ok(View::Pending(_))));
    (request, wire)
}

#[test]
fn a_resume_is_for_the_native_job_and_exact_fault_and_only_enqueues_once() {
    let now = Instant::now();
    let mut recovery = Recovery::default();
    let (request, wire) = start(&mut recovery, RUNOUT, Action::RefillResume, now);
    let print = &wire["print"];
    assert_eq!(print["job_id"], "123");
    assert_eq!(print["err"], RUNOUT.to_string());
    assert_eq!(print["command"], "resume");
    assert_eq!(print["param"], "reserve");
    assert_eq!(
        recovery.send(model(), SERIAL, request, now, |_| panic!(
            "duplicate publish"
        )),
        Err(Error::Stale)
    );
    // A success response alone does not establish that the printer resumed.
    observe(
        &mut recovery,
        json!({"print":{"command":"resume","sequence_id":print["sequence_id"],"result":"success"}}),
        false,
        now,
    );
    assert!(matches!(
        recovery.view(model(), SERIAL, true, now),
        View::Pending(_)
    ));
    observe(
        &mut recovery,
        json!({"print":{"gcode_state":"RUNNING"}}),
        false,
        now,
    );
    assert!(matches!(
        recovery.view(model(), SERIAL, true, now),
        View::Resumed(_)
    ));
}

#[test]
fn an_ams_request_names_the_step_not_a_job_resume() {
    for (code, action, param) in [
        (EXTRUSION, Action::ExtrudedContinue, "done"),
        (EXTRUSION, Action::RetryFeeding, "resume"),
        (0x0700_8006, Action::ContinueFeeding, "resume"),
    ] {
        let now = Instant::now();
        let mut recovery = Recovery::default();
        let (_, wire) = start(&mut recovery, code, action, now);
        assert_eq!(wire["print"]["command"], "ams_control");
        assert_eq!(wire["print"]["param"], param);
        assert!(wire["print"].get("job_id").is_none());
    }
}

#[test]
fn unchanged_reports_and_reconnect_do_not_unlock_an_unconfirmed_attempt() {
    let now = Instant::now();
    let mut recovery = Recovery::default();
    let (request, _) = start(&mut recovery, EXTRUSION, Action::RetryFeeding, now);
    let after = now + WAIT;
    observe(&mut recovery, ready(EXTRUSION), true, after);
    assert!(matches!(
        recovery.view(model(), SERIAL, true, after),
        View::NotConfirmed(_)
    ));
    let attempt = recovery.take_attempt();
    assert!(matches!(
        Recovery::disconnected(attempt.as_ref()),
        View::NotConfirmed(_)
    ));
    let mut recovery = Recovery::default();
    recovery.restore_attempt(attempt);
    observe(&mut recovery, ready(EXTRUSION), true, after);
    assert!(matches!(
        recovery.view(model(), SERIAL, true, after),
        View::NotConfirmed(_)
    ));
    // An explicit change away from this prompt and back on the same link is new evidence.
    observe(
        &mut recovery,
        json!({"print":{"print_error":0}}),
        false,
        after,
    );
    assert!(matches!(
        recovery.view(model(), SERIAL, true, after),
        View::Changed(_)
    ));
    observe(&mut recovery, ready(EXTRUSION), true, after);
    assert_ne!(offer(&mut recovery, after), request.offer);
}

#[test]
fn rejection_requires_the_right_command_and_sequence() {
    let now = Instant::now();
    let mut recovery = Recovery::default();
    let (request, wire) = start(&mut recovery, EXTRUSION, Action::RetryFeeding, now);
    let sequence = wire["print"]["sequence_id"]
        .as_str()
        .unwrap()
        .parse::<u64>()
        .unwrap();
    for reply in [
        json!({"print":{"command":"ams_control","sequence_id":0,"result":"fail"}}),
        json!({"print":{"command":"resume","sequence_id":sequence,"result":"fail"}}),
    ] {
        observe(&mut recovery, reply, false, now);
        assert!(matches!(
            recovery.view(model(), SERIAL, true, now),
            View::Pending(_)
        ));
    }
    let reply = json!({"print":{"command":"ams_control","sequence_id":sequence,"result":"fail"}});
    observe(&mut recovery, reply, false, now);
    assert!(matches!(
        recovery.view(model(), SERIAL, true, now),
        View::Rejected(_)
    ));
    assert_ne!(offer(&mut recovery, now + REJECTION_NOTICE), request.offer);
}

#[test]
fn the_offer_is_invalidated_by_changes_even_between_reads() {
    let now = Instant::now();
    let mut recovery = Recovery::default();
    observe(&mut recovery, ready(RUNOUT), true, now);
    let old = offer(&mut recovery, now);
    observe(
        &mut recovery,
        json!({"print":{"gcode_state":"RUNNING"}}),
        false,
        now,
    );
    observe(&mut recovery, ready(RUNOUT), true, now);
    let new = offer(&mut recovery, now);
    assert_ne!(old, new);
    for request in [
        Request {
            offer: old,
            action: Action::RefillResume,
        },
        Request {
            offer: new,
            action: Action::RetryFeeding,
        },
    ] {
        assert_eq!(
            recovery.send(model(), SERIAL, request, now, |_| panic!(
                "stale offer published"
            )),
            Err(Error::Stale)
        );
    }
}

#[test]
fn a_failed_enqueue_is_not_a_published_attempt() {
    let now = Instant::now();
    let mut recovery = Recovery::default();
    observe(&mut recovery, ready(RUNOUT), true, now);
    let request = Request {
        offer: offer(&mut recovery, now),
        action: Action::RefillResume,
    };
    assert_eq!(
        recovery.send(model(), SERIAL, request, now, |_| Err(Error::Unreachable)),
        Err(Error::Unreachable)
    );
    assert_eq!(offer(&mut recovery, now), request.offer);
}

#[test]
fn incomplete_reports_never_inherit_missing_required_fields_from_another_full_report() {
    let now = Instant::now();
    for field in ["job_id", "print_error", "job_attr", "hms", "home_flag"] {
        let mut recovery = Recovery::default();
        observe(&mut recovery, ready(RUNOUT), true, now);
        offer(&mut recovery, now);
        let mut missing = ready(RUNOUT);
        missing["print"].as_object_mut().unwrap().remove(field);
        missing["print"]["task_id"] = json!("123");
        observe(&mut recovery, missing, true, now);
        assert_eq!(
            recovery.view(model(), SERIAL, true, now),
            View::Unavailable,
            "{field}"
        );
    }
}

#[test]
fn unsafe_mode_door_hms_or_job_type_do_not_offer_controls() {
    let now = Instant::now();
    let mut recovery = Recovery::default();
    for delta in [
        json!({"job_attr":32}),
        json!({"home_flag":0x0080_0000}),
        json!({"hms":[{"attr":0x0300_0100,"code":0x0002_0001}]}),
        json!({"hms":[{"attr":0x0700_2000,"code":0x0002_0003}]}),
        json!({"job_id":"0"}),
    ] {
        observe(&mut recovery, ready(RUNOUT), true, now);
        offer(&mut recovery, now);
        observe(&mut recovery, json!({"print":delta}), false, now);
        assert_eq!(recovery.view(model(), SERIAL, true, now), View::Unavailable);
    }
    observe(&mut recovery, ready(RUNOUT), true, now);
    let previous = offer(&mut recovery, now);
    recovery.observe(&ready(RUNOUT), true, false, now);
    assert_eq!(
        recovery.view(model(), SERIAL, false, now),
        View::Unavailable
    );
    observe(&mut recovery, ready(RUNOUT), true, now);
    assert_ne!(offer(&mut recovery, now), previous);
}

#[test]
fn a_change_of_slot_or_native_job_requires_a_new_confirmation() {
    let now = Instant::now();
    let mut recovery = Recovery::default();
    let mut status = ready(RUNOUT);
    status["print"]["hms"] = json!([{"attr":0x0700_2000,"code":0x0002_0001}]);
    observe(&mut recovery, status.clone(), true, now);
    let first = offer(&mut recovery, now);
    status["print"]["hms"][0]["attr"] = json!(0x0700_2100);
    observe(&mut recovery, status, true, now);
    assert_ne!(offer(&mut recovery, now), first);
    observe(
        &mut recovery,
        json!({"print":{"job_id":"124","gcode_state":"PAUSE"}}),
        false,
        now,
    );
    assert_eq!(recovery.view(model(), SERIAL, true, now), View::Unavailable);
}
