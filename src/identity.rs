//! The certificate of this computer, made here the first time and kept in the
//! plugin's data folder, so that a phone that accepted it finds the same.
//! Browsers give the camera only to pages that come over https.

use std::collections::BTreeSet;
use std::fs;
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::Arc;

use rcgen::{
    CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, KeyPair,
    KeyUsagePurpose, SanType, PKCS_ECDSA_P256_SHA256,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::ServerConfig;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

const FILE: &str = "certificate.json";
/// Phones refuse a certificate valid for longer than 825 days.
const DAYS: i64 = 800;
/// Most addresses a certificate names: the oldest go first.
const ADDRESSES: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    /// The addresses it names, the last one added last.
    addresses: Vec<Ipv4Addr>,
    /// When it ends, in seconds since 1970.
    until: i64,
    certificate: Vec<u8>,
    key: Vec<u8>,
}

fn make(addresses: Vec<Ipv4Addr>, now: OffsetDateTime) -> Result<Kept, rcgen::Error> {
    let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;
    let mut params = CertificateParams::default();
    params.distinguished_name = DistinguishedName::new();
    params
        .distinguished_name
        .push(DnType::CommonName, "OpenRecord on this computer");
    params.subject_alt_names = vec![SanType::DnsName("localhost".try_into()?)];
    params
        .subject_alt_names
        .extend(addresses.iter().map(|ip| SanType::IpAddress((*ip).into())));
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    params.not_before = now - Duration::days(1);
    params.not_after = now + Duration::days(DAYS);
    let certificate = params.self_signed(&key)?;
    Ok(Kept {
        addresses,
        until: params.not_after.unix_timestamp(),
        certificate: certificate.der().to_vec(),
        key: key.serialize_der(),
    })
}

/// The certificate kept in `folder`, or a new one when there is none, when it
/// ends within a month or does not name `address`.
fn kept(folder: &Path, address: Ipv4Addr, now: OffsetDateTime) -> Result<Kept, rcgen::Error> {
    let path = folder.join(FILE);
    let old: Option<Kept> = fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let old = old.filter(|old| old.until > (now + Duration::days(30)).unix_timestamp());
    if let Some(old) = &old {
        if old.addresses.contains(&address) {
            return Ok(old.clone());
        }
    }
    let mut addresses = old.map(|old| old.addresses).unwrap_or_default();
    addresses.push(address);
    addresses.push(Ipv4Addr::LOCALHOST);
    let mut seen = BTreeSet::new();
    addresses.retain(|address| seen.insert(*address));
    let extra = addresses.len().saturating_sub(ADDRESSES);
    addresses.drain(..extra);
    let new = make(addresses, now)?;
    // Not kept, the phone warns again next time: nothing worse.
    if let Ok(bytes) = serde_json::to_vec(&new) {
        let _ = write_private(&path, &bytes);
    }
    Ok(new)
}

/// Write a file only its owner reads. On Windows the folder sees to it.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(bytes)
}

/// What the server needs to speak TLS as `address`.
pub fn tls(folder: &Path, address: Ipv4Addr) -> Result<Arc<ServerConfig>, String> {
    let kept = kept(folder, address, OffsetDateTime::now_utc()).map_err(|e| e.to_string())?;
    let chain = vec![CertificateDer::from(kept.certificate)];
    let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(kept.key));
    #[expect(
        deprecated,
        reason = "ring has no post-quantum key exchange; browsers agree on X25519 with it"
    )]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .map_err(|e| e.to_string())?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_certificate_stays_until_an_address_is_new_or_it_ends() {
        let folder = std::env::temp_dir().join(format!("or-mobile-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let now = OffsetDateTime::now_utc();
        let home = Ipv4Addr::new(192, 168, 1, 20);
        let first = kept(&folder, home, now).unwrap();
        assert_eq!(kept(&folder, home, now).unwrap(), first);
        let work = kept(&folder, Ipv4Addr::new(10, 0, 0, 2), now).unwrap();
        assert_ne!(work.certificate, first.certificate);
        assert!(work.addresses.contains(&home));
        assert_eq!(kept(&folder, home, now).unwrap(), work);
        let later = kept(&folder, home, now + Duration::days(DAYS - 10)).unwrap();
        assert_ne!(later, work);
        assert!(tls(&folder, home).is_ok());
        fs::write(folder.join(FILE), b"broken").unwrap();
        assert!(tls(&folder, home).is_ok());
        fs::remove_dir_all(&folder).unwrap();
    }
}
