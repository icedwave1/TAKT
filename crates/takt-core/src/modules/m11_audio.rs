use crate::backup::BackupRecorder;
use crate::error::Result;
use crate::types::{ModuleId, Tier, TweakSpec, TweakState};
use crate::winutil::{reg_enum_subkeys, reg_read_dword, reg_read_string, Hive};

pub const SPECS: &[TweakSpec] = &[
    TweakSpec {
        id: "m11.audio_dpc_latency",
        module: ModuleId::AudioStack,
        name: "Оптимизация аудио-стека (MMCSS Audio, отключение энергосбережения кодека)",
        description: "Снижает DPC-лаги от звукового драйвера (MMCSS Priority=6/High, IdlePowerState=0, отключение Fx).",
        tier: Tier::Base,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
];

pub fn inspect(id: &str) -> TweakState {
    if id != "m11.audio_dpc_latency" {
        return TweakState::Unknown;
    }
    let audio_task =
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Audio";
    let prio = reg_read_dword(Hive::Hklm, audio_task, "Priority");
    let sched = reg_read_string(Hive::Hklm, audio_task, "Scheduling Category");
    if prio == Some(6) && sched.as_deref() == Some("High") {
        TweakState::Applied
    } else {
        TweakState::NotApplied
    }
}

pub fn apply(id: &str, rec: &mut BackupRecorder) -> Result<String> {
    if id != "m11.audio_dpc_latency" {
        return Ok("Неизвестный твик".into());
    }

    // 1. MMCSS Audio
    let audio_task =
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Audio";
    rec.set_dword(Hive::Hklm, audio_task, "Priority", 6)?;
    rec.set_sz(Hive::Hklm, audio_task, "Scheduling Category", "High")?;
    rec.set_sz(Hive::Hklm, audio_task, "SFIO Priority", "High")?;

    // 2. Disable audio enhancements (SysFx) on render devices
    let render_root = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render";
    let mut fx_count = 0usize;
    for guid in reg_enum_subkeys(Hive::Hklm, render_root) {
        let fx_sub = format!(r"{render_root}\{guid}\FxProperties");
        // {1da5d803-d492-4edd-8c23-e0c0ffee7f0e},5 = Disable_SysFx (1 = disabled)
        if reg_read_dword(
            Hive::Hklm,
            &fx_sub,
            "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},5",
        )
        .is_some()
            && rec
                .set_dword(
                    Hive::Hklm,
                    &fx_sub,
                    "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},5",
                    1,
                )
                .is_ok()
        {
            fx_count += 1;
        }
    }

    // 3. Disable HDAudio/Realtek idle power saving in MEDIA class
    let media_root =
        r"SYSTEM\CurrentControlSet\Control\Class\{4d36e96c-e325-11ce-bfc1-08002be10318}";
    let zero4 = [0u8; 4];
    let mut codec_count = 0usize;
    for sub in reg_enum_subkeys(Hive::Hklm, media_root) {
        if sub.len() != 4 || !sub.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let ps = format!(r"{media_root}\{sub}\PowerSettings");
        let existing = crate::winutil::reg_read_raw(Hive::Hklm, &ps, "IdlePowerState");
        let ok = match existing {
            Some(crate::winutil::SavedRegValue::Dword(_)) => {
                rec.set_dword(Hive::Hklm, &ps, "IdlePowerState", 0).is_ok()
                    && rec
                        .set_dword(Hive::Hklm, &ps, "PerformanceIdleTime", 0)
                        .is_ok()
            }
            Some(_) => {
                rec.set_binary(Hive::Hklm, &ps, "IdlePowerState", &zero4)
                    .is_ok()
                    && rec
                        .set_binary(Hive::Hklm, &ps, "PerformanceIdleTime", &zero4)
                        .is_ok()
            }
            None => false,
        };
        if ok {
            codec_count += 1;
        }
    }

    Ok(format!(
        "MMCSS Audio настроен; отключены эффекты на {fx_count} устройствах и энергосбережение на {codec_count} кодеках"
    ))
}
