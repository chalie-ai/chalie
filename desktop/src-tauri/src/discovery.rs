use serde::Serialize;

#[cfg(desktop)]
use crate::config::LOCAL_HOST;
#[cfg(target_vendor = "apple")]
use crate::config::{Scheme, ServerAddress};
#[cfg(target_vendor = "apple")]
use crate::server;
#[cfg(target_vendor = "apple")]
use astro_dnssd::{BrowseError, Service, ServiceBrowser, ServiceBrowserBuilder, ServiceEventType};
#[cfg(target_vendor = "apple")]
use std::collections::HashSet;
#[cfg(target_vendor = "apple")]
use std::net::IpAddr;
#[cfg(target_vendor = "apple")]
use std::time::{Duration, Instant};

#[cfg(target_vendor = "apple")]
const SERVICE_TYPE: &str = "_chalie._tcp";
#[cfg(target_vendor = "apple")]
const NAME_PREFIX: &str = "Chalie on ";
#[cfg(target_vendor = "apple")]
const SCHEME_PROPERTY: &str = "scheme";
#[cfg(target_vendor = "apple")]
const DOMAIN_PROPERTY: &str = "domain";
#[cfg(target_vendor = "apple")]
const BROWSE_TIME: Duration = Duration::from_secs(3);
#[cfg(target_vendor = "apple")]
const ADDRESS_TIME: Duration = Duration::from_secs(1);

#[derive(Debug, Serialize)]
pub(crate) struct DiscoveredServer {
    name: String,
    address: String,
    has_master_account: bool,
}

#[cfg(target_vendor = "apple")]
#[derive(Debug)]
struct Announcement {
    instance: String,
    name: String,
    scheme: Scheme,
    domain: Option<String>,
    port: u16,
    addresses: Vec<IpAddr>,
}

#[cfg(target_vendor = "apple")]
pub(crate) async fn discover() -> Vec<DiscoveredServer> {
    let announcements = match tauri::async_runtime::spawn_blocking(browsing).await {
        Ok(announcements) => announcements,
        Err(problem) => {
            log::warn!("the network was not searched: {problem}");
            return Vec::new();
        }
    };
    let mut seen = HashSet::new();
    let mut searches = Vec::new();
    for announcement in announcements {
        let mut checks = Vec::new();
        for host in hosts(&announcement) {
            let stated = format!("{}://{host}:{}", announcement.scheme, announcement.port);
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
                announcement.name.clone(),
                address,
            )));
        }
        searches.push(checks);
    }
    let mut servers = Vec::new();
    for checks in searches {
        for check in checks {
            match check.await {
                Ok(Some(server)) => {
                    servers.push(server);
                    break;
                }
                Ok(None) => {}
                Err(problem) => {
                    log::warn!("a found Chalie was never checked to the end: {problem}")
                }
            }
        }
    }
    servers.sort_by(|found, other| found.name.cmp(&other.name));
    servers
}

#[cfg(not(target_vendor = "apple"))]
pub(crate) async fn discover() -> Vec<DiscoveredServer> {
    log::info!("this platform does not look for Chalie on the network yet");
    Vec::new()
}

#[cfg(target_vendor = "apple")]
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

#[cfg(target_vendor = "apple")]
fn browsing() -> Vec<Announcement> {
    let browser = match ServiceBrowserBuilder::new(SERVICE_TYPE).browse() {
        Ok(browser) => browser,
        Err(problem) => {
            log::warn!("the network cannot be searched: {problem}");
            return Vec::new();
        }
    };
    collect(&browser)
}

#[cfg(target_vendor = "apple")]
fn collect(browser: &ServiceBrowser) -> Vec<Announcement> {
    let deadline = Instant::now() + BROWSE_TIME;
    let mut announcements: Vec<Announcement> = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match browser.recv_timeout(left) {
            Ok(service) => {
                if let Some(announcement) = announcement(&service) {
                    log::info!("announced: {announcement:?}");
                    announce(&mut announcements, announcement);
                }
            }
            Err(BrowseError::Timeout) => break,
            Err(problem) => {
                log::info!("the network search ended: {problem}");
                break;
            }
        }
    }
    announcements
}

#[cfg(target_vendor = "apple")]
fn announced_scheme(service: &Service) -> Scheme {
    match stated_property(service, SCHEME_PROPERTY) {
        Some(said) if said.eq_ignore_ascii_case(Scheme::Https.as_str()) => Scheme::Https,
        Some(said) if said.eq_ignore_ascii_case(Scheme::Http.as_str()) => Scheme::Http,
        Some(other) => {
            log::warn!("{other} is not a scheme Chalie is served over, so http is assumed");
            Scheme::Http
        }
        None => Scheme::Http,
    }
}

#[cfg(target_vendor = "apple")]
fn announced_domain(service: &Service) -> Option<String> {
    stated_property(service, DOMAIN_PROPERTY)
        .map(|domain| domain.trim().to_string())
        .filter(|domain| !domain.is_empty())
}

#[cfg(target_vendor = "apple")]
fn stated_property<'a>(service: &'a Service, wanted: &str) -> Option<&'a str> {
    service
        .txt_record
        .iter()
        .flatten()
        .find(|(said, _)| said.eq_ignore_ascii_case(wanted))
        .map(|(_, stated)| stated.as_str())
}

#[cfg(target_vendor = "apple")]
fn announce(announcements: &mut Vec<Announcement>, announcement: Announcement) {
    for found in announcements.iter_mut() {
        if found.instance != announcement.instance || found.port != announcement.port {
            continue;
        }
        for address in announcement.addresses {
            if !found.addresses.contains(&address) {
                found.addresses.push(address);
            }
        }
        return;
    }
    announcements.push(announcement);
}

#[cfg(target_vendor = "apple")]
fn announcement(service: &Service) -> Option<Announcement> {
    if service.event_type != ServiceEventType::Added {
        log::info!("{} stopped being announced", service.name);
        return None;
    }
    if service.hostname.is_empty() || service.port == 0 {
        log::info!("{} was found but never resolved", service.name);
        return None;
    }
    Some(Announcement {
        instance: service.name.clone(),
        name: instance_name(&service.name),
        scheme: announced_scheme(service),
        domain: announced_domain(service),
        port: service.port,
        addresses: addresses(service),
    })
}

#[cfg(target_vendor = "apple")]
fn hosts(announcement: &Announcement) -> Vec<String> {
    if announcement.scheme == Scheme::Https {
        if let Some(domain) = &announcement.domain {
            return vec![domain.clone()];
        }
    }
    #[cfg(desktop)]
    {
        let own = own_addresses();
        if announcement
            .addresses
            .iter()
            .any(|address| own.contains(address))
        {
            return vec![LOCAL_HOST.to_string()];
        }
    }
    ordered(&announcement.addresses)
}

#[cfg(target_vendor = "apple")]
fn addresses(service: &Service) -> Vec<IpAddr> {
    match service.resolve_socket_addrs(ADDRESS_TIME) {
        Ok(sockets) => sockets.into_iter().map(|socket| socket.ip()).collect(),
        Err(problem) => {
            log::info!("{} never said where it lives: {problem}", service.hostname);
            Vec::new()
        }
    }
}

#[cfg(desktop)]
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

#[cfg(target_vendor = "apple")]
fn instance_name(name: &str) -> String {
    name.strip_prefix(NAME_PREFIX)
        .unwrap_or(name)
        .trim()
        .to_string()
}

#[cfg(target_vendor = "apple")]
fn ordered(addresses: &[IpAddr]) -> Vec<String> {
    let mut ranked = addresses.to_vec();
    ranked.sort_by_key(|address| (standing(*address), written(*address)));
    ranked.iter().copied().map(written).collect()
}

#[cfg(target_vendor = "apple")]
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

#[cfg(target_vendor = "apple")]
fn written(address: IpAddr) -> String {
    match address {
        IpAddr::V4(address) => address.to_string(),
        IpAddr::V6(address) => format!("[{address}]"),
    }
}
