//! The sign-in settings' rules, decided from what the routes have already read and locked
//! (ADR 0004). Each says why a change is refused, or nothing when it may go ahead.

/// Why a sign-in settings change is refused.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The caller is not a current Admin.
    NotAdmin,
    /// Browsers offer no passkeys at the workshop's address.
    NoPasskeys,
}

/// An Admin can always reopen the workshop, even at a bare address.
pub fn require_sign_in(require: bool, passkeys: bool, admin: bool) -> Option<Refusal> {
    match (require, passkeys, admin) {
        (true, false, _) => Some(Refusal::NoPasskeys),
        (_, _, false) => Some(Refusal::NotAdmin),
        (_, _, true) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::Refusal;
    use super::require_sign_in;

    #[test]
    fn only_an_admin_changes_admission_and_closing_requires_passkeys() {
        assert_eq!(
            require_sign_in(false, false, false),
            Some(Refusal::NotAdmin)
        );
        assert_eq!(require_sign_in(false, false, true), None);
        assert_eq!(
            require_sign_in(true, false, true),
            Some(Refusal::NoPasskeys)
        );
        assert_eq!(require_sign_in(true, true, false), Some(Refusal::NotAdmin));
        assert_eq!(require_sign_in(true, true, true), None);
    }
}
