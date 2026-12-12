use serde::{Deserialize, Serialize};

/// Optimization aggressiveness tier required by the specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Tier {
    /// Safe, universally beneficial tweaks (Базовый).
    Base,
    /// Deeper OS/driver/service tuning (Агрессивный).
    Aggressive,
    /// Maximum performance at the cost of power/heat/compatibility edge cases (Экстрим).
    Extreme,
}

impl Tier {
    pub fn label_ru(self) -> &'static str {
        match self {
            Tier::Base => "Базовый",
            Tier::Aggressive => "Агрессивный",
            Tier::Extreme => "Экстрим",
        }
    }
}

/// All 13 optimization modules from the technical specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModuleId {
    KernelAndBcd,
    InterruptsAndMsi,
    AutostartAndServices,
    NvidiaDriver,
    MemoryAndPower,
    NetworkStack,
    GameBooster,
    EtwAutologger,
    NtfsAndNvme,
    UsbAndInput,
    AudioStack,
    DesktopAndDwm,
    DefenderExclusions,
}

impl ModuleId {
    pub const ALL: [ModuleId; 13] = [
        ModuleId::KernelAndBcd,
        ModuleId::InterruptsAndMsi,
        ModuleId::AutostartAndServices,
        ModuleId::NvidiaDriver,
        ModuleId::MemoryAndPower,
        ModuleId::NetworkStack,
        ModuleId::GameBooster,
        ModuleId::EtwAutologger,
        ModuleId::NtfsAndNvme,
        ModuleId::UsbAndInput,
        ModuleId::AudioStack,
        ModuleId::DesktopAndDwm,
        ModuleId::DefenderExclusions,
    ];

    pub fn number(self) -> u8 {
        match self {
            ModuleId::KernelAndBcd => 1,
            ModuleId::InterruptsAndMsi => 2,
            ModuleId::AutostartAndServices => 3,
            ModuleId::NvidiaDriver => 4,
            ModuleId::MemoryAndPower => 5,
            ModuleId::NetworkStack => 6,
            ModuleId::GameBooster => 7,
            ModuleId::EtwAutologger => 8,
            ModuleId::NtfsAndNvme => 9,
            ModuleId::UsbAndInput => 10,
            ModuleId::AudioStack => 11,
            ModuleId::DesktopAndDwm => 12,
            ModuleId::DefenderExclusions => 13,
        }
    }

    pub fn title_ru(self) -> &'static str {
        match self {
            ModuleId::KernelAndBcd => "Ядро ОС, BCD, таймеры и митигации CPU",
            ModuleId::InterruptsAndMsi => "Прерывания (MSI Mode & Interrupt Affinity)",
            ModuleId::AutostartAndServices => "Автозагрузка, Планировщик и службы",
            ModuleId::NvidiaDriver => "Настройка NVIDIA (NVAPI + драйвер + TDR/MPO)",
            ModuleId::MemoryAndPower => "Память, питание AMD Ryzen и GameDVR/HAGS",
            ModuleId::NetworkStack => "Сетевой стек (Nagle, TCP/IP, NIC Power)",
            ModuleId::GameBooster => "Динамический Game Booster (рантайм-демон)",
            ModuleId::EtwAutologger => "Системное логирование ядра (ETW / Autologger)",
            ModuleId::NtfsAndNvme => "Файловая система NTFS и NVMe SSD (APST)",
            ModuleId::UsbAndInput => "USB, HID, мышь и клавиатура (Input Lag)",
            ModuleId::AudioStack => "Аудио-стек Windows (DPC Latency звука)",
            ModuleId::DesktopAndDwm => "Интерфейс Windows 11 (DWM, прозрачность, анимации)",
            ModuleId::DefenderExclusions => "Исключения Defender для папок с играми",
        }
    }
}

/// Current detected state of a tweak on the live system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TweakState {
    Applied,
    NotApplied,
    Partial,
    Unknown,
}

/// Metadata describing an individual tweak item for UI rendering.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TweakSpec {
    pub id: &'static str,
    pub module: ModuleId,
    pub name: &'static str,
    pub description: &'static str,
    pub tier: Tier,
    pub requires_reboot: bool,
    pub requires_trusted_installer: bool,
    pub warning: Option<&'static str>,
}

/// Summary of a module and its tweaks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModuleInfo {
    pub id: ModuleId,
    pub number: u8,
    pub title: &'static str,
    pub tweaks: Vec<TweakSpec>,
}

/// Outcome of applying or inspecting a single tweak.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TweakOutcome {
    pub tweak_id: String,
    pub success: bool,
    pub skipped: bool,
    pub message: String,
}

/// Overall report returned after applying a batch of tweaks.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ApplyReport {
    pub dry_run: bool,
    pub requires_reboot: bool,
    pub outcomes: Vec<TweakOutcome>,
}

impl ApplyReport {
    pub fn succeeded_count(&self) -> usize {
        self.outcomes
            .iter()
            .filter(|o| o.success && !o.skipped)
            .count()
    }

    pub fn failed_count(&self) -> usize {
        self.outcomes.iter().filter(|o| !o.success).count()
    }
}

/// Overall report returned after rolling back a snapshot.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RollbackReport {
    pub restored_registry_entries: usize,
    pub restored_services: usize,
    pub restored_tasks: usize,
    pub restored_bcd: bool,
    pub restored_power_scheme: bool,
    pub errors: Vec<String>,
}
