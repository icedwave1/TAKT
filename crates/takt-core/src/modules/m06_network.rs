use crate::backup::BackupRecorder;
use crate::error::Result;
use crate::types::{ModuleId, Tier, TweakSpec, TweakState};
use crate::winutil::{
    reg_enum_subkeys, reg_read_dword, reg_read_string, run_cmd, run_powershell, Hive,
};

pub const SPECS: &[TweakSpec] = &[
    TweakSpec {
        id: "m06.nagle_off",
        module: ModuleId::NetworkStack,
        name: "Отключение алгоритма Нейгла (TcpAckFrequency / TCPNoDelay)",
        description:
            "Прописывает TcpAckFrequency=1, TCPNoDelay=1, TcpDelAckTicks=0 на сетевых интерфейсах.",
        tier: Tier::Base,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m06.tcp_netsh",
        module: ModuleId::NetworkStack,
        name: "Оптимизация TCP/IP через netsh (RSS On, ECN/RSC/Timestamps Off)",
        description: "Снижает сетевой джиттер и задержку пакетов в онлайн-играх.",
        tier: Tier::Base,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m06.nic_power_off",
        module: ModuleId::NetworkStack,
        name: "Отключение энергосбережения NIC и Interrupt Moderation",
        description:
            "Выключает EEE, Green Ethernet, Power Saving Mode и Interrupt Moderation на адаптерах.",
        tier: Tier::Aggressive,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: Some("Кратковременно переподключает сетевой адаптер при применении."),
    },
    TweakSpec {
        id: "m06.afd_qos_off",
        module: ModuleId::NetworkStack,
        name: "Тюнинг AFD для UDP и снятие 20% резерва QoS",
        description:
            "FastSendDatagramThreshold=1500, FastCopyReceiveThreshold=1500 и NonBestEffortLimit=0.",
        tier: Tier::Aggressive,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
];

pub fn inspect(id: &str) -> TweakState {
    match id {
        "m06.nagle_off" => {
            let base = r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces";
            let mut found = 0usize;
            for guid in reg_enum_subkeys(Hive::Hklm, base) {
                let sub = format!(r"{base}\{guid}");
                let has_ip = reg_read_string(Hive::Hklm, &sub, "DhcpIPAddress").is_some()
                    || reg_read_string(Hive::Hklm, &sub, "IPAddress").is_some();
                if !has_ip {
                    continue;
                }
                if reg_read_dword(Hive::Hklm, &sub, "TCPNoDelay") == Some(1)
                    && reg_read_dword(Hive::Hklm, &sub, "TcpAckFrequency") == Some(1)
                {
                    found += 1;
                }
            }
            if found > 0 {
                TweakState::Applied
            } else {
                TweakState::NotApplied
            }
        }
        "m06.afd_qos_off" => {
            let afd = reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Services\AFD\Parameters",
                "FastSendDatagramThreshold",
            );
            let qos = reg_read_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Windows\Psched",
                "NonBestEffortLimit",
            );
            match (afd, qos) {
                (Some(1500), Some(0)) => TweakState::Applied,
                (Some(1500), _) | (_, Some(0)) => TweakState::Partial,
                _ => TweakState::NotApplied,
            }
        }
        _ => TweakState::Unknown,
    }
}

pub fn apply(id: &str, rec: &mut BackupRecorder) -> Result<String> {
    match id {
        "m06.nagle_off" => {
            let base = r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces";
            let mut count = 0usize;
            for guid in reg_enum_subkeys(Hive::Hklm, base) {
                let sub = format!(r"{base}\{guid}");
                let has_ip = reg_read_string(Hive::Hklm, &sub, "DhcpIPAddress").is_some()
                    || reg_read_string(Hive::Hklm, &sub, "IPAddress").is_some();
                if !has_ip {
                    continue;
                }
                rec.set_dword(Hive::Hklm, &sub, "TcpAckFrequency", 1)?;
                rec.set_dword(Hive::Hklm, &sub, "TCPNoDelay", 1)?;
                rec.set_dword(Hive::Hklm, &sub, "TcpDelAckTicks", 0)?;
                count += 1;
            }
            Ok(format!(
                "Алгоритм Нейгла отключён на {count} активных интерфейсах"
            ))
        }
        "m06.tcp_netsh" => {
            if !rec.dry_run {
                // Global TCP settings live outside the registry snapshot, so
                // record the Windows 11 defaults as the rollback target.
                rec.record_restore(
                    "netsh",
                    &["int", "tcp", "set", "global", "autotuninglevel=normal"],
                    "TCP autotuning level",
                );
                rec.record_restore(
                    "netsh",
                    &["int", "tcp", "set", "global", "ecncapability=disabled"],
                    "TCP ECN capability",
                );
                rec.record_restore(
                    "netsh",
                    &["int", "tcp", "set", "global", "timestamps=disabled"],
                    "TCP timestamps",
                );
                rec.record_restore(
                    "netsh",
                    &["int", "tcp", "set", "global", "rss=enabled"],
                    "TCP RSS",
                );
                rec.record_restore(
                    "netsh",
                    &["int", "tcp", "set", "global", "rsc=enabled"],
                    "TCP RSC",
                );
                run_cmd(
                    "netsh",
                    &["int", "tcp", "set", "global", "autotuninglevel=normal"],
                )?;
                run_cmd(
                    "netsh",
                    &["int", "tcp", "set", "global", "ecncapability=disabled"],
                )?;
                run_cmd(
                    "netsh",
                    &["int", "tcp", "set", "global", "timestamps=disabled"],
                )?;
                run_cmd("netsh", &["int", "tcp", "set", "global", "rss=enabled"])?;
                run_cmd("netsh", &["int", "tcp", "set", "global", "rsc=disabled"])?;
            }
            Ok("Параметры TCP/IP netsh применены".into())
        }
        "m06.nic_power_off" => {
            if !rec.dry_run {
                let script = r#"
                    Disable-NetAdapterPowerManagement -Name "*" -ErrorAction SilentlyContinue
                    foreach ($prop in @("Energy-Efficient Ethernet", "Interrupt Moderation", "Green Ethernet", "Power Saving Mode")) {
                        Set-NetAdapterAdvancedProperty -Name "*" -DisplayName $prop -DisplayValue "Disabled" -ErrorAction SilentlyContinue
                    }
                "#;
                run_powershell(script)?;
                rec.record_powershell_restore(
                    r#"Enable-NetAdapterPowerManagement -Name "*" -ErrorAction SilentlyContinue;
                       foreach ($prop in @("Energy-Efficient Ethernet", "Interrupt Moderation", "Green Ethernet", "Power Saving Mode")) {
                           Set-NetAdapterAdvancedProperty -Name "*" -DisplayName $prop -DisplayValue "Enabled" -ErrorAction SilentlyContinue
                       }"#,
                    "Энергосбережение NIC",
                );
            }
            Ok("Энергосбережение NIC и Interrupt Moderation отключены".into())
        }
        "m06.afd_qos_off" => {
            let afd = r"SYSTEM\CurrentControlSet\Services\AFD\Parameters";
            rec.set_dword(Hive::Hklm, afd, "FastSendDatagramThreshold", 1500)?;
            rec.set_dword(Hive::Hklm, afd, "FastCopyReceiveThreshold", 1500)?;
            rec.set_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Windows\Psched",
                "NonBestEffortLimit",
                0,
            )?;
            Ok("AFD UDP (1500) и снятие 20% резерва QoS применены".into())
        }
        _ => Ok("Неизвестный твик".into()),
    }
}
