//! The operator selects a single literal IP and trust directory. Private
//! network endpoints always authenticate both sides. Never retry in plaintext.
use crate::files;
use anyhow::{Context, Result, ensure};
use clap::Args;
use reqwest::{blocking::Client, redirect::Policy};
use rustls::{
    ClientConfig, RootCertStore, ServerConfig,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    server::WebPkiClientVerifier,
};
use std::{
    net::Ipv4Addr,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio_rustls::TlsAcceptor;
use zeroize::Zeroizing;

#[derive(Args)]
pub struct Endpoint {
    /// Coordinator IPv4 address. Private networks require --tls-dir.
    #[arg(long, default_value = "127.0.0.1")]
    pub host: Ipv4Addr,
    #[arg(long, default_value_t = 8766)]
    pub port: u16,
    /// Operator-owned directory containing ca.pem, cert.pem and key.pem.
    #[arg(long)]
    pub tls_dir: Option<PathBuf>,
}
struct Credentials {
    roots: RootCertStore,
    chain: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
}
fn pem(dir: &Path, name: &str) -> Result<Zeroizing<Vec<u8>>> {
    let file = files::regular(dir, Path::new(name))?;
    let meta = file.metadata()?;
    ensure!(
        meta.uid() == rustix::process::getuid().as_raw() && meta.mode() & 0o022 == 0,
        "Use regular owned TLS files without group or other write access"
    );
    if name == "key.pem" {
        ensure!(files::private(&meta), "Use an unshared private key (0600)");
    }
    Ok(Zeroizing::new(super::read(file, 1024 * 1024)?))
}
fn certs(dir: &Path, name: &str) -> Result<Vec<CertificateDer<'static>>> {
    let data = pem(dir, name)?;
    let values =
        CertificateDer::pem_slice_iter(&data).collect::<std::result::Result<Vec<_>, _>>()?;
    ensure!(!values.is_empty(), "No TLS certificates in {name}");
    Ok(values)
}
impl Endpoint {
    fn credentials(&self) -> Result<Option<Credentials>> {
        ensure!(
            self.host == Ipv4Addr::LOCALHOST || self.host.is_private(),
            "Use 127.0.0.1 or a private IPv4 address"
        );
        let Some(dir) = &self.tls_dir else {
            ensure!(
                self.host == Ipv4Addr::LOCALHOST,
                "Private network sync requires --tls-dir"
            );
            return Ok(None);
        };
        let meta = dir.symlink_metadata()?;
        ensure!(
            meta.is_dir() && files::private(&meta),
            "Use an owned private TLS directory (0700)"
        );
        let mut roots = RootCertStore::empty();
        for cert in certs(dir, "ca.pem")? {
            roots.add(cert)?;
        }
        let chain = certs(dir, "cert.pem")?;
        let key =
            PrivateKeyDer::from_pem_slice(&pem(dir, "key.pem")?).context("Cannot read TLS key")?;
        Ok(Some(Credentials { roots, chain, key }))
    }
    pub fn server(&self) -> Result<Option<TlsAcceptor>> {
        let Some(c) = self.credentials()? else {
            return Ok(None);
        };
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let verifier =
            WebPkiClientVerifier::builder_with_provider(Arc::new(c.roots), provider.clone())
                .build()?;
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .with_client_cert_verifier(verifier)
            .with_single_cert(c.chain, c.key)?;
        Ok(Some(TlsAcceptor::from(Arc::new(config))))
    }
    pub fn client(&self) -> Result<(Client, String)> {
        ensure!(self.port > 0, "Invalid port");
        let mut builder = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .http1_only()
            .timeout(Duration::from_secs(120));
        let scheme = if let Some(c) = self.credentials()? {
            let config = ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::aws_lc_rs::default_provider(),
            ))
            .with_safe_default_protocol_versions()?
            .with_root_certificates(c.roots)
            .with_client_auth_cert(c.chain, c.key)?;
            builder = builder.https_only(true).use_preconfigured_tls(config);
            "https"
        } else {
            "http"
        };
        Ok((
            builder.build()?,
            format!("{scheme}://{}:{}/v1/", self.host, self.port),
        ))
    }
}
