//! A rede atual cobra por uso?

/// `false` quando o sistema não sabe informar.
#[cfg(target_os = "linux")]
pub fn metered() -> bool {
    use ashpd::zbus;
    let ask = async {
        let bus = zbus::Connection::system().await?;
        let p = zbus::Proxy::new(
            &bus,
            "org.freedesktop.NetworkManager",
            "/org/freedesktop/NetworkManager",
            "org.freedesktop.NetworkManager",
        )
        .await?;
        p.get_property::<u32>("Metered").await
    };
    let Ok(rt) = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build() else {
        return false;
    };
    let limit = std::time::Duration::from_secs(2);
    match rt.block_on(async { tokio::time::timeout(limit, ask).await }) {
        // 1: sim; 3: provavelmente, como no celular usado como modem.
        Ok(Ok(v)) => matches!(v, 1 | 3),
        Ok(Err(e)) => {
            tracing::debug!("tipo de rede desconhecido: {e}");
            false
        }
        Err(_) => false,
    }
}

#[cfg(windows)]
pub fn metered() -> bool {
    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
    let cost = || {
        let c = NetworkInformation::GetInternetConnectionProfile()?.GetConnectionCost()?;
        Ok::<_, windows::core::Error>((c.NetworkCostType()?, c.Roaming()?))
    };
    cost().is_ok_and(|(kind, roaming)| {
        roaming || kind == NetworkCostType::Fixed || kind == NetworkCostType::Variable
    })
}
