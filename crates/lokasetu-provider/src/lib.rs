//! Providers give a project the resources it runs on: machines to run workloads and
//! addresses to reach them. `lokasetu-provider-fake` does it all on this machine; later ones
//! will be AWS, Hetzner and the like. Providers have no limits of their own: the project's
//! `limit` lines cap what it takes.
//!
//! Providers don't know what runs on their machines. They bind an address's sockets and hand
//! them to a [`Workload`]; Lokasetu decides what the workload serves.

use std::{
    fmt,
    future::Future,
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, UdpSocket},
    pin::Pin,
};

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// A region a provider offers, and where its addresses come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    pub name: String,
    pub zones: Vec<String>,
    /// Without a range, a provider picks addresses however it likes.
    pub addresses: Option<AddressRange>,
}

/// An IPv4 range such as `127.0.1.0/24`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddressRange {
    pub network: Ipv4Addr,
    pub prefix: u8,
}

impl AddressRange {
    pub fn parse(text: &str) -> Option<Self> {
        let (ip, prefix) = text.split_once('/')?;
        let (ip, prefix): (Ipv4Addr, u8) = (ip.parse().ok()?, prefix.parse().ok()?);
        if prefix > 32 {
            return None;
        }
        let mask = u32::MAX.checked_shl(32 - u32::from(prefix)).unwrap_or(0);
        Some(Self {
            network: Ipv4Addr::from(u32::from(ip) & mask),
            prefix,
        })
    }

    /// The `n`th usable host address (0-based). The network and broadcast addresses are
    /// skipped in ranges larger than two addresses.
    pub fn host(self, n: u32) -> Option<Ipv4Addr> {
        let size = 1u64 << (32 - u32::from(self.prefix));
        let (first, usable) = if size > 2 { (1, size - 2) } else { (0, size) };
        if u64::from(n) >= usable {
            return None;
        }
        let offset = u32::try_from(first + u64::from(n)).ok()?;
        Some(Ipv4Addr::from(u32::from(self.network) + offset))
    }
}

impl fmt::Display for AddressRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.network, self.prefix)
    }
}

/// Somewhere clients can reach a workload: an IP and port in a provider's region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub provider: String,
    pub region: String,
    pub ip: IpAddr,
    pub port: u16,
}

impl Address {
    pub fn socket(&self) -> SocketAddr {
        SocketAddr::new(self.ip, self.port)
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.socket())
    }
}

/// Somewhere workloads run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    pub id: String,
    pub provider: String,
    pub region: String,
    pub zone: String,
}

impl fmt::Display for Machine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}/{}/{}/{}",
            self.provider, self.region, self.zone, self.id
        )
    }
}

/// An address's sockets, bound and non-blocking: TCP and UDP on the same port.
pub struct Sockets {
    pub tcp: TcpListener,
    pub udp: UdpSocket,
}

/// What runs on a machine: given its address's sockets, a future that serves them until it
/// is stopped.
pub type Workload = Box<dyn FnOnce(Sockets) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send>;

/// A running workload. Dropping it stops the workload.
pub struct Running {
    tasks: tokio::task::JoinSet<()>,
}

impl Running {
    pub fn new(tasks: tokio::task::JoinSet<()>) -> Self {
        Self { tasks }
    }

    pub fn stop(mut self) {
        self.tasks.abort_all();
    }
}

pub trait Provider: Send + Sync {
    fn name(&self) -> &str;

    /// A machine in `region`. The provider picks the zone.
    fn allocate_machine(&self, region: &str) -> impl Future<Output = Result<Machine>> + Send;

    /// An address in `region`.
    fn allocate_address(&self, region: &str) -> impl Future<Output = Result<Address>> + Send;

    /// Run `workload` on `machine`, reachable at `address`.
    fn run(
        &self,
        machine: &Machine,
        address: &Address,
        workload: Workload,
    ) -> impl Future<Output = Result<Running>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_ranges_skip_network_and_broadcast() {
        let range = AddressRange::parse("127.0.1.7/24").unwrap();
        assert_eq!(range.to_string(), "127.0.1.0/24");
        assert_eq!(range.host(0), Some(Ipv4Addr::new(127, 0, 1, 1)));
        assert_eq!(range.host(253), Some(Ipv4Addr::new(127, 0, 1, 254)));
        assert_eq!(range.host(254), None);
        let single = AddressRange::parse("127.0.0.5/32").unwrap();
        assert_eq!(
            (single.host(0), single.host(1)),
            (Some(Ipv4Addr::new(127, 0, 0, 5)), None)
        );
        assert_eq!(AddressRange::parse("127.0.0.1"), None);
        assert_eq!(AddressRange::parse("127.0.0.1/33"), None);
    }
}
