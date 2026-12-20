use super::*;
use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, DnType, IsCa, KeyPair, KeyUsagePurpose,
};

const SERIAL: &str = "fixture-serial";

fn verifier(trust: BambuTrust, serial: &str) -> BambuCertificate {
    #[allow(deprecated)]
    let algorithms = rustls::crypto::ring::default_provider().signature_verification_algorithms;
    BambuCertificate {
        algorithms,
        trust,
        serial: serial.into(),
    }
}

fn check(
    verifier: &BambuCertificate,
    leaf: &CertificateDer<'_>,
    chain: &[CertificateDer<'_>],
) -> Result<ServerCertVerified, Error> {
    verifier.verify_server_cert(
        leaf,
        chain,
        &ServerName::try_from("127.0.0.1").unwrap(),
        &[],
        UnixTime::now(),
    )
}

#[test]
fn only_self_issued_manufacturer_anchors_are_trusted() {
    let trust = BambuTrust::default();
    assert_eq!(trust.0.roots.len(), 3);
    assert_eq!(trust.0.bundled.len(), 2);
    assert!(BambuTrust::from_roots([]).is_err());
}

#[test]
fn a_renewal_for_the_same_serial_works_but_a_different_serial_or_issuer_does_not() {
    let ca = test_support::bambu_ca();
    let trust = BambuTrust::from_roots([ca.certificate_der().into()]).unwrap();
    let checking = verifier(trust, SERIAL);
    let original = ca.issue(SERIAL);
    let renewal = ca.issue(SERIAL);
    assert_ne!(original.cert.der(), renewal.cert.der());
    assert!(check(&checking, original.cert.der(), &[]).is_ok());
    assert!(check(&checking, renewal.cert.der(), &[]).is_ok());

    let other_printer = ca.issue("fixture-other-serial");
    assert!(matches!(
        check(&checking, other_printer.cert.der(), &[]),
        Err(Error::InvalidCertificate(CertificateError::NotValidForName))
    ));
    let other_ca = test_support::TestCa::new();
    let untrusted = other_ca.issue(SERIAL);
    assert!(matches!(
        check(
            &checking,
            untrusted.cert.der(),
            &[other_ca.certificate_der().into()]
        ),
        Err(Error::InvalidCertificate(_))
    ));
}

#[test]
fn a_validated_intermediate_can_complete_a_later_leaf_only_camera_chain() {
    let root = CertifiedIssuer::self_signed(ca_params("Fixture root"), key()).unwrap();
    let intermediate =
        CertifiedIssuer::signed_by(ca_params("Fixture issuer"), key(), &root).unwrap();
    let trust = BambuTrust::from_roots([root.der().clone()]).unwrap();
    let printer = verifier(trust.clone(), SERIAL);
    let leaf_key = key();
    let mut params = CertificateParams::default();
    params.distinguished_name.push(DnType::CommonName, SERIAL);
    let leaf = params.signed_by(&leaf_key, &intermediate).unwrap();

    assert!(matches!(
        check(&printer, leaf.der(), &[]),
        Err(Error::InvalidCertificate(CertificateError::UnknownIssuer))
    ));
    assert!(check(&printer, leaf.der(), &[intermediate.der().clone()]).is_ok());
    let camera = verifier(trust.clone(), SERIAL);
    assert!(check(&camera, leaf.der(), &[]).is_ok());
    assert!(check(&verifier(trust, "another-serial"), leaf.der(), &[]).is_err());
}

#[test]
fn a_path_completed_with_cached_certificates_also_remembers_its_new_intermediate() {
    let root = CertifiedIssuer::self_signed(ca_params("Fixture root"), key()).unwrap();
    let parent = CertifiedIssuer::signed_by(ca_params("Fixture parent"), key(), &root).unwrap();
    let child = CertifiedIssuer::signed_by(ca_params("Fixture child"), key(), &parent).unwrap();
    let printer = verifier(
        BambuTrust::from_roots([root.der().clone()]).unwrap(),
        SERIAL,
    );
    let leaf_key = key();
    let mut params = CertificateParams::default();
    params.distinguished_name.push(DnType::CommonName, SERIAL);
    let first = params.signed_by(&leaf_key, &parent).unwrap();
    let second = params.signed_by(&leaf_key, &child).unwrap();

    assert!(check(&printer, first.der(), &[parent.der().clone()]).is_ok());
    assert!(check(&printer, second.der(), &[child.der().clone()]).is_ok());
    assert!(check(&printer, second.der(), &[]).is_ok());
}

fn ca_params(name: &str) -> CertificateParams {
    let mut params = CertificateParams::default();
    params.distinguished_name.push(DnType::CommonName, name);
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    params
}

fn key() -> KeyPair {
    KeyPair::generate().unwrap()
}
