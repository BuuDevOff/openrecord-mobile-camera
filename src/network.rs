//! The addresses of this computer on its local networks.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};

/// One address of this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub address: Ipv4Addr,
    /// The name the system gives the network card.
    pub name: String,
}

/// OpenRecord starts a plugin with an empty environment, and the sockets of
/// Windows do not start without `SystemRoot`. To call first, before any
/// thread.
pub fn prepare() {
    #[cfg(windows)]
    if std::env::var_os("SystemRoot").is_none() {
        let folder = windows_folder().unwrap_or_else(|| r"C:\Windows".to_owned());
        std::env::set_var("SystemRoot", folder);
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn windows_folder() -> Option<String> {
    let mut path = [0_u16; 260];
    // SAFETY: the buffer is valid for the call, which is given its length.
    let length = unsafe {
        windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW(Some(&mut path))
    };
    let path = path.get(..usize::try_from(length).ok()?)?;
    String::from_utf16(path)
        .ok()
        .filter(|path| !path.is_empty())
}

/// Whether `address` belongs to a network at home or at work, or to this
/// computer: nothing else is served.
#[must_use]
pub fn is_local(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
        IpAddr::V6(_) => false,
    }
}

/// A network made by a virtual machine or a container: no phone is on it.
fn is_virtual(name: &str) -> bool {
    let name = name.to_lowercase();
    [
        "vethernet",
        "wsl",
        "hyper-v",
        "virtual",
        "vmware",
        "vmnet",
        "docker",
        "br-",
        "veth",
    ]
    .iter()
    .any(|part| name.contains(part))
}

/// The address the system would leave by. A UDP socket that is told where to
/// send and sends nothing: no packet leaves.
fn main_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // An address reserved for documentation: nobody has it.
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) => Some(address),
        IpAddr::V6(_) => None,
    }
}

/// `places` with the most likely first.
fn sorted(mut places: Vec<Place>, main: Option<Ipv4Addr>) -> Vec<Place> {
    places.retain(|place| is_local(place.address.into()) && !place.address.is_loopback());
    places.sort_by_key(|place| {
        (
            place.address.is_link_local(),
            is_virtual(&place.name),
            Some(place.address) != main,
            place.address,
        )
    });
    places.dedup_by_key(|place| place.address);
    places
}

/// The local addresses of this computer, the most likely first.
#[must_use]
pub fn places() -> Vec<Place> {
    let all = if_addrs::get_if_addrs().unwrap_or_default();
    let places = all.into_iter().filter_map(|one| match one.ip() {
        IpAddr::V4(address) => Some(Place {
            address,
            name: one.name,
        }),
        IpAddr::V6(_) => None,
    });
    sorted(places.collect(), main_address())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(address: [u8; 4], name: &str) -> Place {
        Place {
            address: address.into(),
            name: name.to_owned(),
        }
    }

    #[test]
    fn the_real_network_comes_first_and_public_addresses_never() {
        let all = vec![
            place([169, 254, 3, 4], "Ethernet 2"),
            place([172, 20, 0, 1], "vEthernet (WSL)"),
            place([127, 0, 0, 1], "Loopback"),
            place([203, 0, 113, 9], "Ethernet"),
            place([10, 0, 0, 2], "Ethernet 3"),
            place([192, 168, 1, 20], "Wi-Fi"),
        ];
        let sorted = sorted(all, Some(Ipv4Addr::new(192, 168, 1, 20)));
        let names: Vec<&str> = sorted.iter().map(|place| place.name.as_str()).collect();
        assert_eq!(
            names,
            ["Wi-Fi", "Ethernet 3", "vEthernet (WSL)", "Ethernet 2"]
        );
    }

    #[test]
    fn only_local_addresses_are_served() {
        for (address, local) in [
            ("192.168.1.4", true),
            ("10.1.2.3", true),
            ("172.31.0.1", true),
            ("127.0.0.1", true),
            ("172.32.0.1", false),
            ("8.8.8.8", false),
            ("::1", false),
        ] {
            assert_eq!(is_local(address.parse().unwrap()), local, "{address}");
        }
    }
}
