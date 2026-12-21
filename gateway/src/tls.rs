use anyhow::{Context, Result};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::ServerConfig;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;
use tokio_rustls::TlsAcceptor;

/// Build a TLS acceptor from existing PEM cert/key files, or generate a self-signed
/// certificate on the fly (matching wechat-selkies' HTTPS port 3001 UX).
pub fn build_tls_acceptor(cert_path: Option<&Path>, key_path: Option<&Path>) -> Result<TlsAcceptor> {
    let _ = rustls::crypto::ring::default_provider().install_default();

    let (certs, key) = match (cert_path, key_path) {
        (Some(cert), Some(key)) if cert.exists() && key.exists() => {
            eprintln!(
                "[gateway] Loading TLS certificate from {} and {}",
                cert.display(),
                key.display()
            );
            load_pem_cert_and_key(cert, key)?
        }
        _ => {
            eprintln!("[gateway] Generating self-signed TLS certificate for HTTPS listener");
            generate_self_signed()?
        }
    };

    let mut cfg = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .context("Failed to build rustls ServerConfig")?;
    // HTTP/1.1 is required for transparent WebSocket Upgrade proxying.
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];

    Ok(TlsAcceptor::from(Arc::new(cfg)))
}

fn load_pem_cert_and_key(
    cert_path: &Path,
    key_path: &Path,
) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)> {
    let mut cert_reader = BufReader::new(
        File::open(cert_path)
            .with_context(|| format!("Failed to open TLS cert {}", cert_path.display()))?,
    );
    let certs: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut cert_reader)
        .collect::<std::result::Result<Vec<_>, _>>()
        .context("Failed to parse TLS certificate PEM")?;
    if certs.is_empty() {
        anyhow::bail!("No certificates found in {}", cert_path.display());
    }

    let mut key_reader = BufReader::new(
        File::open(key_path)
            .with_context(|| format!("Failed to open TLS key {}", key_path.display()))?,
    );
    let key = rustls_pemfile::private_key(&mut key_reader)
        .context("Failed to parse TLS private key PEM")?
        .with_context(|| format!("No private key found in {}", key_path.display()))?;

    Ok((certs, key))
}

fn generate_self_signed() -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)> {
    let mut sans = vec![
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
    ];
    if let Ok(hostname) = std::env::var("HOSTNAME") {
        let h = hostname.trim();
        if !h.is_empty() && !sans.iter().any(|s| s == h) {
            sans.push(h.to_string());
        }
    }
    let cert = rcgen::generate_simple_self_signed(sans)
        .context("Failed to generate self-signed TLS certificate")?;
    let cert_der = CertificateDer::from(cert.cert.der().to_vec());
    let key_der = PrivateKeyDer::try_from(cert.key_pair.serialize_der())
        .map_err(|e| anyhow::anyhow!("Failed to encode generated private key: {e}"))?;
    Ok((vec![cert_der], key_der))
}
