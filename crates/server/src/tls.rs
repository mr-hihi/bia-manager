use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
#[cfg(windows)]
use std::process::Command;

use anyhow::Context;
use bia_core::ids::UtcMs;
use rcgen::{
    BasicConstraints, CertificateParams, CidrSubnet, DistinguishedName, DnType,
    ExtendedKeyUsagePurpose, GeneralSubtree, IsCa, Issuer, KeyPair, KeyUsagePurpose,
    NameConstraints, SanType,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;

use crate::clock;

pub const TLS_DIR_NAME: &str = "tls";
const CA_CERT_FILE: &str = "ca.crt";
const CA_KEY_FILE: &str = "ca.key";
const CA_META_FILE: &str = "ca.json";
const LEAF_CERT_FILE: &str = "leaf.crt";
const LEAF_KEY_FILE: &str = "leaf.key";
const LEAF_META_FILE: &str = "leaf.json";
const CA_COMMON_NAME: &str = "Quan ly Bi-a Local CA";
const LEAF_COMMON_NAME: &str = "Quan ly Bi-a";
const LOCALHOST: &str = "localhost";
const MINUTES_PER_DAY: u32 = 24 * 60;
const CA_VALID_DAYS: u32 = 3650;
const LEAF_VALID_DAYS: u32 = 800;
const LEAF_RENEW_DAYS_BEFORE_END: u32 = 30;
const BACKDATE_HOURS: u32 = 24;
const CA_PROFILE: u32 = 2;
const PERMITTED_IPV4: [(Ipv4Addr, u8); 4] = [
    (Ipv4Addr::new(10, 0, 0, 0), 8),
    (Ipv4Addr::new(172, 16, 0, 0), 12),
    (Ipv4Addr::new(192, 168, 0, 0), 16),
    (Ipv4Addr::new(127, 0, 0, 0), 8),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaFiles {
    pub cert_der: Vec<u8>,
    pub key_pem: String,
}

impl CaFiles {
    pub fn fingerprint(&self) -> String {
        Sha256::digest(&self.cert_der)
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(":")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeafFiles {
    pub cert_pem: String,
    pub key_pem: String,
    pub ip_changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerTls {
    pub ca: CaFiles,
    pub leaf: LeafFiles,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CaMeta {
    profile: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct LeafMeta {
    ips: Vec<Ipv4Addr>,
    not_after: UtcMs,
    prev_ips: Vec<Ipv4Addr>,
    ca_sha256: String,
}

struct StoredLeaf {
    meta: LeafMeta,
    cert_pem: String,
    key_pem: String,
}

pub fn ensure_server_tls(dir: &Path, ips: &[Ipv4Addr]) -> anyhow::Result<ServerTls> {
    let ca = ensure_ca(dir)?;
    let leaf = ensure_leaf(dir, &ca, ips)?;
    Ok(ServerTls { ca, leaf })
}

pub fn ensure_ca(dir: &Path) -> anyhow::Result<CaFiles> {
    fs::create_dir_all(dir)
        .with_context(|| format!("Cannot create the certificate folder {}", dir.display()))?;
    restrict_dir_to_owner(dir);
    if let Some(ca) = load_ca(dir)? {
        return Ok(ca);
    }
    tracing::info!(
        "Creating a local certificate authority in {}",
        dir.display()
    );
    create_ca(dir, clock::now())
}

pub fn ensure_leaf(dir: &Path, ca: &CaFiles, ips: &[Ipv4Addr]) -> anyhow::Result<LeafFiles> {
    let now = clock::now();
    let ca_sha256 = format!("{:x}", Sha256::digest(&ca.cert_der));
    let stored = load_leaf(dir)?;
    let stored_meta = stored.as_ref().map(|leaf| &leaf.meta);
    let wanted_ips = choose_leaf_ips(stored_meta, ips);
    let ip_changed = stored_meta.is_some_and(|meta| meta.ips != wanted_ips);
    if let Some(leaf) = stored
        .as_ref()
        .filter(|leaf| !ip_changed && is_leaf_current(&leaf.meta, &ca_sha256, now))
    {
        return Ok(LeafFiles {
            cert_pem: leaf.cert_pem.clone(),
            key_pem: leaf.key_pem.clone(),
            ip_changed: false,
        });
    }
    let prev_ips = match stored_meta {
        Some(meta) if ip_changed => meta.ips.clone(),
        Some(meta) => meta.prev_ips.clone(),
        None => Vec::new(),
    };
    let meta = LeafMeta {
        ips: wanted_ips,
        not_after: now.plus_minutes(LEAF_VALID_DAYS * MINUTES_PER_DAY),
        prev_ips,
        ca_sha256,
    };
    tracing::info!("Issuing the server certificate for {:?}", meta.ips);
    let leaf = issue_leaf(dir, ca, meta, now)?;
    Ok(LeafFiles {
        cert_pem: leaf.cert_pem,
        key_pem: leaf.key_pem,
        ip_changed,
    })
}

fn choose_leaf_ips(stored: Option<&LeafMeta>, ips: &[Ipv4Addr]) -> Vec<Ipv4Addr> {
    let wanted_ips = private_ips_sorted(ips);
    match stored {
        Some(meta) if wanted_ips.is_empty() => private_ips_sorted(&meta.ips),
        _ => wanted_ips,
    }
}

fn private_ips_sorted(ips: &[Ipv4Addr]) -> Vec<Ipv4Addr> {
    let mut private_ips: Vec<Ipv4Addr> = ips.iter().copied().filter(Ipv4Addr::is_private).collect();
    private_ips.sort_unstable();
    private_ips.dedup();
    private_ips
}

fn is_leaf_current(meta: &LeafMeta, ca_sha256: &str, now: UtcMs) -> bool {
    meta.ca_sha256 == ca_sha256
        && now.plus_minutes(LEAF_RENEW_DAYS_BEFORE_END * MINUTES_PER_DAY) < meta.not_after
}

fn load_ca(dir: &Path) -> anyhow::Result<Option<CaFiles>> {
    let cert_der = read_if_present(&dir.join(CA_CERT_FILE))?;
    let key_bytes = read_if_present(&dir.join(CA_KEY_FILE))?;
    let meta_bytes = read_if_present(&dir.join(CA_META_FILE))?;
    let Some(cert_der) = cert_der else {
        return Ok(None);
    };
    if !is_current_ca_profile(meta_bytes.as_deref()) {
        tracing::warn!(
            "Replacing the local CA made before profile {CA_PROFILE}; phones must install the new certificate"
        );
        return Ok(None);
    }
    let Some(key_bytes) = key_bytes else {
        return Ok(None);
    };
    let key_pem = String::from_utf8(key_bytes)
        .ok()
        .filter(|key_pem| KeyPair::from_pem(key_pem).is_ok());
    if key_pem.is_none() {
        tracing::warn!("The local CA key in {} is unreadable", dir.display());
    }
    Ok(key_pem.map(|key_pem| CaFiles { cert_der, key_pem }))
}

fn is_current_ca_profile(meta_bytes: Option<&[u8]>) -> bool {
    meta_bytes
        .and_then(|bytes| serde_json::from_slice::<CaMeta>(bytes).ok())
        .is_some_and(|meta| meta.profile >= CA_PROFILE)
}

fn create_ca(dir: &Path, now: UtcMs) -> anyhow::Result<CaFiles> {
    let key = KeyPair::generate()?;
    let mut params = ca_params();
    params.not_before = to_offset_date_time(now.minus_hours(BACKDATE_HOURS))?;
    params.not_after = to_offset_date_time(now.plus_minutes(CA_VALID_DAYS * MINUTES_PER_DAY))?;
    let cert = params.self_signed(&key)?;
    let ca = CaFiles {
        cert_der: cert.der().to_vec(),
        key_pem: key.serialize_pem(),
    };
    write_private_file(&dir.join(CA_KEY_FILE), ca.key_pem.as_bytes())?;
    write_private_file(&dir.join(CA_CERT_FILE), &ca.cert_der)?;
    write_private_file(
        &dir.join(CA_META_FILE),
        &serde_json::to_vec_pretty(&CaMeta {
            profile: CA_PROFILE,
        })?,
    )?;
    Ok(ca)
}

fn ca_params() -> CertificateParams {
    let mut params = CertificateParams::default();
    params.distinguished_name = common_name(CA_COMMON_NAME);
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.name_constraints = Some(ca_name_constraints());
    params.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    params
}

fn ca_name_constraints() -> NameConstraints {
    let permitted_subtrees = PERMITTED_IPV4
        .iter()
        .map(|(network, prefix)| {
            GeneralSubtree::IpAddress(CidrSubnet::from_v4_prefix(network.octets(), *prefix))
        })
        .chain([GeneralSubtree::DnsName(String::from(LOCALHOST))])
        .collect();
    NameConstraints {
        permitted_subtrees,
        excluded_subtrees: Vec::new(),
    }
}

fn load_leaf(dir: &Path) -> anyhow::Result<Option<StoredLeaf>> {
    let meta = read_if_present(&dir.join(LEAF_META_FILE))?;
    let cert = read_if_present(&dir.join(LEAF_CERT_FILE))?;
    let key = read_if_present(&dir.join(LEAF_KEY_FILE))?;
    let (Some(meta), Some(cert), Some(key)) = (meta, cert, key) else {
        return Ok(None);
    };
    let parsed = serde_json::from_slice::<LeafMeta>(&meta)
        .ok()
        .zip(String::from_utf8(cert).ok())
        .zip(String::from_utf8(key).ok());
    if parsed.is_none() {
        tracing::warn!("The server certificate in {} is unreadable", dir.display());
    }
    Ok(parsed.map(|((meta, cert_pem), key_pem)| StoredLeaf {
        meta,
        cert_pem,
        key_pem,
    }))
}

fn issue_leaf(dir: &Path, ca: &CaFiles, meta: LeafMeta, now: UtcMs) -> anyhow::Result<StoredLeaf> {
    let issuer = Issuer::new(ca_params(), KeyPair::from_pem(&ca.key_pem)?);
    let key = KeyPair::generate()?;
    let cert = leaf_params(&meta, now)?.signed_by(&key, &issuer)?;
    let leaf = StoredLeaf {
        meta,
        cert_pem: cert.pem(),
        key_pem: key.serialize_pem(),
    };
    write_private_file(&dir.join(LEAF_KEY_FILE), leaf.key_pem.as_bytes())?;
    write_private_file(&dir.join(LEAF_CERT_FILE), leaf.cert_pem.as_bytes())?;
    write_private_file(
        &dir.join(LEAF_META_FILE),
        &serde_json::to_vec_pretty(&leaf.meta)?,
    )?;
    Ok(leaf)
}

fn leaf_params(meta: &LeafMeta, now: UtcMs) -> anyhow::Result<CertificateParams> {
    let mut params = CertificateParams::default();
    params.distinguished_name = common_name(LEAF_COMMON_NAME);
    params.subject_alt_names = meta
        .ips
        .iter()
        .chain([&Ipv4Addr::LOCALHOST])
        .map(|ip| SanType::IpAddress(IpAddr::V4(*ip)))
        .chain([SanType::DnsName(LOCALHOST.try_into()?)])
        .collect();
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    params.use_authority_key_identifier_extension = true;
    params.not_before = to_offset_date_time(now.minus_hours(BACKDATE_HOURS))?;
    params.not_after = to_offset_date_time(meta.not_after)?;
    Ok(params)
}

fn common_name(name: &str) -> DistinguishedName {
    let mut distinguished_name = DistinguishedName::new();
    distinguished_name.push(DnType::CommonName, name);
    distinguished_name
}

fn to_offset_date_time(at: UtcMs) -> anyhow::Result<OffsetDateTime> {
    Ok(OffsetDateTime::from_unix_timestamp(at.0.div_euclid(1000))?)
}

pub fn owner_only_acl_args(dir: &Path, account: &str) -> Vec<OsString> {
    vec![
        dir.as_os_str().to_owned(),
        OsString::from("/inheritance:r"),
        OsString::from("/grant:r"),
        OsString::from(format!("{account}:(OI)(CI)F")),
    ]
}

#[cfg(unix)]
pub(crate) fn restrict_dir_to_owner(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Err(error) = fs::set_permissions(dir, fs::Permissions::from_mode(0o700)) {
        tracing::warn!(
            "Cannot restrict the folder {} to its owner: {error}",
            dir.display()
        );
    }
}

#[cfg(windows)]
pub(crate) fn restrict_dir_to_owner(dir: &Path) {
    let Some(account) = windows_account() else {
        tracing::warn!(
            "Cannot tell the Windows account, so {} keeps its inherited access",
            dir.display()
        );
        return;
    };
    match Command::new("icacls")
        .args(owner_only_acl_args(dir, &account))
        .output()
    {
        Ok(output) if output.status.success() => {}
        Ok(output) => tracing::warn!(
            "icacls could not restrict {} to its owner: {}",
            dir.display(),
            String::from_utf8_lossy(&output.stdout).trim()
        ),
        Err(error) => tracing::warn!(
            "Cannot run icacls to restrict {} to its owner: {error}",
            dir.display()
        ),
    }
}

#[cfg(windows)]
fn windows_account() -> Option<String> {
    let user = std::env::var("USERNAME")
        .ok()
        .filter(|name| !name.is_empty())?;
    Some(
        match std::env::var("USERDOMAIN")
            .ok()
            .filter(|name| !name.is_empty())
        {
            Some(domain) => format!("{domain}\\{user}"),
            None => user,
        },
    )
}

fn read_if_present(path: &Path) -> anyhow::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("Cannot read {}", path.display())),
    }
}

pub(crate) fn write_private_file(path: &Path, contents: &[u8]) -> anyhow::Result<()> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .context("The file to write has no name")?;
    let temp_path = path.with_file_name(format!("{file_name}.tmp"));
    let mut file = private_file_options()
        .open(&temp_path)
        .with_context(|| format!("Cannot write {}", temp_path.display()))?;
    file.write_all(contents)?;
    file.sync_all()?;
    fs::rename(&temp_path, path).with_context(|| format!("Cannot write {}", path.display()))
}

#[cfg(unix)]
fn private_file_options() -> OpenOptions {
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true).mode(0o600);
    options
}

#[cfg(not(unix))]
fn private_file_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    options
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use tempfile::TempDir;
    use x509_parser::certificate::X509Certificate;
    use x509_parser::extensions::GeneralName;
    use x509_parser::parse_x509_certificate;
    use x509_parser::pem::parse_x509_pem;

    use super::*;

    const LAN_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 15);
    const OTHER_LAN_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 40);
    const SECONDS_PER_DAY: i64 = 86_400;

    struct Issued {
        _dir: TempDir,
        ca: CaFiles,
        leaf: LeafFiles,
    }

    fn issue_for(ips: &[Ipv4Addr]) -> Issued {
        let dir = tempfile::tempdir().unwrap();
        let tls = ensure_server_tls(dir.path(), ips).unwrap();
        Issued {
            _dir: dir,
            ca: tls.ca,
            leaf: tls.leaf,
        }
    }

    fn with_leaf<T>(leaf: &LeafFiles, read: impl FnOnce(&X509Certificate) -> T) -> T {
        let (_, pem) = parse_x509_pem(leaf.cert_pem.as_bytes()).unwrap();
        read(&pem.parse_x509().unwrap())
    }

    fn with_ca<T>(ca: &CaFiles, read: impl FnOnce(&X509Certificate) -> T) -> T {
        read(&parse_x509_certificate(&ca.cert_der).unwrap().1)
    }

    fn san_names_of(leaf: &LeafFiles) -> Vec<String> {
        with_leaf(leaf, |cert| {
            cert.subject_alternative_name()
                .unwrap()
                .unwrap()
                .value
                .general_names
                .iter()
                .map(|name| match name {
                    GeneralName::IPAddress(bytes) => {
                        Ipv4Addr::from(<[u8; 4]>::try_from(*bytes).unwrap()).to_string()
                    }
                    GeneralName::DNSName(dns) => (*dns).to_owned(),
                    other => format!("{other:?}"),
                })
                .collect()
        })
    }

    fn server_auth_and_valid_days(leaf: &LeafFiles) -> (bool, bool, i64) {
        with_leaf(leaf, |cert| {
            let eku = cert.extended_key_usage().unwrap().unwrap().value;
            let validity = cert.validity();
            let span = validity.not_after.timestamp() - validity.not_before.timestamp();
            (eku.server_auth, eku.client_auth, span / SECONDS_PER_DAY)
        })
    }

    fn is_leaf_signed_by_ca(issued: &Issued) -> bool {
        with_ca(&issued.ca, |ca| {
            with_leaf(&issued.leaf, |leaf| {
                leaf.issuer() == ca.subject()
                    && leaf.verify_signature(Some(ca.public_key())).is_ok()
            })
        })
    }

    fn is_ca_certificate(ca: &CaFiles) -> bool {
        with_ca(ca, |cert| {
            cert.basic_constraints()
                .unwrap()
                .is_some_and(|constraints| constraints.value.ca)
        })
    }

    fn ensure_twice(
        first_ips: &[Ipv4Addr],
        second_ips: &[Ipv4Addr],
    ) -> (LeafFiles, LeafFiles, TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let ca = ensure_ca(dir.path()).unwrap();
        let first = ensure_leaf(dir.path(), &ca, first_ips).unwrap();
        let second = ensure_leaf(dir.path(), &ca, second_ips).unwrap();
        (first, second, dir)
    }

    fn stored_meta(dir: &TempDir) -> LeafMeta {
        serde_json::from_slice(&fs::read(dir.path().join(LEAF_META_FILE)).unwrap()).unwrap()
    }

    fn leaf_after_its_end_comes_within(days: u32) -> (LeafFiles, LeafFiles) {
        let dir = tempfile::tempdir().unwrap();
        let ca = ensure_ca(dir.path()).unwrap();
        let first = ensure_leaf(dir.path(), &ca, &[LAN_IP]).unwrap();
        let meta = LeafMeta {
            not_after: clock::now().plus_minutes(days * MINUTES_PER_DAY),
            ..stored_meta(&dir)
        };
        fs::write(
            dir.path().join(LEAF_META_FILE),
            serde_json::to_vec(&meta).unwrap(),
        )
        .unwrap();
        (first, ensure_leaf(dir.path(), &ca, &[LAN_IP]).unwrap())
    }

    fn cas_of_two_calls() -> (CaFiles, CaFiles) {
        let dir = tempfile::tempdir().unwrap();
        (
            ensure_ca(dir.path()).unwrap(),
            ensure_ca(dir.path()).unwrap(),
        )
    }

    fn tls_after_the_ca_files_are_changed(change: impl FnOnce(&Path)) -> (ServerTls, Issued) {
        let dir = tempfile::tempdir().unwrap();
        let first = ensure_server_tls(dir.path(), &[LAN_IP]).unwrap();
        change(dir.path());
        let second = ensure_server_tls(dir.path(), &[LAN_IP]).unwrap();
        (
            first,
            Issued {
                _dir: dir,
                ca: second.ca,
                leaf: second.leaf,
            },
        )
    }

    fn remove_ca_key(dir: &Path) {
        fs::remove_file(dir.join(CA_KEY_FILE)).unwrap();
    }

    fn remove_ca_meta(dir: &Path) {
        fs::remove_file(dir.join(CA_META_FILE)).unwrap();
    }

    fn write_first_ca_profile(dir: &Path) {
        fs::write(dir.join(CA_META_FILE), r#"{"profile":1}"#).unwrap();
    }

    fn ca_after_its_key_is_damaged() -> (CaFiles, CaFiles) {
        let dir = tempfile::tempdir().unwrap();
        let first = ensure_ca(dir.path()).unwrap();
        fs::write(dir.path().join(CA_KEY_FILE), "not a key").unwrap();
        (first, ensure_ca(dir.path()).unwrap())
    }

    #[cfg(unix)]
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[cfg(unix)]
    fn issued_tls_dir() -> (TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let tls_dir = dir.path().join(TLS_DIR_NAME);
        ensure_server_tls(&tls_dir, &[LAN_IP]).unwrap();
        (dir, tls_dir)
    }

    #[cfg(unix)]
    fn modes_of_the_tls_files() -> Vec<u32> {
        let (_dir, tls_dir) = issued_tls_dir();
        [
            CA_CERT_FILE,
            CA_KEY_FILE,
            CA_META_FILE,
            LEAF_CERT_FILE,
            LEAF_KEY_FILE,
            LEAF_META_FILE,
        ]
        .map(|name| mode_of(&tls_dir.join(name)))
        .to_vec()
    }

    fn path_length_of_the_ca(ca: &CaFiles) -> Option<u32> {
        with_ca(ca, |cert| {
            cert.basic_constraints()
                .unwrap()
                .and_then(|constraints| constraints.value.path_len_constraint)
        })
    }

    fn name_constraints_of_the_ca(ca: &CaFiles) -> (bool, Vec<String>, bool) {
        with_ca(ca, |cert| {
            let constraints = cert.name_constraints().unwrap().unwrap();
            let permitted = constraints
                .value
                .permitted_subtrees
                .as_ref()
                .unwrap()
                .iter()
                .map(|subtree| match &subtree.base {
                    GeneralName::IPAddress(bytes) => {
                        let (network, mask) = bytes.split_at(4);
                        format!(
                            "{}/{}",
                            Ipv4Addr::from(<[u8; 4]>::try_from(network).unwrap()),
                            Ipv4Addr::from(<[u8; 4]>::try_from(mask).unwrap())
                        )
                    }
                    GeneralName::DNSName(dns) => (*dns).to_owned(),
                    other => format!("{other:?}"),
                })
                .collect();
            (
                constraints.critical,
                permitted,
                constraints.value.excluded_subtrees.is_none(),
            )
        })
    }

    #[test]
    fn the_leaf_names_every_lan_ip_then_loopback_and_localhost() {
        assert_eq!(
            san_names_of(&issue_for(&[OTHER_LAN_IP, LAN_IP]).leaf),
            ["192.168.1.15", "192.168.1.40", "127.0.0.1", "localhost"]
        );
    }

    #[test]
    fn the_leaf_is_for_server_auth_only_and_valid_801_days_from_a_day_before_issue() {
        assert_eq!(
            server_auth_and_valid_days(&issue_for(&[LAN_IP]).leaf),
            (true, false, 801)
        );
    }

    #[test]
    fn the_leaf_is_signed_by_the_ca() {
        assert!(is_leaf_signed_by_ca(&issue_for(&[LAN_IP])));
    }

    #[test]
    fn the_ca_certificate_is_a_ca() {
        assert!(is_ca_certificate(&issue_for(&[LAN_IP]).ca));
    }

    #[test]
    fn the_fingerprint_is_the_sha256_of_the_ca_certificate_in_capital_hex_pairs() {
        let ca = CaFiles {
            cert_der: b"abc".to_vec(),
            key_pem: String::new(),
        };
        let fingerprint = ca.fingerprint();
        assert!(fingerprint.starts_with("BA:78:16:BF"));
        assert!(fingerprint.ends_with("15:AD"));
        assert_eq!(fingerprint.len(), 95);
    }

    #[test]
    fn the_ca_may_not_issue_another_ca() {
        assert_eq!(path_length_of_the_ca(&issue_for(&[LAN_IP]).ca), Some(0));
    }

    #[test]
    fn the_ca_is_limited_to_private_networks_loopback_and_localhost() {
        assert_eq!(
            name_constraints_of_the_ca(&issue_for(&[LAN_IP]).ca),
            (
                true,
                vec![
                    String::from("10.0.0.0/255.0.0.0"),
                    String::from("172.16.0.0/255.240.0.0"),
                    String::from("192.168.0.0/255.255.0.0"),
                    String::from("127.0.0.0/255.0.0.0"),
                    String::from("localhost"),
                ],
                true
            )
        );
    }

    #[test]
    fn the_leaf_names_private_lan_ips_only() {
        assert_eq!(
            san_names_of(&issue_for(&[Ipv4Addr::new(100, 64, 3, 7), LAN_IP]).leaf),
            ["192.168.1.15", "127.0.0.1", "localhost"]
        );
    }

    #[test]
    fn a_first_leaf_reports_no_ip_change() {
        assert!(!issue_for(&[LAN_IP]).leaf.ip_changed);
    }

    #[test]
    fn the_ca_is_created_once_and_read_back_after() {
        let (first, second) = cas_of_two_calls();
        assert_eq!(first, second);
    }

    #[test]
    fn a_damaged_ca_key_gives_a_new_ca() {
        let (first, second) = ca_after_its_key_is_damaged();
        assert_ne!(first.cert_der, second.cert_der);
    }

    #[test]
    fn a_ca_without_its_profile_file_is_replaced() {
        let (first, replaced) = tls_after_the_ca_files_are_changed(remove_ca_meta);
        assert_ne!(first.ca.cert_der, replaced.ca.cert_der);
        assert!(is_leaf_signed_by_ca(&replaced));
    }

    #[test]
    fn a_ca_of_the_first_profile_is_replaced() {
        let (first, replaced) = tls_after_the_ca_files_are_changed(write_first_ca_profile);
        assert_ne!(first.ca.cert_der, replaced.ca.cert_der);
        assert!(is_leaf_signed_by_ca(&replaced));
    }

    #[test]
    fn the_same_ips_keep_the_leaf() {
        let (first, second, _dir) = ensure_twice(&[LAN_IP], &[LAN_IP]);
        assert_eq!(second, first);
    }

    #[test]
    fn another_ip_issues_a_new_leaf_and_reports_the_change() {
        let (first, second, dir) = ensure_twice(&[LAN_IP], &[OTHER_LAN_IP]);
        assert_ne!(second.cert_pem, first.cert_pem);
        assert!(second.ip_changed);
        assert_eq!(
            (stored_meta(&dir).ips, stored_meta(&dir).prev_ips),
            (vec![OTHER_LAN_IP], vec![LAN_IP])
        );
    }

    #[test]
    fn no_lan_ip_keeps_the_leaf_of_the_last_ips() {
        let (first, second, dir) = ensure_twice(&[LAN_IP], &[]);
        assert_eq!(second, first);
        assert_eq!(stored_meta(&dir).ips, vec![LAN_IP]);
    }

    #[test]
    fn only_a_non_private_ip_keeps_the_leaf_of_the_last_ips() {
        let (first, second, dir) = ensure_twice(&[LAN_IP], &[Ipv4Addr::new(100, 64, 3, 7)]);
        assert_eq!(second, first);
        assert_eq!(stored_meta(&dir).ips, vec![LAN_IP]);
    }

    #[test]
    fn a_leaf_ending_within_30_days_is_issued_again_without_an_ip_change() {
        let (first, renewed) = leaf_after_its_end_comes_within(10);
        assert_ne!(renewed.cert_pem, first.cert_pem);
        assert!(!renewed.ip_changed);
    }

    #[test]
    fn a_leaf_ending_after_30_days_is_kept() {
        let (first, kept) = leaf_after_its_end_comes_within(40);
        assert_eq!(kept, first);
    }

    #[test]
    fn a_new_ca_issues_a_new_leaf_signed_by_it() {
        let (first, issued) = tls_after_the_ca_files_are_changed(remove_ca_key);
        assert_ne!(issued.leaf.cert_pem, first.leaf.cert_pem);
        assert!(is_leaf_signed_by_ca(&issued));
    }

    #[cfg(unix)]
    #[test]
    fn every_tls_file_is_readable_by_its_owner_only() {
        assert_eq!(modes_of_the_tls_files(), vec![0o600; 6]);
    }

    #[cfg(unix)]
    #[test]
    fn the_tls_folder_is_open_to_its_owner_only() {
        let (_dir, tls_dir) = issued_tls_dir();
        assert_eq!(mode_of(&tls_dir), 0o700);
    }

    #[test]
    fn the_windows_acl_drops_inheritance_and_grants_the_account_full_control() {
        assert_eq!(
            owner_only_acl_args(Path::new("C:\\data\\tls"), "QUAN\\thu ngan"),
            [
                "C:\\data\\tls",
                "/inheritance:r",
                "/grant:r",
                "QUAN\\thu ngan:(OI)(CI)F"
            ]
        );
    }
}
