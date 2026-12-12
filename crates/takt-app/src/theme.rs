//! Visual language: palette, type scale, chrome.
//!
//! Direction: instrument panel, not a gamer toy. Graphite surfaces, hairlines,
//! one warm accent, and a monospaced face for anything numeric or technical.
//! Every colour and size lives here so the app cannot drift into visual noise.

use std::sync::Arc;

use egui::{
    vec2, Color32, FontData, FontDefinitions, FontFamily, FontId, Style, TextStyle, Visuals,
};

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

pub const BG: Color32 = Color32::from_rgb(0x0B, 0x0D, 0x10);
pub const PANEL: Color32 = Color32::from_rgb(0x0F, 0x12, 0x16);
pub const PANEL_HI: Color32 = Color32::from_rgb(0x13, 0x17, 0x1C);
pub const ROW: Color32 = Color32::from_rgb(0x14, 0x18, 0x1D);
pub const ROW_HOVER: Color32 = Color32::from_rgb(0x19, 0x1E, 0x25);
pub const ROW_ACTIVE: Color32 = Color32::from_rgb(0x1C, 0x22, 0x2A);

pub const LINE: Color32 = Color32::from_rgb(0x24, 0x2B, 0x33);
pub const LINE_SOFT: Color32 = Color32::from_rgb(0x18, 0x1D, 0x23);

pub const TEXT: Color32 = Color32::from_rgb(0xE7, 0xEA, 0xEE);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x96, 0xA1, 0xAC);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(0x5E, 0x68, 0x73);

pub const ACCENT: Color32 = Color32::from_rgb(0xE9, 0xA1, 0x3B);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0x6B, 0x4A, 0x1C);
pub const ACCENT_WASH: Color32 = Color32::from_rgb(0x22, 0x1A, 0x0E);

pub const OK: Color32 = Color32::from_rgb(0x86, 0xB9, 0x7F);
pub const WARN: Color32 = Color32::from_rgb(0xD8, 0xA2, 0x4A);
pub const DANGER: Color32 = Color32::from_rgb(0xD9, 0x6A, 0x5B);

pub const TOGGLE_OFF: Color32 = Color32::from_rgb(0x2B, 0x31, 0x39);
pub const TOGGLE_KNOB: Color32 = Color32::from_rgb(0x0B, 0x0D, 0x10);

// ---------------------------------------------------------------------------
// Type scale
// ---------------------------------------------------------------------------

pub fn family_semi() -> FontFamily {
    FontFamily::Name(Arc::from("semi"))
}

pub fn family_mono() -> FontFamily {
    FontFamily::Name(Arc::from("mono"))
}

pub fn family_mono_bold() -> FontFamily {
    FontFamily::Name(Arc::from("mono-bold"))
}

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn semi(size: f32) -> FontId {
    FontId::new(size, family_semi())
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, family_mono())
}

pub fn mono_bold(size: f32) -> FontId {
    FontId::new(size, family_mono_bold())
}

// ---------------------------------------------------------------------------
// Fonts
// ---------------------------------------------------------------------------

fn system_font(name: &str) -> Option<Vec<u8>> {
    std::fs::read(format!("C:\\Windows\\Fonts\\{name}")).ok()
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    // Segoe UI gives us real weights, which egui cannot synthesise.
    let mut ui = Vec::new();
    if let Some(bytes) = system_font("segoeui.ttf") {
        fonts
            .font_data
            .insert("seg".into(), Arc::new(FontData::from_owned(bytes)));
        ui.push("seg".to_string());
    }
    if let Some(bytes) = system_font("seguisb.ttf") {
        fonts
            .font_data
            .insert("seg-sb".into(), Arc::new(FontData::from_owned(bytes)));
    }
    if let Some(bytes) = system_font("segoeuib.ttf") {
        fonts
            .font_data
            .insert("seg-b".into(), Arc::new(FontData::from_owned(bytes)));
    }

    // Bundled mono face (SIL OFL, see assets/fonts/OFL.txt).
    fonts.font_data.insert(
        "mono".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/JetBrainsMono-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "mono-med".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/JetBrainsMono-Medium.ttf"
        ))),
    );
    fonts.font_data.insert(
        "mono-bold".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/JetBrainsMono-Bold.ttf"
        ))),
    );

    // Keep egui's fallbacks at the tail for glyphs Segoe lacks.
    let mut proportional: Vec<String> = ui.clone();
    proportional.extend(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    let mut semibold = Vec::new();
    if fonts.font_data.contains_key("seg-sb") {
        semibold.push("seg-sb".to_string());
    }
    semibold.extend(proportional.iter().cloned());
    let mut boldf = Vec::new();
    if fonts.font_data.contains_key("seg-b") {
        boldf.push("seg-b".to_string());
    }
    boldf.extend(proportional.iter().cloned());

    let mono_family = vec![
        "mono".to_string(),
        "mono-bold".to_string(),
        "Hack".to_string(),
    ];

    fonts
        .families
        .insert(FontFamily::Proportional, proportional);
    fonts.families.insert(FontFamily::Monospace, mono_family);
    fonts
        .families
        .insert(FontFamily::Name(Arc::from("semi")), semibold);
    fonts
        .families
        .insert(FontFamily::Name(Arc::from("bold")), boldf);
    fonts.families.insert(
        FontFamily::Name(Arc::from("mono")),
        vec!["mono".to_string(), "Hack".to_string()],
    );
    fonts.families.insert(
        FontFamily::Name(Arc::from("mono-bold")),
        vec![
            "mono-bold".to_string(),
            "mono-med".to_string(),
            "mono".to_string(),
        ],
    );

    ctx.set_fonts(fonts);
}

// ---------------------------------------------------------------------------
// Style
// ---------------------------------------------------------------------------

fn visuals() -> Visuals {
    let mut v = Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.extreme_bg_color = PANEL;
    v.faint_bg_color = ROW;
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = ACCENT;
    v.window_stroke = egui::Stroke::new(1.0, LINE);
    v.widgets.noninteractive.bg_fill = PANEL;
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, LINE_SOFT);
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, TEXT_DIM);
    v.widgets.inactive.bg_fill = ROW;
    v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, LINE);
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, TEXT);
    v.widgets.hovered.bg_fill = ROW_HOVER;
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, LINE);
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, TEXT);
    v.widgets.active.bg_fill = ROW_ACTIVE;
    v.widgets.active.fg_stroke = egui::Stroke::new(1.0, ACCENT);
    v.selection.bg_fill = ACCENT_SOFT;
    v.selection.stroke = egui::Stroke::new(1.0, ACCENT);
    v
}

pub fn apply_style(ctx: &egui::Context) {
    let mut style = Style::default();
    style.visuals = visuals();
    style.spacing.item_spacing = vec2(8.0, 6.0);
    style.spacing.button_padding = vec2(12.0, 7.0);
    style.spacing.interact_size = vec2(32.0, 22.0);
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.floating = false;
    style.text_styles = [
        (TextStyle::Heading, semi(19.0)),
        (TextStyle::Body, body(12.5)),
        (TextStyle::Button, semi(12.5)),
        (TextStyle::Small, body(11.0)),
        (TextStyle::Monospace, mono(11.5)),
    ]
    .into();
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Linear blend used for hover/state animations.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let blend = |x: u8, y: u8| -> u8 {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_premultiplied(
        blend(a.r(), b.r()),
        blend(a.g(), b.g()),
        blend(a.b(), b.b()),
        blend(a.a(), b.a()),
    )
}

pub fn alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        c.r(),
        c.g(),
        c.b(),
        (a.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

// ---------------------------------------------------------------------------
// Window icon
// ---------------------------------------------------------------------------

/// Drawn procedurally: no image asset, crisp at any size, and it matches the
/// mark used in the app itself.
pub fn app_icon(size: u32) -> egui::IconData {
    let size = size.max(16);
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let ss = 4u32;
    let samples = (ss * ss) as f32;
    for y in 0..size {
        for x in 0..size {
            let mut acc = [0f32; 4];
            for sy in 0..ss {
                for sx in 0..ss {
                    let px = (x as f32 + (sx as f32 + 0.5) / ss as f32) / size as f32;
                    let py = (y as f32 + (sy as f32 + 0.5) / ss as f32) / size as f32;
                    let c = icon_sample(px, py);
                    for i in 0..4 {
                        acc[i] += c[i];
                    }
                }
            }
            let idx = ((y * size + x) * 4) as usize;
            for i in 0..4 {
                rgba[idx + i] = ((acc[i] / samples) * 255.0).clamp(0.0, 255.0) as u8;
            }
        }
    }
    egui::IconData {
        rgba,
        width: size,
        height: size,
    }
}

fn icon_sample(x: f32, y: f32) -> [f32; 4] {
    const BG: [f32; 3] = [
        0x0F as f32 / 255.0,
        0x12 as f32 / 255.0,
        0x16 as f32 / 255.0,
    ];
    const EDGE: [f32; 3] = [
        0x2A as f32 / 255.0,
        0x31 as f32 / 255.0,
        0x3A as f32 / 255.0,
    ];
    const AMBER: [f32; 3] = [
        0xE9 as f32 / 255.0,
        0xA1 as f32 / 255.0,
        0x3B as f32 / 255.0,
    ];

    if !inside_round_rect(x, y, 0.5, 0.5, 0.47, 0.47, 0.20) {
        return [0.0; 4];
    }
    let inner = inside_round_rect(x, y, 0.5, 0.5, 0.44, 0.44, 0.185);
    // "Beat" mark: a T-shaped pulse.
    let cap = x > 0.27 && x < 0.73 && y > 0.30 && y < 0.40;
    let stem = x > 0.445 && x < 0.555 && y > 0.30 && y < 0.73;
    let color = if cap || stem {
        AMBER
    } else if inner {
        BG
    } else {
        EDGE
    };
    [color[0], color[1], color[2], 1.0]
}

fn inside_round_rect(x: f32, y: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> bool {
    let dx = (x - cx).abs();
    let dy = (y - cy).abs();
    if dx > hw || dy > hh {
        return false;
    }
    if dx <= hw - r || dy <= hh - r {
        return true;
    }
    let qx = dx - (hw - r);
    let qy = dy - (hh - r);
    qx * qx + qy * qy <= r * r
}
