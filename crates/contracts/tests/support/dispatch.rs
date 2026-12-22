use std::num::{NonZeroU32, NonZeroU64};

use prism3d_contracts::machines::dispatch_v1::{DispatchBinding, DispatchHistory, MachineBinding};
use prism3d_contracts::projects::protected_input_v1::{
    BoundInput, ByteCount, ExecutionHold, InputFormat, InputSelection, Original, Plate,
    ProjectsHistory, Sha256Digest, Source,
};
use uuid::Uuid;

pub fn id<T: From<Uuid>>(value: u128) -> T {
    Uuid::from_u128(value).into()
}

pub fn dispatch() -> DispatchBinding {
    DispatchBinding {
        history: DispatchHistory {
            store: id(1),
            generation: id(2),
        },
        production: id(3),
        instruction: id(4),
        target: MachineBinding {
            machine: id(5),
            revision: id(6),
        },
        confirmer: id(7),
        execution: ExecutionHold {
            request: id(8),
            execution: id(9),
            input: BoundInput {
                history: ProjectsHistory {
                    store: id(10),
                    generation: id(11),
                },
                submitter: id(12),
                selection: InputSelection {
                    source: Source::Revision {
                        project: id(13),
                        revision: id(14),
                    },
                    plate: Plate::Numbered(NonZeroU32::MIN),
                },
                original: Original {
                    id: id(15),
                    digest: Sha256Digest([77; 32]),
                    size: ByteCount(NonZeroU64::MIN),
                    format: InputFormat::Sliced3mf,
                },
            },
        },
    }
}
