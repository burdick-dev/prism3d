//! Version 1 leaves: what the verifier accepts, and whole handshakes against a peer serving one.

use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::PrivateKeyDer;
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tokio_rustls::TlsAcceptor;

use super::tests::{SERIAL, check, verifier};
use super::*;

const WAIT: Duration = Duration::from_secs(3);

fn at(seconds: u64) -> UnixTime {
    UnixTime::since_unix_epoch(std::time::Duration::from_secs(seconds))
}

fn rejection(
    verifier: &BambuCertificate,
    leaf: Vec<u8>,
    chain: &[CertificateDer<'_>],
) -> CertificateError {
    match check(verifier, &leaf.into(), chain) {
        Err(Error::InvalidCertificate(error)) => error,
        Ok(_) => panic!("unexpectedly accepted the certificate"),
        Err(_) => panic!("expected an invalid certificate error"),
    }
}

#[test]
fn a_version_1_leaf_is_trusted_only_for_its_serial_and_only_from_a_trust_anchor() {
    let ca = test_support::bambu_ca();
    let trust = BambuTrust::from_roots([ca.certificate_der().into()]).unwrap();
    let printer = verifier(trust.clone(), SERIAL);
    let leaf = ca.issue_v1(SERIAL).der;
    let (_, parsed) = X509Certificate::from_der(&leaf).unwrap();
    assert_eq!(parsed.version(), x509_parser::prelude::X509Version::V1);
    assert!(check(&printer, &leaf.clone().into(), &[]).is_ok());
    assert!(check(&printer, &ca.issue_v1(SERIAL).der.into(), &[]).is_ok());

    assert_eq!(
        rejection(&verifier(trust, "another-serial"), leaf, &[]),
        CertificateError::NotValidForName
    );
    // Another issuer with the anchor's name, but not its key.
    let impostor = test_support::TestCa::default();
    assert_eq!(
        rejection(
            &printer,
            impostor.issue_v1(SERIAL).der,
            &[impostor.certificate_der().into()]
        ),
        CertificateError::BadSignature
    );
    // A certificate the printer supplies cannot vouch for a version 1 leaf.
    let intermediate = ca.intermediate();
    assert_eq!(
        rejection(
            &printer,
            intermediate.issue_v1(SERIAL).der,
            &[intermediate.certificate_der().into()]
        ),
        CertificateError::UnknownIssuer
    );
}

#[test]
fn a_version_1_leaf_is_refused_outside_its_dates() {
    let ca = test_support::bambu_ca();
    let printer = verifier(
        BambuTrust::from_roots([ca.certificate_der().into()]).unwrap(),
        SERIAL,
    );
    let leaf = CertificateDer::from(ca.issue_v1(SERIAL).der);
    let name = ServerName::try_from("127.0.0.1").unwrap();
    // The fixture is valid from 1975 until 4096.
    for (now, expected) in [
        (at(0), CertificateError::NotValidYet),
        (at(100_000_000_000), CertificateError::Expired),
        (at(u64::MAX), CertificateError::Expired),
    ] {
        assert_eq!(
            printer
                .verify_server_cert(&leaf, &[], &name, &[], now)
                .unwrap_err(),
            Error::InvalidCertificate(expected)
        );
    }
}

#[test]
fn a_version_1_leaf_that_was_altered_or_is_malformed_is_refused() {
    let ca = test_support::bambu_ca();
    let printer = verifier(
        BambuTrust::from_roots([ca.certificate_der().into()]).unwrap(),
        SERIAL,
    );
    let leaf = ca.issue_v1(SERIAL).der;

    let mut altered = leaf.clone();
    *altered.last_mut().unwrap() ^= 1;
    assert_eq!(
        rejection(&printer, altered, &[]),
        CertificateError::BadSignature
    );

    let mut trailing = leaf.clone();
    trailing.push(0);
    assert_eq!(
        rejection(&printer, trailing, &[]),
        CertificateError::BadEncoding
    );

    // The algorithm named beside the signature must be the one the issuer signed over. The
    // byte after this prefix is 2 for ecdsa-with-SHA256 and 3 for ecdsa-with-SHA384.
    let ecdsa_with_sha2 = [0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03];
    let mut renamed = leaf;
    let outer = renamed
        .windows(7)
        .rposition(|oid| oid == ecdsa_with_sha2)
        .unwrap();
    renamed[outer + 7] ^= 1;
    assert_eq!(
        rejection(&printer, renamed, &[]),
        CertificateError::BadEncoding
    );

    assert_eq!(
        rejection(&printer, ca.issue_v1_with_extensions(SERIAL).der, &[]),
        CertificateError::BadEncoding
    );
}

/// What an X1-series printer serves. `key` is the leaf's own unless the peer is an impostor.
pub(crate) fn legacy_acceptor(
    leaf: &test_support::LegacyLeaf,
    key: &rcgen::KeyPair,
) -> TlsAcceptor {
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let key = provider
        .key_provider
        .load_private_key(PrivateKeyDer::Pkcs8(key.serialize_der().into()))
        .unwrap();
    // Rustls cannot parse a version 1 leaf to compare it with its key, so skip that comparison.
    let serving = rustls::sign::CertifiedKey::new(vec![leaf.der.clone().into()], key);
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(rustls::sign::SingleCertAndKey::from(serving)));
    TlsAcceptor::from(Arc::new(config))
}

/// The client's side of one handshake: the version agreed, or why it was refused.
async fn handshake(
    listener: &TcpListener,
    acceptor: TlsAcceptor,
    config: Arc<rustls::ClientConfig>,
) -> Result<Option<rustls::ProtocolVersion>, std::io::Error> {
    let address = listener.local_addr().unwrap();
    let name = rustls::pki_types::ServerName::try_from("127.0.0.1").unwrap();
    let serving = async {
        let (tcp, _) = listener.accept().await.unwrap();
        acceptor.accept(tcp).await
    };
    let connecting = async {
        let tcp = TcpStream::connect(address).await.unwrap();
        tokio_rustls::TlsConnector::from(config)
            .connect(name, tcp)
            .await
    };
    let (_served, connected) = timeout(WAIT, async { tokio::join!(serving, connecting) })
        .await
        .unwrap();
    connected.map(|tls| tls.get_ref().1.protocol_version())
}

#[tokio::test]
async fn a_version_1_leaf_is_accepted_only_from_the_peer_holding_its_key() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ca = test_support::bambu_ca();
    let trust = BambuTrust::from_roots([ca.certificate_der().into()]).unwrap();
    let leaf = ca.issue_v1(SERIAL);
    let stolen = rcgen::KeyPair::generate().unwrap();
    // MQTT and the camera agree TLS 1.3 with this fixture; files are held to TLS 1.2.
    for (config, version) in [
        (trust.config(SERIAL), rustls::ProtocolVersion::TLSv1_3),
        (trust.files_config(SERIAL), rustls::ProtocolVersion::TLSv1_2),
    ] {
        let own = legacy_acceptor(&leaf, &leaf.signing_key);
        let agreed = handshake(&listener, own, config.clone()).await.unwrap();
        assert_eq!(agreed, Some(version));

        let impostor = legacy_acceptor(&leaf, &stolen);
        let refused = handshake(&listener, impostor, config).await.unwrap_err();
        assert!(
            matches!(
                refused
                    .get_ref()
                    .and_then(|e| e.downcast_ref::<rustls::Error>()),
                Some(rustls::Error::InvalidCertificate(
                    rustls::CertificateError::BadSignature
                ))
            ),
            "{refused}"
        );
    }
}
