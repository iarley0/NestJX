use nestjx_core::{Error, Limits};
use rustls::{
    ServerConfig,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    server::ParsedCertificate,
};
use tokio_rustls::TlsAcceptor;

#[derive(Debug)]
pub struct TlsConfig(ServerConfig);

impl TlsConfig {
    pub fn from_pem(cert: &[u8], key: &[u8]) -> Result<Self, Error> {
        let chain = CertificateDer::pem_slice_iter(cert)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| Error::Tls(format!("invalid tls.cert PEM: {e}")))?;
        if chain.is_empty() {
            return Err(Error::Tls(
                "tls.cert requires a PEM certificate chain".into(),
            ));
        }
        for certificate in &chain {
            ParsedCertificate::try_from(certificate)
                .map_err(|e| Error::Tls(format!("invalid tls.cert certificate: {e}")))?;
        }
        let key = PrivateKeyDer::from_pem_slice(key)
            .map_err(|_| Error::Tls("tls.key requires an unencrypted PEM private key".into()))?;
        #[expect(
            deprecated,
            reason = "ring supports the target matrix without system TLS libraries, using classical key exchange"
        )]
        let provider = rustls::crypto::ring::default_provider();
        let config = ServerConfig::builder_with_provider(provider.into())
            .with_safe_default_protocol_versions()
            .map_err(|e| Error::Tls(e.to_string()))?
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .map_err(|e| Error::Tls(format!("invalid tls.key or mismatch with tls.cert: {e}")))?;
        Ok(Self(config))
    }

    pub(super) fn acceptor(mut self, limits: &Limits) -> TlsAcceptor {
        if limits.max_concurrent_streams.is_some() {
            self.0.alpn_protocols.push(b"h2".to_vec());
        }
        self.0.alpn_protocols.push(b"http/1.1".to_vec());
        TlsAcceptor::from(std::sync::Arc::new(self.0))
    }
}
