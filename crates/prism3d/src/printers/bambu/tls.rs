//! TLS for a Bambu printer's MQTT broker and FTPS server. The printer's certificate comes from
//! Bambu's own authority, so it is accepted without a chain check; signatures in the handshake
//! are still verified.

use std::sync::Arc;

use rustls::ClientConfig;
use rustls::DigitallySignedStruct;
use rustls::SignatureScheme;
use rustls::client::danger::HandshakeSignatureValid;
use rustls::client::danger::ServerCertVerified;
use rustls::client::danger::ServerCertVerifier;
use rustls::crypto::WebPkiSupportedAlgorithms;
use rustls::pki_types::CertificateDer;
use rustls::pki_types::ServerName;
use rustls::pki_types::UnixTime;

pub fn config() -> Arc<ClientConfig> {
    Arc::new(build(rustls::DEFAULT_VERSIONS))
}

/// For the printer's FTPS server: TLS 1.2 only, which some printers' firmware needs, and one
/// config for a whole visit, so a data connection resumes the control connection's session.
pub fn files_config() -> Arc<ClientConfig> {
    Arc::new(build(&[&rustls::version::TLS12]))
}

fn build(versions: &[&'static rustls::SupportedProtocolVersion]) -> ClientConfig {
    // ring is the provider this service already uses. rustls deprecates it for lacking
    // post-quantum key exchange, which Bambu printers do not offer anyway.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let algorithms = provider.signature_verification_algorithms;
    ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(versions)
        .expect("ring supports TLS 1.2 and 1.3")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(BambuCertificate(algorithms)))
        .with_no_client_auth()
}

#[derive(Debug)]
struct BambuCertificate(WebPkiSupportedAlgorithms);

impl ServerCertVerifier for BambuCertificate {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.0)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.0)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.supported_schemes()
    }
}
