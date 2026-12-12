//! Headless modes.
//!
//! A GUI is fine for humans, but verification needs a boring text mode that
//! prints what the engine sees and what it *would* do. `--dry-run` never
//! touches the system: every write goes through `BackupRecorder`, whose
//! `dry_run` flag short-circuits registry, service, task, BCD and shell writes.

use std::io::Write;
use std::path::PathBuf;

use takt_core::types::{ModuleId, Tier, TweakState};
use takt_core::TaktEngine;

const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn AttachConsole(dw_process_id: u32) -> i32;
}

/// Release builds are `windows_subsystem = "windows"`, so a CLI run starts
/// without a console; attach to the caller's one when it exists.
fn attach_console() {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

pub fn wants_cli(args: &[String]) -> bool {
    args.iter().any(|a| {
        matches!(
            a.as_str(),
            "--inspect"
                | "--dry-run"
                | "--selftest"
                | "--self-test"
                | "--help"
                | "-h"
                | "--version"
                | "-V"
        ) || a.starts_with("--tier=")
    })
}

fn tier_from(args: &[String]) -> Tier {
    for a in args {
        if let Some(v) = a.strip_prefix("--tier=") {
            return match v.to_ascii_lowercase().as_str() {
                "base" | "базовый" => Tier::Base,
                "aggro" | "aggressive" | "агрессивный" => Tier::Aggressive,
                _ => Tier::Extreme,
            };
        }
    }
    Tier::Extreme
}

fn state_ru(state: TweakState) -> &'static str {
    match state {
        TweakState::Applied => "применено",
        TweakState::Partial => "частично",
        TweakState::NotApplied => "не применено",
        TweakState::Unknown => "неизвестно",
    }
}

pub fn run(args: &[String]) -> i32 {
    attach_console();

    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("takt {}", env!("CARGO_PKG_VERSION"));
        return 0;
    }

    if args.iter().any(|a| a == "--help" || a == "-h") {
        let text = "\
TAKT — оптимизатор Windows 11 (AMD / Intel + NVIDIA)

  takt                     открыть интерфейс
  takt --inspect           показать железо, модули и текущее состояние твиков
  takt --dry-run           прогнать все твики в режиме проверки (ничего не меняет)
  takt --dry-run --tier=base|aggressive|extreme   ограничить профилем
  takt --self-test         --inspect + --dry-run
  takt --view=overview|journal|module:N           открыть интерфейс на нужном экране
  takt --expand-first --confirm                   (для скриншотов/отладки UI)

Для реального применения изменений запускайте от имени администратора.
";
        print!("{text}");
        return 0;
    }

    let mut out = String::new();
    out.push_str("TAKT · проверка\n");
    out.push_str("============================================================\n");

    let engine = TaktEngine::new();
    let hw = &engine.hardware;

    out.push_str(&format!("CPU   {}\n", hw.cpu_name));
    out.push_str(&format!(
        "      {} · {}\n",
        hw.cpu.class_ru(),
        hw.cpu.architecture_ru()
    ));
    out.push_str(&format!(
        "      {} физ. / {} лог. · {}\n",
        hw.physical_cores,
        hw.logical_cores,
        hw.cpu.cores_text_ru(&hw.topology)
    ));
    for (label, value) in hw.cpu.topology_lines(&hw.topology) {
        out.push_str(&format!("      {label}: {value}\n"));
    }
    out.push_str(&format!(
        "      планировщик: {}\n",
        hw.cpu.scheduling_verdict_ru()
    ));
    out.push_str(&format!(
        "GPU   {}{}\n",
        hw.gpu_name,
        hw.nvidia_driver_version
            .as_ref()
            .map(|v| format!(" · драйвер {v}"))
            .unwrap_or_default()
    ));
    out.push_str(&format!(
        "RAM   {:.1} ГБ\n",
        hw.ram_total_mb as f64 / 1024.0
    ));
    out.push_str(&format!(
        "OS    Windows {} · build {}{}\n",
        hw.os_display_version,
        hw.os_build,
        if hw.is_win11 { " (Windows 11)" } else { "" }
    ));
    let elev = engine.elevation;
    out.push_str(&format!(
        "Права {}\n",
        if elev.is_admin {
            "администратора: да"
        } else {
            "администратора: НЕТ (запись в защищённые ключи будет отклонена)"
        }
    ));

    // --- modules & states ------------------------------------------------
    let modules = engine.modules();
    let mut total = 0;
    let mut applied = 0;
    let mut partial = 0;
    let mut unknown = 0;
    let mut lines: Vec<String> = Vec::new();
    for module in &modules {
        let mut counts = [0usize; 4];
        for spec in &module.tweaks {
            total += 1;
            match engine.inspect(spec.id) {
                TweakState::Applied => {
                    applied += 1;
                    counts[0] += 1;
                }
                TweakState::Partial => {
                    partial += 1;
                    counts[1] += 1;
                }
                TweakState::NotApplied => counts[2] += 1,
                TweakState::Unknown => {
                    unknown += 1;
                    counts[3] += 1;
                }
            }
        }
        lines.push(format!(
            "  {:02} {:<42} применено {}/{}",
            module.number,
            module.title,
            counts[0],
            module.tweaks.len()
        ));
    }
    out.push_str(&format!(
        "\nМОДУЛИ ({})\n{}\n",
        modules.len(),
        lines.join("\n")
    ));
    out.push_str(&format!(
        "Твиков всего: {total} · применено: {applied} · частично: {partial} · не применено: {} · неизвестно: {unknown}\n",
        total - applied - partial - unknown
    ));

    // --- inspect detail --------------------------------------------------
    if args
        .iter()
        .any(|a| a == "--inspect" || a == "--self-test" || a == "--selftest")
    {
        out.push_str("\nСОСТОЯНИЕ ТВИКОВ\n");
        for module in &modules {
            if module.tweaks.is_empty() {
                continue;
            }
            out.push_str(&format!("  {:02} {}\n", module.number, module.title));
            for spec in &module.tweaks {
                out.push_str(&format!(
                    "      {:<40} {:<12} [{}]\n",
                    spec.id,
                    state_ru(engine.inspect(spec.id)),
                    match spec.tier {
                        Tier::Base => "BASE",
                        Tier::Aggressive => "AGGRO",
                        Tier::Extreme => "XTREME",
                    }
                ));
            }
        }
    }

    // --- dry run ---------------------------------------------------------
    let mut failed = 0usize;
    if args
        .iter()
        .any(|a| a == "--dry-run" || a == "--self-test" || a == "--selftest")
    {
        let tier = tier_from(args);
        let ids = engine.tweaks_for_tier(tier);
        out.push_str(&format!(
            "\nПРОВЕРКА ({}, {} твиков) — изменения не записываются\n",
            tier.label_ru(),
            ids.len()
        ));
        let (report, _) = engine.apply_tweaks(&ids, "self-test", false, true);
        failed = report.failed_count();
        for outcome in &report.outcomes {
            let mark = if outcome.success && !outcome.skipped {
                "ok  "
            } else if outcome.skipped {
                "skip"
            } else {
                "FAIL"
            };
            out.push_str(&format!("  [{mark}] {}\n", outcome.tweak_id));
            if !outcome.success || outcome.skipped {
                out.push_str(&format!("         {}\n", outcome.message));
            }
        }
        out.push_str(&format!(
            "\nИтог проверки: успешно {}, пропущено {}, ошибок {}\n",
            report.succeeded_count(),
            report.outcomes.iter().filter(|o| o.skipped).count(),
            failed
        ));
        if report.requires_reboot {
            out.push_str("Требуется перезагрузка (по составу твиков).\n");
        }
    }

    out.push_str("============================================================\n");

    // Console may be absent; the log file is always written.
    let log = log_path();
    if let Some(path) = &log {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, &out);
    }
    print!("{out}");
    let _ = std::io::stdout().flush();
    if let Some(path) = log {
        println!("(лог сохранён: {})", path.display());
    }

    if failed > 0 {
        1
    } else {
        0
    }
}

fn log_path() -> Option<PathBuf> {
    let base = std::env::var("LOCALAPPDATA").ok()?;
    Some(PathBuf::from(base).join("Takt").join("selftest.log"))
}

/// Module list is used by the UI too; keep a tiny helper for CLI-only needs.
#[allow(dead_code)]
fn module_ids() -> [ModuleId; 13] {
    ModuleId::ALL
}
