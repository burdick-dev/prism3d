//! X1-series printers present an X.509 version 1 leaf, issued directly by a Bambu root. Rustls
//! only parses version 3, so these leaves are checked here: against a trust anchor, never against
//! a certificate the printer supplied.

use rustls::CertificateError;
use rustls::DigitallySignedStruct;
use rustls::Error;
use rustls::PeerMisbehaved;
use rustls::client::danger::HandshakeSignatureValid;
use rustls::crypto::WebPkiSupportedAlgorithms;
use rustls::pki_types::CertificateDer;
use rustls::pki_types::SignatureVerificationAlgorithm;
use rustls::pki_types::SubjectPublicKeyInfoDer;
use rustls::pki_types::UnixTime;
use x509_parser::asn1_rs::Any;
use x509_parser::prelude::{FromDer, SubjectPublicKeyInfo, X509Certificate, X509Version};

pub(super) fn is(certificate: &X509Certificate<'_>) -> bool {
    certificate.version() == X509Version::V1
}

/// The key of a version 1 leaf, for checking the handshake signature without Rustls parsing it.
pub(super) fn public_key<'a>(leaf: &'a CertificateDer<'_>) -> Option<SubjectPublicKeyInfoDer<'a>> {
    let (_, certificate) = X509Certificate::from_der(leaf).ok()?;
    let key = certificate.tbs_certificate.subject_pki.raw;
    is(&certificate).then_some(SubjectPublicKeyInfoDer::from(key))
}

/// Accept a leaf only when a trust anchor issued it, it is in date, and it has no extensions,
/// which a version 1 certificate cannot carry and this check would not honor.
pub(super) fn check(
    leaf: &X509Certificate<'_>,
    anchors: &[CertificateDer<'_>],
    now: UnixTime,
    algorithms: &[&dyn SignatureVerificationAlgorithm],
) -> Result<(), Error> {
    if !leaf.extensions().is_empty() || leaf.signature_algorithm != leaf.tbs_certificate.signature {
        return Err(invalid(CertificateError::BadEncoding));
    }
    check_dates(leaf, now)?;
    let signed_with = algorithm_id(leaf.as_raw(), 1)?;
    let candidates: Vec<_> = algorithms
        .iter()
        .copied()
        .filter(|candidate| candidate.signature_alg_id().as_ref() == signed_with)
        .collect();
    let mut issuers = anchors
        .iter()
        .filter_map(|anchor| X509Certificate::from_der(anchor).ok())
        .filter(|(_, anchor)| anchor.subject().as_raw() == leaf.issuer().as_raw())
        .peekable();
    if issuers.peek().is_none() {
        return Err(invalid(CertificateError::UnknownIssuer));
    }
    let signature = leaf.signature_value.as_ref();
    let signed = leaf.tbs_certificate.as_ref();
    issuers
        .any(|(_, anchor)| verify(&candidates, anchor.public_key().raw, signed, signature).is_ok())
        .then_some(())
        .ok_or(invalid(CertificateError::BadSignature))
}

fn check_dates(leaf: &X509Certificate<'_>, now: UnixTime) -> Result<(), Error> {
    let now = i64::try_from(now.as_secs()).unwrap_or(i64::MAX);
    if now < leaf.validity().not_before.timestamp() {
        return Err(invalid(CertificateError::NotValidYet));
    }
    if now > leaf.validity().not_after.timestamp() {
        return Err(invalid(CertificateError::Expired));
    }
    Ok(())
}

/// Rustls only offers this check for TLS 1.3. Like its own TLS 1.2 check, try every algorithm
/// the peer's scheme allows.
pub(super) fn verify_tls12_signature(
    message: &[u8],
    key: &SubjectPublicKeyInfoDer<'_>,
    dss: &DigitallySignedStruct,
    supported: &WebPkiSupportedAlgorithms,
) -> Result<HandshakeSignatureValid, Error> {
    let (_, candidates) = supported
        .mapping
        .iter()
        .find(|(scheme, _)| *scheme == dss.scheme)
        .ok_or(PeerMisbehaved::SignedHandshakeWithUnadvertisedSigScheme)?;
    verify(candidates, key, message, dss.signature())?;
    Ok(HandshakeSignatureValid::assertion())
}

/// Verify with the first candidate made for this kind of key, as Rustls does.
fn verify(
    candidates: &[&dyn SignatureVerificationAlgorithm],
    key: &[u8],
    message: &[u8],
    signature: &[u8],
) -> Result<(), Error> {
    let key_kind = algorithm_id(key, 0)?;
    let (_, key) = SubjectPublicKeyInfo::from_der(key).map_err(bad_encoding)?;
    candidates
        .iter()
        .find(|candidate| candidate.public_key_alg_id().as_ref() == key_kind)
        .and_then(|candidate| {
            candidate
                .verify_signature(key.subject_public_key.as_ref(), message, signature)
                .ok()
        })
        .ok_or(invalid(CertificateError::BadSignature))
}

/// The contents of the AlgorithmIdentifier after `skip` fields of a DER SEQUENCE, which is how
/// Rustls names an algorithm.
fn algorithm_id(sequence: &[u8], skip: usize) -> Result<&[u8], Error> {
    let (_, sequence) = Any::from_der(sequence).map_err(bad_encoding)?;
    let mut fields = sequence.data;
    for _ in 0..skip {
        (fields, _) = Any::from_der(fields).map_err(bad_encoding)?;
    }
    let (_, algorithm) = Any::from_der(fields).map_err(bad_encoding)?;
    Ok(algorithm.data)
}

fn bad_encoding<E>(_: E) -> Error {
    invalid(CertificateError::BadEncoding)
}

fn invalid(error: CertificateError) -> Error {
    Error::InvalidCertificate(error)
}
