use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use anyhow::Context;
use axum_server::tls_rustls::RustlsConfig;
use tokio::time::{MissedTickBehavior, interval};

use crate::app::{AppState, log_addresses};
use crate::hostguard::allowed_hosts;
use crate::net;
use crate::tls::{self, ServerTls};

pub const LAN_REFRESH_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanView {
    pub ips: Vec<Ipv4Addr>,
    pub hosts: Vec<String>,
    pub tls: Option<Arc<ServerTls>>,
}

impl LanView {
    pub fn new(ips: Vec<Ipv4Addr>, tls: Option<Arc<ServerTls>>) -> LanView {
        let hosts = allowed_hosts(&ips);
        LanView { ips, hosts, tls }
    }
}

#[derive(Clone)]
pub struct LiveLan(Arc<RwLock<Arc<LanView>>>);

impl LiveLan {
    pub fn new(view: LanView) -> LiveLan {
        LiveLan(Arc::new(RwLock::new(Arc::new(view))))
    }

    pub fn current(&self) -> Arc<LanView> {
        Arc::clone(&self.0.read().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn replace(&self, view: LanView) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(view);
    }
}

pub fn next_view(
    current: &LanView,
    tls_dir: &Path,
    ips: Vec<Ipv4Addr>,
) -> anyhow::Result<Option<LanView>> {
    if ips == current.ips {
        return Ok(None);
    }
    let tls = match &current.tls {
        Some(tls) if !ips.is_empty() => Some(Arc::new(reissue_tls(tls, tls_dir, &ips)?)),
        other => other.clone(),
    };
    Ok(Some(LanView::new(ips, tls)))
}

fn reissue_tls(current: &ServerTls, tls_dir: &Path, ips: &[Ipv4Addr]) -> anyhow::Result<ServerTls> {
    let mut leaf = tls::ensure_leaf(tls_dir, &current.ca, ips)?;
    leaf.ip_changed |= current.leaf.ip_changed;
    Ok(ServerTls {
        ca: current.ca.clone(),
        leaf,
    })
}

pub async fn apply_lan_ips(
    state: &AppState,
    rustls: Option<&RustlsConfig>,
    ips: Vec<Ipv4Addr>,
) -> anyhow::Result<bool> {
    let current = state.lan.current();
    let tls_dir = state.data_dir.current().join(tls::TLS_DIR_NAME);
    let Some(next) = next_view(&current, &tls_dir, ips)? else {
        return Ok(false);
    };
    if let (Some(rustls), Some(old_tls), Some(new_tls)) = (rustls, &current.tls, &next.tls)
        && old_tls.leaf.cert_pem != new_tls.leaf.cert_pem
    {
        rustls
            .reload_from_pem(
                new_tls.leaf.cert_pem.clone().into_bytes(),
                new_tls.leaf.key_pem.clone().into_bytes(),
            )
            .await
            .context("Cannot load the new server certificate")?;
    }
    tracing::info!("The LAN addresses changed to {:?}", next.ips);
    log_addresses(&state.cfg, &next.ips);
    state.lan.replace(next);
    Ok(true)
}

pub async fn watch_lan(state: AppState, rustls: Option<RustlsConfig>) {
    let mut ticker = interval(LAN_REFRESH_INTERVAL);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    ticker.tick().await;
    loop {
        ticker.tick().await;
        if let Err(error) = apply_lan_ips(&state, rustls.as_ref(), net::lan_ipv4()).await {
            tracing::error!("Cannot refresh the LAN addresses: {error:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;
    use x509_parser::extensions::GeneralName;
    use x509_parser::pem::parse_x509_pem;

    use super::*;
    use crate::app::test_support::LAN_IP;
    use crate::tls::LeafFiles;

    const OTHER_LAN_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 40);

    fn view_with_tls_for(dir: &TempDir, cert_ips: &[Ipv4Addr], view_ips: Vec<Ipv4Addr>) -> LanView {
        let tls = tls::ensure_server_tls(dir.path(), cert_ips).unwrap();
        LanView::new(view_ips, Some(Arc::new(tls)))
    }

    fn next_of(dir: &TempDir, current: &LanView, ips: Vec<Ipv4Addr>) -> LanView {
        next_view(current, dir.path(), ips).unwrap().unwrap()
    }

    fn leaf_of(view: &LanView) -> &LeafFiles {
        &view.tls.as_ref().unwrap().leaf
    }

    fn san_ips_of(leaf: &LeafFiles) -> Vec<Ipv4Addr> {
        let (_, pem) = parse_x509_pem(leaf.cert_pem.as_bytes()).unwrap();
        let cert = pem.parse_x509().unwrap();
        cert.subject_alternative_name()
            .unwrap()
            .unwrap()
            .value
            .general_names
            .iter()
            .filter_map(|name| match name {
                GeneralName::IPAddress(bytes) => {
                    Some(Ipv4Addr::from(<[u8; 4]>::try_from(*bytes).unwrap()))
                }
                _ => None,
            })
            .collect()
    }

    fn loopback_hosts() -> Vec<String> {
        allowed_hosts(&[])
    }

    #[test]
    fn the_same_ips_give_no_new_view() {
        let dir = tempfile::tempdir().unwrap();
        let current = view_with_tls_for(&dir, &[LAN_IP], vec![LAN_IP]);
        assert_eq!(next_view(&current, dir.path(), vec![LAN_IP]).unwrap(), None);
    }

    #[test]
    fn the_first_ips_open_their_hosts_and_keep_the_leaf() {
        let dir = tempfile::tempdir().unwrap();
        let current = view_with_tls_for(&dir, &[LAN_IP], Vec::new());
        let next = next_of(&dir, &current, vec![LAN_IP]);
        assert!(next.hosts.contains(&LAN_IP.to_string()));
        assert_eq!(next.tls, current.tls);
    }

    #[test]
    fn another_ip_issues_a_leaf_naming_it_and_reports_the_change() {
        let dir = tempfile::tempdir().unwrap();
        let current = view_with_tls_for(&dir, &[LAN_IP], vec![LAN_IP]);
        let next = next_of(&dir, &current, vec![OTHER_LAN_IP]);
        assert_eq!(
            (
                san_ips_of(leaf_of(&next)),
                leaf_of(&next).ip_changed,
                next.hosts.contains(&OTHER_LAN_IP.to_string()),
            ),
            (vec![OTHER_LAN_IP, Ipv4Addr::LOCALHOST], true, true)
        );
        assert_ne!(leaf_of(&next).cert_pem, leaf_of(&current).cert_pem);
    }

    #[test]
    fn losing_every_ip_closes_the_lan_hosts_but_keeps_the_leaf_and_its_change_flag() {
        let dir = tempfile::tempdir().unwrap();
        let current = view_with_tls_for(&dir, &[LAN_IP], vec![LAN_IP]);
        let moved = next_of(&dir, &current, vec![OTHER_LAN_IP]);
        let lost = next_of(&dir, &moved, Vec::new());
        assert_eq!(lost.hosts, loopback_hosts());
        assert_eq!(lost.tls, moved.tls);
        assert!(leaf_of(&lost).ip_changed);
    }

    #[test]
    fn a_view_without_tls_changes_its_ips_and_hosts_only() {
        let dir = tempfile::tempdir().unwrap();
        let current = LanView::new(vec![LAN_IP], None);
        let next = next_of(&dir, &current, vec![OTHER_LAN_IP]);
        assert_eq!(
            (
                next.ips,
                next.hosts.contains(&OTHER_LAN_IP.to_string()),
                next.tls
            ),
            (vec![OTHER_LAN_IP], true, None)
        );
    }

    #[test]
    fn the_live_view_gives_the_view_it_was_last_given() {
        let live = LiveLan::new(LanView::new(vec![LAN_IP], None));
        live.replace(LanView::new(vec![OTHER_LAN_IP], None));
        assert_eq!(live.current().ips, vec![OTHER_LAN_IP]);
    }
}
