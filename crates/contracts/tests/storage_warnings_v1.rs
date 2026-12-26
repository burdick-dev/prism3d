use prism3d_contracts::storage::objects_v1::{LocationId, Operation};
use prism3d_contracts::storage::warnings_v1::{
    Threshold, VERSION, WarningSample, WarningSource, WarningState,
};

const _: () = assert!(VERSION == 1);

#[test]
fn warnings_use_exact_remaining_budget_even_above_javascript_integer_precision() {
    let rule = Threshold::RemainingPercent(50);
    let limit = Some(u64::MAX);
    assert_eq!(rule.evaluate(1 << 63, limit), WarningState::AboveThreshold);
    assert_eq!(rule.evaluate((1 << 63) - 1, limit), WarningState::Low);
    assert_eq!(rule.evaluate(0, Some(0)), WarningState::NoLimit);
    assert_eq!(rule.evaluate(0, None), WarningState::NoLimit);
    assert_eq!(
        Threshold::RemainingBytes(20).evaluate(20, None),
        WarningState::Low
    );
    assert_eq!(Threshold::Off.evaluate(0, limit), WarningState::Disabled);
}

// Pin the worker-facing port without importing the registry or an Admin handle.
const _: fn(&dyn WarningSource, LocationId, WarningSample) = |source, id, sample| {
    let _: Operation<'_, Vec<LocationId>> = source.destinations();
    let _: Operation<'_, WarningSample> = source.sample(id);
    let WarningSample { threshold, state } = sample;
    match threshold {
        Threshold::Off => {}
        Threshold::RemainingBytes(bytes) => {
            let _: u64 = bytes;
        }
        Threshold::RemainingPercent(percent) => {
            let _: u8 = percent;
        }
    }
    match state {
        WarningState::Disabled
        | WarningState::AboveThreshold
        | WarningState::Low
        | WarningState::NoLimit
        | WarningState::Unavailable => {}
    }
};
