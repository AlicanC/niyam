//! A provider that runs everything on this machine. Regions and zones are made up, so
//! placement works the same way it will with a real provider: machines are spread over a
//! region's zones, and each region hands out addresses from its own loopback range
//! (`addresses "127.0.1.0/24"`), one IP each. A region without a range hands out ports on
//! 127.0.0.1.

use std::{
    collections::HashMap,
    io::ErrorKind,
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, UdpSocket},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use lokasetu_provider::{Address, Machine, Provider, Region, Result, Running, Sockets, Workload};

/// The port workloads listen on when their region has an address range. Each address has
/// its own IP, so they can share it. (macOS only lets root bind ports below 1024 on a
/// specific IP.)
pub const RANGE_PORT: u16 = 8443;

pub struct FakeProvider {
    name: String,
    regions: Vec<Region>,
    next_machine: AtomicUsize,
    next_zone: Mutex<HashMap<String, u32>>,
    next_ip: Mutex<HashMap<String, u32>>,
}

impl FakeProvider {
    pub fn new(name: impl Into<String>, regions: Vec<Region>) -> Self {
        Self {
            name: name.into(),
            regions,
            next_machine: AtomicUsize::new(1),
            next_zone: Mutex::new(HashMap::new()),
            next_ip: Mutex::new(HashMap::new()),
        }
    }

    fn region(&self, name: &str) -> Result<&Region> {
        self.regions
            .iter()
            .find(|region| region.name == name)
            .ok_or_else(|| format!("provider {} has no region {name}", self.name).into())
    }

    fn counter(map: &Mutex<HashMap<String, u32>>, key: &str) -> Result<u32> {
        let mut map = map.lock().map_err(|_| "counter poisoned")?;
        let next = map.entry(key.to_owned()).or_default();
        let current = *next;
        *next += 1;
        Ok(current)
    }
}

/// A port free for both TCP and UDP on 127.0.0.1, since workloads get both.
fn free_port() -> Result<u16> {
    for _ in 0..20 {
        let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = tcp.local_addr()?.port();
        if UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).is_ok() {
            return Ok(port);
        }
    }
    Err("no port is free for both TCP and UDP".into())
}

/// Bind TCP and UDP on `addr`, explaining how to fix a missing loopback alias.
fn bind(addr: SocketAddr) -> Result<Sockets> {
    let bound = TcpListener::bind(addr).and_then(|tcp| UdpSocket::bind(addr).map(|udp| (tcp, udp)));
    match bound {
        Ok((tcp, udp)) => {
            tcp.set_nonblocking(true)?;
            udp.set_nonblocking(true)?;
            Ok(Sockets { tcp, udp })
        }
        Err(error) if error.kind() == ErrorKind::AddrNotAvailable => Err(format!(
            "{} isn't set up on this machine. On macOS, add it to the loopback interface \
             (until the next restart):\n\n  sudo ifconfig lo0 alias {} up\n",
            addr.ip(),
            addr.ip()
        )
        .into()),
        Err(error) => Err(format!("can't listen on {addr}: {error}").into()),
    }
}

impl Provider for FakeProvider {
    fn name(&self) -> &str {
        &self.name
    }

    async fn allocate_machine(&self, region: &str) -> Result<Machine> {
        let spec = self.region(region)?;
        let index = Self::counter(&self.next_zone, region)?;
        let zone = spec.zones[index as usize % spec.zones.len()].clone();
        let id = format!("m{}", self.next_machine.fetch_add(1, Ordering::Relaxed));
        Ok(Machine {
            id,
            provider: self.name.clone(),
            region: region.to_owned(),
            zone,
        })
    }

    async fn allocate_address(&self, region: &str) -> Result<Address> {
        let spec = self.region(region)?;
        let (ip, port) = match spec.addresses {
            None => (Ipv4Addr::LOCALHOST, free_port()?),
            Some(range) => {
                let n = Self::counter(&self.next_ip, region)?;
                let ip = range
                    .host(n)
                    .ok_or_else(|| format!("{range} has no addresses left"))?;
                // Fail now, with the fix, rather than when the workload starts.
                drop(bind(SocketAddr::from((ip, RANGE_PORT)))?);
                (ip, RANGE_PORT)
            }
        };
        Ok(Address {
            provider: self.name.clone(),
            region: region.to_owned(),
            ip: IpAddr::V4(ip),
            port,
        })
    }

    /// Machines are this process: the workload runs as a task on the current runtime.
    async fn run(
        &self,
        machine: &Machine,
        address: &Address,
        workload: Workload,
    ) -> Result<Running> {
        if machine.provider != self.name || address.provider != self.name {
            return Err(format!(
                "{machine} or {address} doesn't belong to provider {}",
                self.name
            )
            .into());
        }
        let sockets = bind(address.socket())?;
        let mut tasks = tokio::task::JoinSet::new();
        tasks.spawn(workload(sockets));
        Ok(Running::new(tasks))
    }
}

#[cfg(test)]
mod tests {
    use lokasetu_provider::AddressRange;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    fn provider(addresses: Option<&str>) -> FakeProvider {
        FakeProvider::new(
            "local",
            vec![Region {
                name: "eu-north".into(),
                zones: vec!["a".into(), "b".into()],
                addresses: addresses.map(|a| AddressRange::parse(a).unwrap()),
            }],
        )
    }

    #[tokio::test]
    async fn spreads_machines_over_zones() -> Result<()> {
        let provider = provider(None);
        let mut zones = Vec::new();
        for _ in 0..3 {
            zones.push(provider.allocate_machine("eu-north").await?.zone);
        }
        assert_eq!(zones, ["a", "b", "a"]);
        assert!(provider.allocate_machine("mars").await.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn hands_out_ports_on_localhost_without_a_range() -> Result<()> {
        let address = provider(None).allocate_address("eu-north").await?;
        assert_eq!(address.ip, IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_ne!(address.port, RANGE_PORT);
        Ok(())
    }

    #[tokio::test]
    async fn hands_out_ips_from_the_range_until_it_runs_out() -> Result<()> {
        // 127.0.0.1 exists on every machine, so this runs without setup.
        let provider = provider(Some("127.0.0.1/32"));
        let address = provider.allocate_address("eu-north").await?;
        assert_eq!(
            address.socket(),
            SocketAddr::from((Ipv4Addr::LOCALHOST, RANGE_PORT))
        );
        let error = provider.allocate_address("eu-north").await.unwrap_err();
        assert_eq!(error.to_string(), "127.0.0.1/32 has no addresses left");
        Ok(())
    }

    #[tokio::test]
    async fn runs_a_workload_on_the_address() -> Result<()> {
        let provider = provider(None);
        let machine = provider.allocate_machine("eu-north").await?;
        let address = provider.allocate_address("eu-north").await?;
        // A workload that answers each TCP connection with "hi".
        let workload: Workload = Box::new(|sockets: Sockets| {
            Box::pin(async move {
                let listener = tokio::net::TcpListener::from_std(sockets.tcp).unwrap();
                while let Ok((mut stream, _)) = listener.accept().await {
                    let _ = stream.write_all(b"hi").await;
                }
            })
        });
        let running = provider.run(&machine, &address, workload).await?;

        let mut stream = tokio::net::TcpStream::connect(address.socket()).await?;
        let mut reply = [0; 2];
        stream.read_exact(&mut reply).await?;
        assert_eq!(&reply, b"hi");

        running.stop();
        Ok(())
    }
}
