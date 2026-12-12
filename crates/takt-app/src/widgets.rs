//! Hand-painted controls. Nothing here uses stock egui widgets: the look is
//! part of the product, and defaults give it away instantly.

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui,
};

use crate::theme as t;

/// Monospaced text with letter tracking, the signature label style.
/// JetBrains Mono advances 0.6em per glyph, so tracking is exact arithmetic.
pub fn tracked(
    painter: &egui::Painter,
    pos: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    tracking: f32,
) -> Rect {
    let size = font.size;
    let advance = size * 0.6 + tracking;
    let mut x = pos.x;
    let mut max_w: f32 = 0.0;
    for ch in text.chars() {
        painter.text(pos2(x, pos.y), Align2::LEFT_TOP, ch, font.clone(), color);
        x += advance;
        max_w = x - pos.x;
    }
    Rect::from_min_size(pos, vec2(max_w, size))
}

/// Measured width of tracked mono text.
pub fn tracked_width(text: &str, size: f32, tracking: f32) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    text.chars().count() as f32 * (size * 0.6 + tracking) - tracking
}

/// Small uppercase caption with tracking and dim colour.
pub fn caption(ui: &mut Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 13.0), Sense::hover());
    tracked(
        ui.painter(),
        rect.min,
        &text.to_uppercase(),
        t::mono(9.5),
        t::TEXT_FAINT,
        1.6,
    );
}

pub fn hairline(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0, t::LINE_SOFT),
    );
}

// ---------------------------------------------------------------------------
// Toggle
// ---------------------------------------------------------------------------

/// Slim 38×21 switch with an eased knob.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let desired = vec2(38.0, 21.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t_anim = ui.ctx().animate_bool_with_time(resp.id, *on, 0.10);
    let bg = t::mix(t::TOGGLE_OFF, t::ACCENT, t_anim);
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(11), bg);
    if resp.hovered() {
        painter.rect_stroke(
            rect,
            CornerRadius::same(11),
            Stroke::new(1.0, t::alpha(t::TEXT, 0.18)),
            StrokeKind::Inside,
        );
    }
    let r = rect.height() * 0.5 - 3.0;
    let left = rect.left() + r + 3.0;
    let right = rect.right() - r - 3.0;
    let cx = left + (right - left) * t_anim;
    painter.circle_filled(pos2(cx, rect.center().y), r, t::TOGGLE_KNOB);
    resp
}

/// Same affordance, but painted for read-only state (busy / unavailable).
pub fn toggle_disabled(ui: &mut Ui, on: bool) {
    let desired = vec2(38.0, 21.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let bg = if on {
        t::alpha(t::ACCENT, 0.35)
    } else {
        t::alpha(t::TOGGLE_OFF, 0.6)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(11), bg);
    let r = rect.height() * 0.5 - 3.0;
    let cx = if on {
        rect.right() - r - 3.0
    } else {
        rect.left() + r + 3.0
    };
    painter.circle_filled(pos2(cx, rect.center().y), r, t::alpha(t::TOGGLE_KNOB, 0.55));
}

// ---------------------------------------------------------------------------
// Pills, chips, dots
// ---------------------------------------------------------------------------

use takt_core::types::Tier;

pub fn tier_color(tier: Tier) -> Color32 {
    match tier {
        Tier::Base => t::OK,
        Tier::Aggressive => t::WARN,
        Tier::Extreme => t::DANGER,
    }
}

/// Bordered micro-pill: `BASE` / `AGGRO` / `XTREME`.
pub fn tier_pill(ui: &mut Ui, tier: Tier) {
    let label = match tier {
        Tier::Base => "BASE",
        Tier::Aggressive => "AGGRO",
        Tier::Extreme => "XTREME",
    };
    let color = tier_color(tier);
    let w = tracked_width(label, 8.5, 1.2) + 12.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 17.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(4), t::alpha(color, 0.07));
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, t::alpha(color, 0.45)),
        StrokeKind::Inside,
    );
    tracked(
        painter,
        pos2(rect.left() + 6.0, rect.top() + 4.5),
        label,
        t::mono(8.5),
        color,
        1.2,
    );
    resp.on_hover_text(match tier {
        Tier::Base => "Базовый профиль: безопасно для всех",
        Tier::Aggressive => "Агрессивный профиль: отключает часть фоновых сервисов",
        Tier::Extreme => "Экстрим: риск для стабильности и защиты",
    });
}

/// Neutral information chip with a 1px border.
pub fn chip(ui: &mut Ui, text: &str, color: Color32) {
    let w = tracked_width(text, 9.0, 1.0) + 12.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, 17.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.0, t::alpha(color, 0.35)),
        StrokeKind::Inside,
    );
    tracked(
        painter,
        pos2(rect.left() + 6.0, rect.top() + 4.5),
        text,
        t::mono(9.0),
        t::alpha(color, 0.9),
        1.0,
    );
}

use takt_core::types::TweakState;

pub fn state_color(state: TweakState) -> Color32 {
    match state {
        TweakState::Applied => t::OK,
        TweakState::Partial => t::WARN,
        TweakState::NotApplied => t::TEXT_FAINT,
        TweakState::Unknown => t::TEXT_FAINT,
    }
}

pub fn state_label(state: TweakState) -> &'static str {
    match state {
        TweakState::Applied => "применено",
        TweakState::Partial => "частично",
        TweakState::NotApplied => "не применено",
        TweakState::Unknown => "неизвестно",
    }
}

/// 7px dot: filled when applied, hollow when not.
pub fn state_dot(ui: &mut Ui, state: TweakState) {
    let (rect, resp) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
    let c = rect.center();
    let painter = ui.painter();
    match state {
        TweakState::Applied => {
            painter.circle_filled(c, 3.5, t::OK);
        }
        TweakState::Partial => {
            painter.circle_filled(c, 3.5, t::WARN);
        }
        TweakState::NotApplied | TweakState::Unknown => {
            painter.circle_stroke(c, 3.0, Stroke::new(1.0, t::TEXT_FAINT));
        }
    }
    resp.on_hover_text(state_label(state));
}

// ---------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------

pub enum ButtonKind {
    Primary,
    Ghost,
    Danger,
    Quiet,
}

fn measure(ui: &Ui, text: &str, font: &FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE)
        .size()
        .x
}

/// Flat, precise button. No shadows, no rounding soup.
pub fn button(ui: &mut Ui, text: &str, kind: ButtonKind, enabled: bool) -> Response {
    let font = t::semi(12.5);
    let text_w = measure(ui, text, &font);
    let w = text_w + 26.0;
    let h = 32.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let resp = resp.on_hover_cursor(if enabled {
        egui::CursorIcon::PointingHand
    } else {
        egui::CursorIcon::Default
    });
    let hovered = resp.hovered() && enabled;

    let (fill, stroke, fg) = match (&kind, enabled) {
        (ButtonKind::Primary, true) => (
            if hovered {
                t::mix(t::ACCENT, Color32::WHITE, 0.10)
            } else {
                t::ACCENT
            },
            Stroke::NONE,
            t::TOGGLE_KNOB,
        ),
        (ButtonKind::Primary, false) => (
            t::alpha(t::ACCENT, 0.16),
            Stroke::NONE,
            t::alpha(t::TEXT, 0.35),
        ),
        (ButtonKind::Danger, true) => (
            if hovered {
                t::alpha(t::DANGER, 0.16)
            } else {
                Color32::TRANSPARENT
            },
            Stroke::new(1.0, t::alpha(t::DANGER, if hovered { 0.9 } else { 0.5 })),
            t::DANGER,
        ),
        (ButtonKind::Danger, false) => (
            Color32::TRANSPARENT,
            Stroke::new(1.0, t::alpha(t::DANGER, 0.2)),
            t::alpha(t::DANGER, 0.35),
        ),
        (ButtonKind::Ghost, true) => (
            if hovered {
                t::ROW_HOVER
            } else {
                Color32::TRANSPARENT
            },
            Stroke::new(
                1.0,
                if hovered {
                    t::LINE
                } else {
                    t::alpha(t::LINE, 0.7)
                },
            ),
            t::TEXT,
        ),
        (ButtonKind::Quiet, true) => (
            if hovered {
                t::alpha(t::TEXT, 0.05)
            } else {
                Color32::TRANSPARENT
            },
            Stroke::NONE,
            if hovered { t::TEXT } else { t::TEXT_DIM },
        ),
        (_, false) => (
            Color32::TRANSPARENT,
            Stroke::new(1.0, t::LINE_SOFT),
            t::alpha(t::TEXT, 0.3),
        ),
    };

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(5), fill);
    if stroke != Stroke::NONE {
        painter.rect_stroke(rect, CornerRadius::same(5), stroke, StrokeKind::Inside);
    }
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font, fg);

    let resp = if enabled { resp } else { resp };
    if !enabled {
        // Swallow clicks by returning an inert response.
        return ui.interact(rect, resp.id.with("disabled"), Sense::hover());
    }
    resp
}

/// Inline "подробнее"/"свернуть" control. Returns a clickable response.
pub fn expander(ui: &mut Ui, open: bool) -> Response {
    let label = if open {
        "свернуть"
    } else {
        "подробнее"
    };
    let w = tracked_width(label, 8.5, 1.2) + 22.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 18.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let color = if resp.hovered() {
        t::TEXT
    } else {
        t::TEXT_FAINT
    };
    let painter = ui.painter();
    // chevron
    let c = pos2(rect.left() + 4.0, rect.center().y);
    let dir = if open { 1.0 } else { 0.0 };
    let pts = [
        pos2(c.x - 3.0, c.y - 1.5 + dir * 2.0),
        pos2(c.x, c.y + 1.5 - dir * 3.0),
        pos2(c.x + 3.0, c.y - 1.5 + dir * 2.0),
    ];
    for pair in pts.windows(2) {
        painter.line_segment([pair[0], pair[1]], Stroke::new(1.2, color));
    }
    tracked(
        painter,
        pos2(rect.left() + 13.0, rect.center().y - 4.0),
        label,
        t::mono(8.5),
        color,
        1.2,
    );
    resp
}

// ---------------------------------------------------------------------------
// Bars and cards
// ---------------------------------------------------------------------------

pub fn progress(ui: &mut Ui, frac: f32, color: Color32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(2), t::LINE_SOFT);
    let f = frac.clamp(0.0, 1.0);
    if f > 0.0 {
        let mut r = rect;
        r.set_width(rect.width() * f);
        painter.rect_filled(r, CornerRadius::same(2), color);
    }
}

/// Bordered surface used for cards on the overview screen.
pub fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(t::PANEL_HI)
        .stroke(Stroke::new(1.0, t::LINE_SOFT))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

/// Dotted leader line between two labels (editorial detail for stat rows).
pub fn leader(ui: &mut Ui, left: &str, right: &str, right_color: Color32) {
    let h = 18.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let painter = ui.painter();
    let lf = t::mono(10.0);
    let rf = t::mono(10.0);
    painter.text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        left,
        lf.clone(),
        t::TEXT_DIM,
    );
    painter.text(
        rect.right_center(),
        Align2::RIGHT_CENTER,
        right,
        rf,
        right_color,
    );
    let lw = painter
        .layout_no_wrap(left.to_string(), lf, t::TEXT_DIM)
        .size()
        .x;
    let rw = painter
        .layout_no_wrap(right.to_string(), t::mono(10.0), right_color)
        .size()
        .x;
    let x0 = rect.left() + lw + 8.0;
    let x1 = rect.right() - rw - 8.0;
    if x1 > x0 {
        let y = rect.center().y + 2.0;
        let mut x = x0;
        while x < x1 {
            painter.circle_filled(pos2(x, y), 0.5, t::alpha(t::LINE, 1.0));
            x += 3.5;
        }
    }
}

/// Small inline spinner (three fading ticks).
pub fn spinner(ui: &mut Ui, time: f64) {
    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
    let painter = ui.painter();
    let c = rect.center();
    for i in 0..3 {
        let phase = (time * 2.4 + i as f64 * 0.33).fract();
        let a = (1.0 - phase) as f32 * 0.9;
        let r = 2.0 + phase as f32 * 3.0;
        painter.circle_stroke(c, r, Stroke::new(1.2, t::alpha(t::ACCENT, a * 0.5)));
    }
}
