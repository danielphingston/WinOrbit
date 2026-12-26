//! How this computer is connected to the internet.
use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Link {
    #[default]
    None,
    Wired,
    /// Signal, 0 to 5.
    Wifi(u8),
}

pub fn now() -> Link {
    let go = || -> windows::core::Result<Link> {
        let p = NetworkInformation::GetInternetConnectionProfile()?;
        if p.GetNetworkConnectivityLevel()? == NetworkConnectivityLevel::None {
            return Ok(Link::None);
        }
        Ok(if p.IsWlanConnectionProfile()? { Link::Wifi(p.GetSignalBars()?.Value()?) } else { Link::Wired })
    };
    go().unwrap_or_default() // no profile: not connected
}
