use std::collections::HashSet;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use mdns_sd::{instance_name_unescaped, Receiver, ResolvedService, ServiceDaemon, ServiceEvent};
use serde::Serialize;

use crate::config::{Scheme, ServerAddress, LOCAL_HOST};
use crate::server;

const SERVICE_TYPE: &str = "_chalie._tcp.local.";
const NAME_PREFIX: &str = "Chalie on ";
const SCHEME_PROPERTY: &str = "scheme";
const DOMAIN_PROPERTY: &str = "domain";
const BROWSE_TIME: Duration = Duration::from_secs(3);

#[derive(Debug, Serialize)]
pub(crate) struct DiscoveredServer {
    name: String,
    address: String,
    has_master_account: bool,
}

#[derive(Debug)]
struct Announcement {
    name: String,
    scheme: Scheme,
    host: String,
    port: u16,
}

pub(crate) async fn discover() -> Vec<DiscoveredServer> {
    let announcements = match tauri::async_runtime::spawn_blocking(browsing).await {
        Ok(announcements) => announcements,
        Err(problem) => {
            log::warn!("the network was not searched: {problem}");
            return Vec::new();
        }
    };
    let mut seen = HashSet::new();
    let mut checks = Vec::new();
    for announcement in announcements {
        let stated = format!(
            "{}://{}:{}",
            announcement.scheme, announcement.host, announcement.port
        );
        let address = match ServerAddress::parse(&stated) {
            Ok(address) => address,
            Err(problem) => {
                log::warn!("{stated} is not a usable Chalie address: {problem}");
                continue;
            }
        };
        if !seen.insert(address.to_string()) {
            continue;
        }
        checks.push(tauri::async_runtime::spawn(answered(
            announcement.name,
            address,
        )));
    }
    let mut servers = Vec::new();
    for check in checks {
        match check.await {
            Ok(Some(server)) => servers.push(server),
            Ok(None) => {}
            Err(problem) => log::warn!("a found Chalie was never checked to the end: {problem}"),
        }
    }
    servers.sort_by(|found, other| found.name.cmp(&other.name));
    servers
}

async fn answered(name: String, address: ServerAddress) -> Option<DiscoveredServer> {
    let written = address.to_string();
    match server::probe(&address).await {
        Ok(status) => Some(DiscoveredServer {
            name,
            address: written,
            has_master_account: status.has_master_account,
        }),
        Err(problem) => {
            log::info!("{written} announced itself as a Chalie but did not answer: {problem}");
            None
        }
    }
}

fn browsing() -> Vec<Announcement> {
    let daemon = match ServiceDaemon::new() {
        Ok(daemon) => daemon,
        Err(problem) => {
            log::warn!("there is no mDNS daemon to search the network with: {problem}");
            return Vec::new();
        }
    };
    let announcements = match daemon.browse(SERVICE_TYPE) {
        Ok(receiver) => collect(&receiver, &own_addresses()),
        Err(problem) => {
            log::warn!("the network cannot be searched: {problem}");
            Vec::new()
        }
    };
    if let Err(problem) = daemon.stop_browse(SERVICE_TYPE) {
        log::warn!("the network search was not stopped cleanly: {problem}");
    }
    if let Err(problem) = daemon.shutdown() {
        log::warn!("the mDNS daemon did not shut down: {problem}");
    }
    announcements
}

fn collect(receiver: &Receiver<ServiceEvent>, own: &HashSet<IpAddr>) -> Vec<Announcement> {
    let deadline = Instant::now() + BROWSE_TIME;
    let mut announcements = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match receiver.recv_timeout(left) {
            Ok(ServiceEvent::ServiceResolved(service)) => {
                if let Some(announcement) = announcement(&service, own) {
                    log::info!("announced: {announcement:?}");
                    announcements.push(announcement);
                }
            }
            Ok(event) => log::info!("network event: {event:?}"),
            Err(problem) => {
                log::info!("the network search ended: {problem}");
                break;
            }
        }
    }
    announcements
}

fn announcement(service: &ResolvedService, own: &HashSet<IpAddr>) -> Option<Announcement> {
    let scheme = announced_scheme(service);
    let host = announced_host(service, own, scheme)?;
    Some(Announcement {
        name: instance_name(service.get_fullname()),
        scheme,
        host,
        port: service.get_port(),
    })
}

fn announced_scheme(service: &ResolvedService) -> Scheme {
    match service.get_property_val_str(SCHEME_PROPERTY) {
        Some(said) if said.eq_ignore_ascii_case(Scheme::Https.as_str()) => Scheme::Https,
        Some(said) if said.eq_ignore_ascii_case(Scheme::Http.as_str()) => Scheme::Http,
        Some(other) => {
            log::warn!("{other} is not a scheme Chalie is served over, so http is assumed");
            Scheme::Http
        }
        None => Scheme::Http,
    }
}

fn announced_host(
    service: &ResolvedService,
    own: &HashSet<IpAddr>,
    scheme: Scheme,
) -> Option<String> {
    if scheme == Scheme::Https {
        if let Some(domain) = announced_domain(service) {
            return Some(domain);
        }
    }
    if service
        .get_addresses()
        .iter()
        .map(|address| address.to_ip_addr())
        .any(|address| own.contains(&address))
    {
        return Some(LOCAL_HOST.to_string());
    }
    preferred_host(service)
}

fn announced_domain(service: &ResolvedService) -> Option<String> {
    service
        .get_property_val_str(DOMAIN_PROPERTY)
        .map(|domain| domain.trim().to_string())
        .filter(|domain| !domain.is_empty())
}

fn own_addresses() -> HashSet<IpAddr> {
    match if_addrs::get_if_addrs() {
        Ok(interfaces) => interfaces
            .into_iter()
            .map(|interface| interface.addr.ip())
            .collect(),
        Err(problem) => {
            log::warn!("the addresses of this computer could not be read: {problem}");
            HashSet::new()
        }
    }
}

fn instance_name(fullname: &str) -> String {
    let instance = instance_name_unescaped(fullname);
    instance
        .strip_prefix(NAME_PREFIX)
        .unwrap_or(&instance)
        .trim()
        .to_string()
}

fn preferred_host(service: &ResolvedService) -> Option<String> {
    service
        .get_addresses()
        .iter()
        .map(|address| address.to_ip_addr())
        .min_by_key(|address| (standing(*address), written(*address)))
        .map(written)
}

fn standing(address: IpAddr) -> u8 {
    match address {
        IpAddr::V4(address) if address.is_loopback() => 3,
        IpAddr::V4(address) if address.is_link_local() => 2,
        IpAddr::V4(_) => 0,
        IpAddr::V6(address) if address.is_loopback() => 5,
        IpAddr::V6(address) if address.segments()[0] & 0xffc0 == 0xfe80 => 4,
        IpAddr::V6(_) => 1,
    }
}

fn written(address: IpAddr) -> String {
    match address {
        IpAddr::V4(address) => address.to_string(),
        IpAddr::V6(address) => format!("[{address}]"),
    }
}
