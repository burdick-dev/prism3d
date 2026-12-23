//! One certificate policy for a Bambu printer's MQTT, camera, and file connections.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use rustls::CertificateError;
use rustls::ClientConfig;
use rustls::DigitallySignedStruct;
use rustls::Error;
use rustls::RootCertStore;
use rustls::SignatureScheme;
use rustls::client::danger::HandshakeSignatureValid;
use rustls::client::danger::ServerCertVerified;
use rustls::client::danger::ServerCertVerifier;
use rustls::client::verify_server_cert_signed_by_trust_anchor;
use rustls::crypto::WebPkiSupportedAlgorithms;
use rustls::pki_types::CertificateDer;
use rustls::pki_types::ServerName;
use rustls::pki_types::UnixTime;
use rustls::pki_types::pem::PemObject;
use rustls::server::ParsedCertificate;
use x509_parser::prelude::{FromDer, X509Certificate};

#[cfg(test)]
mod tests;
mod v1;
#[cfg(test)]
mod v1_tests;
#[cfg(test)]
pub(crate) use v1_tests::legacy_acceptor;

const CA_BUNDLE: &[u8] = include_bytes!("printer-ca.pem");
const MAX_INTERMEDIATES: usize = 32;
const MAX_CACHED_CERTIFICATE: usize = 8 * 1024;

/// Trust anchors and a bounded cache of intermediate chains shared across a workshop's
/// printer connections. Peer-supplied certificates are never added to the trust anchors.
#[derive(Clone, Debug)]
pub struct BambuTrust(Arc<Cas>);

#[derive(Debug)]
struct Cas {
    roots: RootCertStore,
    anchors: Vec<CertificateDer<'static>>,
    bundled: Vec<CertificateDer<'static>>,
    cached: Mutex<VecDeque<CertificateDer<'static>>>,
}

impl Default for BambuTrust {
    fn default() -> Self {
        let mut roots = Vec::new();
        let mut bundled = Vec::new();
        for cert in CertificateDer::pem_slice_iter(CA_BUNDLE) {
            let cert = cert.expect("the bundled Bambu CA PEM is valid");
            let (_, parsed) =
                X509Certificate::from_der(&cert).expect("the bundled Bambu CA is valid");
            if parsed.subject() == parsed.issuer() {
                roots.push(cert);
            } else {
                // The vendor bundle includes cross-signed CAs. Those are chain inputs only.
                bundled.push(cert);
            }
        }
        Self::new(roots, bundled).expect("the bundled Bambu trust anchors are valid")
    }
}

impl BambuTrust {
    /// Construct a separate trust domain. Loopback fixtures use their own CA.
    pub fn from_roots(
        roots: impl IntoIterator<Item = CertificateDer<'static>>,
    ) -> Result<Self, Error> {
        Self::new(roots, Vec::new())
    }

    fn new(
        anchors: impl IntoIterator<Item = CertificateDer<'static>>,
        bundled: Vec<CertificateDer<'static>>,
    ) -> Result<Self, Error> {
        let anchors: Vec<_> = anchors.into_iter().collect();
        let mut roots = RootCertStore::empty();
        for anchor in &anchors {
            roots.add(anchor.clone())?;
        }
        if roots.is_empty() {
            return Err(Error::General("no Bambu trust anchors".into()));
        }
        Ok(Self(Arc::new(Cas {
            roots,
            anchors,
            bundled,
            cached: Mutex::new(VecDeque::new()),
        })))
    }

    pub fn config(&self, serial: &str) -> Arc<ClientConfig> {
        self.build(serial, rustls::DEFAULT_VERSIONS)
    }

    /// TLS 1.2 only for FTPS. Reuse the whole config for control and data, so a data connection
    /// can resume the control connection's session under the same printer identity.
    pub fn files_config(&self, serial: &str) -> Arc<ClientConfig> {
        self.build(serial, &[&rustls::version::TLS12])
    }

    fn build(
        &self,
        serial: &str,
        versions: &[&'static rustls::SupportedProtocolVersion],
    ) -> Arc<ClientConfig> {
        #[expect(
            deprecated,
            reason = "the rest of the service uses ring, and Bambu LAN printers do not offer post-quantum exchanges"
        )]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let verifier = BambuCertificate {
            algorithms: provider.signature_verification_algorithms,
            trust: self.clone(),
            serial: serial.into(),
        };
        Arc::new(
            ClientConfig::builder_with_provider(provider)
                .with_protocol_versions(versions)
                .expect("ring supports TLS 1.2 and 1.3")
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(verifier))
                .with_no_client_auth(),
        )
    }
}

pub(crate) fn is_certificate_error(error: &std::io::Error) -> bool {
    matches!(
        error
            .get_ref()
            .and_then(|error| error.downcast_ref::<Error>()),
        Some(Error::InvalidCertificate(_))
    )
}

#[derive(Debug)]
struct BambuCertificate {
    algorithms: WebPkiSupportedAlgorithms,
    trust: BambuTrust,
    serial: Box<str>,
}

impl BambuCertificate {
    fn path(
        &self,
        leaf: &ParsedCertificate<'_>,
        chain: &[CertificateDer<'_>],
        now: UnixTime,
    ) -> Result<(), Error> {
        verify_server_cert_signed_by_trust_anchor(
            leaf,
            &self.trust.0.roots,
            chain,
            now,
            self.algorithms.all,
        )
    }

    fn check_chain(
        &self,
        leaf: &ParsedCertificate<'_>,
        intermediates: &[CertificateDer<'_>],
        now: UnixTime,
    ) -> Result<(), Error> {
        let mut chain = intermediates.to_vec();
        chain.extend(self.trust.0.bundled.iter().cloned());
        match self.path(leaf, &chain, now) {
            Ok(()) => {}
            Err(Error::InvalidCertificate(CertificateError::UnknownIssuer)) => {
                // Some cameras omit the intermediate supplied by the same printer's MQTT/FTPS
                // service. Even with cached inputs, verify the entire path to a Bambu root again.
                if let Ok(cache) = self.trust.0.cached.lock() {
                    chain.extend(cache.iter().cloned());
                }
                self.path(leaf, &chain, now)?;
            }
            Err(error) => return Err(error),
        }
        self.trust.0.remember(intermediates);
        Ok(())
    }
}

impl Cas {
    fn remember(&self, supplied: &[CertificateDer<'_>]) {
        let Ok(mut cache) = self.cached.lock() else {
            return;
        };
        for candidate in supplied {
            if candidate.len() > MAX_CACHED_CERTIFICATE
                || cache
                    .iter()
                    .any(|saved| saved.as_ref() == candidate.as_ref())
            {
                continue;
            }
            if cache.len() == MAX_INTERMEDIATES {
                cache.pop_front();
            }
            cache.push_back(candidate.clone().into_owned());
        }
    }
}

fn parse<'a>(leaf: &'a CertificateDer<'_>) -> Result<X509Certificate<'a>, Error> {
    match X509Certificate::from_der(leaf) {
        Ok(([], certificate)) => Ok(certificate),
        _ => Err(Error::InvalidCertificate(CertificateError::BadEncoding)),
    }
}

fn check_serial(certificate: &X509Certificate<'_>, expected: &str) -> Result<(), Error> {
    // Bambu LAN certificates identify printers by one exact serial in the subject CN, not by
    // their address or the TLS server name. Reject a missing or ambiguous identity.
    let mut names = certificate.subject().iter_common_name();
    let actual = names.next().and_then(|name| name.as_str().ok());
    if expected.is_empty() || actual != Some(expected) || names.next().is_some() {
        return Err(Error::InvalidCertificate(CertificateError::NotValidForName));
    }
    Ok(())
}

impl ServerCertVerifier for BambuCertificate {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let leaf = parse(end_entity)?;
        check_serial(&leaf, &self.serial)?;
        if v1::is(&leaf) {
            v1::check(&leaf, &self.trust.0.anchors, now, self.algorithms.all)?;
        } else {
            self.check_chain(
                &ParsedCertificate::try_from(end_entity)?,
                intermediates,
                now,
            )?;
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        match v1::public_key(cert) {
            Some(key) => v1::verify_tls12_signature(message, &key, dss, &self.algorithms),
            None => rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms),
        }
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        match v1::public_key(cert) {
            Some(key) => rustls::crypto::verify_tls13_signature_with_raw_key(
                message,
                &key,
                dss,
                &self.algorithms,
            ),
            None => rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms),
        }
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}
