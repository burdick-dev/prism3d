//! The sign-in settings' rules, decided from what the routes have already read and locked
//! (ADR 0004). Each says why a change is refused, or nothing when it may go ahead.

/// Why a sign-in settings change is refused.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The caller is not signed in, or their way in has gone.
    NotSignedIn,
    /// Browsers offer no passkeys at the workshop's address.
    NoPasskeys,
    /// It would leave sign-in required with no way for anyone to sign in.
    LastWayIn,
}

/// While sign-in is required, only a caller who is still signed in changes anything.
pub fn caller(required: bool, signed_in: bool) -> Option<Refusal> {
    (required && !signed_in).then_some(Refusal::NotSignedIn)
}

/// Sign-in is required only where browsers offer passkeys, and only by someone signed in, so the
/// workshop is never closed to everyone.
pub fn require_sign_in(require: bool, passkeys: bool, signed_in: bool) -> Option<Refusal> {
    match (require, passkeys, signed_in) {
        (false, _, _) => None,
        (true, false, _) => Some(Refusal::NoPasskeys),
        (true, true, false) => Some(Refusal::NotSignedIn),
        (true, true, true) => None,
    }
}

/// While sign-in is required, a provider is turned off only if another enabled provider or a
/// passkey still lets someone sign in.
pub fn turn_off_provider(
    required: bool,
    other_providers: i64,
    any_passkey: bool,
) -> Option<Refusal> {
    (required && other_providers == 0 && !any_passkey).then_some(Refusal::LastWayIn)
}

#[cfg(test)]
mod tests {
    use super::Refusal;
    use super::caller;
    use super::require_sign_in;
    use super::turn_off_provider;

    #[test]
    fn while_sign_in_is_required_only_someone_signed_in_changes_anything() {
        assert_eq!(caller(false, false), None);
        assert_eq!(caller(true, true), None);
        assert_eq!(caller(true, false), Some(Refusal::NotSignedIn));
    }

    #[test]
    fn sign_in_is_required_only_with_passkeys_and_by_someone_signed_in() {
        assert_eq!(require_sign_in(false, false, false), None);
        assert_eq!(
            require_sign_in(true, false, true),
            Some(Refusal::NoPasskeys)
        );
        assert_eq!(
            require_sign_in(true, true, false),
            Some(Refusal::NotSignedIn)
        );
        assert_eq!(require_sign_in(true, true, true), None);
    }

    #[test]
    fn the_last_way_in_stays_while_sign_in_is_required() {
        assert_eq!(turn_off_provider(false, 0, false), None);
        assert_eq!(turn_off_provider(true, 1, false), None);
        assert_eq!(turn_off_provider(true, 0, true), None);
        assert_eq!(turn_off_provider(true, 0, false), Some(Refusal::LastWayIn));
    }
}
