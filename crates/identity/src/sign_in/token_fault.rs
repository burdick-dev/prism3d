use jsonwebtoken::errors::{Error, ErrorKind};

/// Logs a fixed category for a rejected ID token without recording decoder payloads.
pub fn log_id_token_refusal(error: &Error, message: &'static str) {
    tracing::debug!(fault = category(error.kind()), "{message}");
}

fn category(kind: &ErrorKind) -> &'static str {
    match kind {
        ErrorKind::InvalidToken
        | ErrorKind::Base64(_)
        | ErrorKind::Json(_)
        | ErrorKind::Utf8(_) => "malformed",
        ErrorKind::InvalidSignature => "signature",
        ErrorKind::ExpiredSignature | ErrorKind::ImmatureSignature => "validity_period",
        ErrorKind::InvalidIssuer
        | ErrorKind::InvalidAudience
        | ErrorKind::InvalidSubject
        | ErrorKind::MissingRequiredClaim(_)
        | ErrorKind::InvalidClaimFormat(_) => "claim",
        _ => "verification",
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Debug;
    use std::sync::{Arc, Mutex};

    use jsonwebtoken::decode_header;
    use tracing::field::{Field, Visit};
    use tracing::{Event, Subscriber};
    use tracing_subscriber::layer::{Context, Layer, SubscriberExt};

    use super::*;

    #[derive(Default, Clone)]
    struct Fields(Arc<Mutex<Vec<(String, String)>>>);

    impl<S: Subscriber> Layer<S> for Fields {
        fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
            event.record(&mut Recorder(&mut self.0.lock().unwrap()));
        }
    }

    // Capture structured fields, including any accidentally logged decoder error.
    struct Recorder<'a>(&'a mut Vec<(String, String)>);

    impl Visit for Recorder<'_> {
        fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
            self.0.push((field.name().into(), format!("{value:?}")));
        }

        fn record_str(&mut self, field: &Field, value: &str) {
            self.0.push((field.name().into(), value.into()));
        }
    }

    #[test]
    fn unreadable_token_headers_do_not_log_the_untrusted_algorithm() {
        // The header decodes to {"alg":"fixture-only"}; the decoder quotes the invalid value.
        let error = decode_header("eyJhbGciOiJmaXh0dXJlLW9ubHkifQ.e30.c2ln").unwrap_err();
        assert!(matches!(error.kind(), ErrorKind::Json(_)));
        let fields = Fields::default();
        let subscriber = tracing_subscriber::registry().with(fields.clone());
        tracing::subscriber::with_default(subscriber, || {
            log_id_token_refusal(&error, "ID token rejected");
        });
        let fields = fields.0.lock().unwrap();
        let mut captured: Vec<_> = fields
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        captured.sort_unstable();
        assert_eq!(
            captured,
            [("fault", "malformed"), ("message", "ID token rejected")]
        );
    }

    #[test]
    fn token_failures_have_fixed_categories() {
        for (kind, expected) in [
            (ErrorKind::InvalidToken, "malformed"),
            (
                ErrorKind::Base64(base64::DecodeError::InvalidByte(0, b'!')),
                "malformed",
            ),
            (
                ErrorKind::Utf8(String::from_utf8(vec![0xff]).unwrap_err()),
                "malformed",
            ),
            (ErrorKind::InvalidSignature, "signature"),
            (ErrorKind::ExpiredSignature, "validity_period"),
            (ErrorKind::ImmatureSignature, "validity_period"),
            (ErrorKind::InvalidIssuer, "claim"),
            (ErrorKind::InvalidAudience, "claim"),
            (ErrorKind::InvalidSubject, "claim"),
            (ErrorKind::MissingRequiredClaim("private".into()), "claim"),
            (ErrorKind::InvalidClaimFormat("private".into()), "claim"),
            (ErrorKind::Provider("private".into()), "verification"),
        ] {
            assert_eq!(category(&kind), expected);
        }
    }
}
