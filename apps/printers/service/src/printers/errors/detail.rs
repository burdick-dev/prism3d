//! Recovery actions are stable; the words used to explain them are not.

use std::borrow::Cow;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryStep {
    CheckCardOnComputer,
    ReplaceIfReadOnly,
}

impl RecoveryStep {
    fn instruction(self) -> &'static str {
        match self {
            Self::CheckCardOnComputer => "Check whether the card is writable on a computer.",
            Self::ReplaceIfReadOnly => "If it stays read-only, replace it with a compatible card.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Detail {
    Explanation(&'static str),
    Recovery(&'static [RecoveryStep]),
}

impl Detail {
    pub(super) fn steps(self) -> &'static [RecoveryStep] {
        match self {
            Self::Explanation(_) => &[],
            Self::Recovery(steps) => steps,
        }
    }

    pub(super) fn text(self) -> Cow<'static, str> {
        match self {
            Self::Explanation(text) => Cow::Borrowed(text),
            Self::Recovery(steps) => steps
                .iter()
                .map(|step| step.instruction())
                .collect::<Vec<_>>()
                .join(" ")
                .into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Detail, RecoveryStep};

    #[test]
    fn the_plain_text_detail_includes_each_recovery_instruction_in_order() {
        use RecoveryStep::{CheckCardOnComputer, ReplaceIfReadOnly};

        let detail = Detail::Recovery(&[ReplaceIfReadOnly, CheckCardOnComputer]);
        assert_eq!(
            detail.text(),
            format!(
                "{} {}",
                ReplaceIfReadOnly.instruction(),
                CheckCardOnComputer.instruction()
            )
        );
    }
}
