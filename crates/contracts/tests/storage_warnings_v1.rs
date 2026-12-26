use prism3d_contracts::storage::objects_v1::{LocationId, Operation};
use prism3d_contracts::storage::warnings_v1::{
    Threshold, VERSION, WarningSample, WarningSource, WarningState,
};

const _: () = assert!(VERSION == 1);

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
