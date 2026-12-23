use crate::audio::format_duration;
use eframe::egui::{
    self, Color32, CornerRadius, Frame, Margin, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Vec2,
};
use std::time::Duration;

// Studio dark palette
pub const BG_CANVAS: Color32 = Color32::from_rgb(0x0B, 0x0E, 0x14);
pub const BG_PANEL: Color32 = Color32::from_rgb(0x10, 0x14, 0x1D);
pub const BG_CARD: Color32 = Color32::from_rgb(0x15, 0x1B, 0x26);
pub const BG_CARD_HOVER: Color32 = Color32::from_rgb(0x1B, 0x23, 0x32);
pub const BG_CONTROL: Color32 = Color32::from_rgb(0x1F, 0x28, 0x38);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x25, 0x2F, 0x42);
pub const ACCENT: Color32 = Color32::from_rgb(0x00, 0xB4, 0xFF);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0x0A, 0x34, 0x4A);
pub const PLAYING_GREEN: Color32 = Color32::from_rgb(0x10, 0xB9, 0x81);
pub const PAUSED_AMBER: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);
pub const DANGER_RED: Color32 = Color32::from_rgb(0xEF, 0x44, 0x44);
pub const DANGER_SOFT: Color32 = Color32::from_rgb(0x3F, 0x17, 0x1A);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xEB, 0xF0, 0xF7);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x8B, 0x95, 0xA8);

pub const CLIP_COLOR_PALETTE: &[(&str, [u8; 3])] = &[
    ("Cyan", [0x00, 0xB4, 0xFF]),
    ("Emerald", [0x10, 0xB9, 0x81]),
    ("Amber", [0xF5, 0x9E, 0x0B]),
    ("Rose", [0xF4, 0x3F, 0x5E]),
    ("Violet", [0x8B, 0x5C, 0xF6]),
    ("Indigo", [0x63, 0x66, 0xF1]),
    ("Teal", [0x14, 0xB8, 0xA6]),
    ("Coral", [0xFB, 0x71, 0x85]),
];

pub const CLIP_ICONS: &[(&str, &str)] = &[
    ("wave", "Wave"),
    ("bolt", "Bolt"),
    ("bell", "Bell"),
    ("music", "Note"),
    ("mic", "Mic"),
    ("flame", "Flame"),
    ("game", "Pad"),
    ("star", "Star"),
    ("horn", "Horn"),
];

pub fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_PANEL;
    visuals.panel_fill = BG_CANVAS;
    visuals.extreme_bg_color = BG_CARD;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.bg_fill = BG_CONTROL;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
    visuals.widgets.hovered.bg_fill = BG_CARD_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT.linear_multiply(0.7));
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    visuals.widgets.active.bg_fill = ACCENT_SOFT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.selection.bg_fill = ACCENT.linear_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    ctx.set_visuals(visuals);
}

pub fn tool_badge(ui: &mut egui::Ui, name: &str, found: bool) {
    let (bg, fg, txt) = if found {
        (
            Color32::from_rgb(0x0F, 0x29, 0x22),
            PLAYING_GREEN,
            format!("{name}: OK"),
        )
    } else {
        (DANGER_SOFT, DANGER_RED, format!("{name}: Missing"))
    };
    Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(txt).size(11.0).strong().color(fg));
        });
}

#[derive(Clone, Copy)]
pub enum IconKind {
    Play,
    Pause,
    Stop,
    Restart,
    Loop,
    Close,
    Star(bool),
    More,
    Speaker(bool),
}

pub fn paint_brand_mark(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, CornerRadius::same(5), ACCENT_SOFT);
    let bars = [(0.22, 0.35), (0.50, 0.72), (0.78, 0.48)];
    for (fx, fh) in bars {
        let x = rect.left() + rect.width() * fx;
        let half = rect.height() * fh * 0.5;
        painter.line_segment(
            [
                Pos2::new(x, rect.center().y - half),
                Pos2::new(x, rect.center().y + half),
            ],
            Stroke::new(2.4_f32, ACCENT),
        );
    }
}

pub fn transport_circle_button(
    ui: &mut egui::Ui,
    icon: IconKind,
    fill: Color32,
    fg: Color32,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    let bg = if resp.hovered() {
        fill.linear_multiply(1.12)
    } else {
        fill
    };
    ui.painter().circle_filled(rect.center(), 14.5, bg);
    paint_icon(ui.painter(), rect.shrink(8.0), icon, fg);
    resp.on_hover_text(tooltip)
}

pub fn transport_small_button(
    ui: &mut egui::Ui,
    icon: IconKind,
    active_tint: Option<Color32>,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    let bg = match active_tint {
        Some(c) => c.linear_multiply(0.22),
        None if resp.hovered() => BG_CARD_HOVER,
        None => BG_CONTROL,
    };
    let border = match active_tint {
        Some(c) => c,
        None if resp.hovered() => ACCENT,
        None => BORDER_SUBTLE,
    };
    let fg = active_tint.unwrap_or(TEXT_PRIMARY);
    ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    paint_icon(ui.painter(), rect.shrink(7.0), icon, fg);
    resp.on_hover_text(tooltip)
}

pub fn icon_button(
    ui: &mut egui::Ui,
    icon: IconKind,
    color: Color32,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), BG_CONTROL);
    }
    paint_icon(ui.painter(), rect.shrink(5.0), icon, color);
    resp.on_hover_text(tooltip)
}

pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: IconKind, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.5;
    match icon {
        IconKind::Play => {
            let pts = vec![
                Pos2::new(c.x - r * 0.55, c.y - r * 0.85),
                Pos2::new(c.x - r * 0.55, c.y + r * 0.85),
                Pos2::new(c.x + r * 0.85, c.y),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        IconKind::Pause => {
            let w = r * 0.42;
            let h = r * 0.82;
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(c.x - r * 0.45, c.y), Vec2::new(w, h * 2.0)),
                CornerRadius::same(1),
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(c.x + r * 0.45, c.y), Vec2::new(w, h * 2.0)),
                CornerRadius::same(1),
                color,
            );
        }
        IconKind::Stop => {
            painter.rect_filled(
                Rect::from_center_size(c, Vec2::splat(r * 1.45)),
                CornerRadius::same(2),
                color,
            );
        }
        IconKind::Restart => {
            let steps = 16;
            let start = std::f32::consts::FRAC_PI_4;
            let end = start + std::f32::consts::TAU * 0.78;
            let pts: Vec<Pos2> = (0..=steps)
                .map(|i| {
                    let a = start + (end - start) * (i as f32 / steps as f32);
                    Pos2::new(c.x + a.cos() * r * 0.82, c.y + a.sin() * r * 0.82)
                })
                .collect();
            painter.add(egui::Shape::line(pts, Stroke::new(1.7_f32, color)));
            let tip = Pos2::new(c.x + start.cos() * r * 0.82, c.y + start.sin() * r * 0.82);
            painter.circle_filled(tip, 1.8, color);
        }
        IconKind::Loop => {
            let w = r * 1.5;
            let h = r * 0.9;
            let box_rect = Rect::from_center_size(c, Vec2::new(w, h));
            painter.rect_stroke(
                box_rect,
                CornerRadius::same(3),
                Stroke::new(1.4_f32, color),
                StrokeKind::Inside,
            );
            let tip = Pos2::new(box_rect.right(), box_rect.top());
            painter.circle_filled(tip, 1.8, color);
            let tip2 = Pos2::new(box_rect.left(), box_rect.bottom());
            painter.circle_filled(tip2, 1.8, color);
        }
        IconKind::Close => {
            let d = r * 0.72;
            painter.line_segment(
                [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                Stroke::new(1.7_f32, color),
            );
            painter.line_segment(
                [Pos2::new(c.x - d, c.y + d), Pos2::new(c.x + d, c.y - d)],
                Stroke::new(1.7_f32, color),
            );
        }
        IconKind::Star(filled) => {
            let mut pts = Vec::with_capacity(10);
            for i in 0..10 {
                let angle = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
                let rad = if i % 2 == 0 { r * 0.95 } else { r * 0.42 };
                pts.push(Pos2::new(c.x + angle.cos() * rad, c.y + angle.sin() * rad));
            }
            if filled {
                painter.add(egui::Shape::convex_polygon(
                    pts[..10].to_vec(),
                    color,
                    Stroke::NONE,
                ));
                // Overlay triangles cleanly for concave star fill.
                for i in 0..5 {
                    let outer = pts[i * 2];
                    let prev = pts[(i * 2 + 9) % 10];
                    let next = pts[i * 2 + 1];
                    painter.add(egui::Shape::convex_polygon(
                        vec![c, prev, outer, next],
                        color,
                        Stroke::NONE,
                    ));
                }
            } else {
                pts.push(pts[0]);
                painter.add(egui::Shape::line(pts, Stroke::new(1.3_f32, color)));
            }
        }
        IconKind::More => {
            for dx in [-0.65_f32, 0.0, 0.65] {
                painter.circle_filled(Pos2::new(c.x + dx * r, c.y), 1.6, color);
            }
        }
        IconKind::Speaker(active) => {
            let cone = vec![
                Pos2::new(c.x - r * 0.85, c.y - r * 0.35),
                Pos2::new(c.x - r * 0.35, c.y - r * 0.35),
                Pos2::new(c.x + r * 0.15, c.y - r * 0.8),
                Pos2::new(c.x + r * 0.15, c.y + r * 0.8),
                Pos2::new(c.x - r * 0.35, c.y + r * 0.35),
                Pos2::new(c.x - r * 0.85, c.y + r * 0.35),
            ];
            painter.add(egui::Shape::convex_polygon(cone, color, Stroke::NONE));
            if active {
                painter.line_segment(
                    [
                        Pos2::new(c.x + r * 0.52, c.y - r * 0.42),
                        Pos2::new(c.x + r * 0.52, c.y + r * 0.42),
                    ],
                    Stroke::new(1.5_f32, color),
                );
                painter.line_segment(
                    [
                        Pos2::new(c.x + r * 0.85, c.y - r * 0.65),
                        Pos2::new(c.x + r * 0.85, c.y + r * 0.65),
                    ],
                    Stroke::new(1.3_f32, color),
                );
            } else {
                painter.line_segment(
                    [
                        Pos2::new(c.x + r * 0.42, c.y - r * 0.42),
                        Pos2::new(c.x + r * 0.92, c.y + r * 0.42),
                    ],
                    Stroke::new(1.7_f32, color),
                );
            }
        }
    }
}

pub fn paint_clip_icon(painter: &egui::Painter, rect: Rect, icon_id: &str, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.46;
    match icon_id {
        "bolt" => {
            let pts = vec![
                Pos2::new(c.x + r * 0.15, c.y - r),
                Pos2::new(c.x - r * 0.55, c.y + r * 0.08),
                Pos2::new(c.x + r * 0.08, c.y + r * 0.08),
                Pos2::new(c.x - r * 0.15, c.y + r),
                Pos2::new(c.x + r * 0.55, c.y - r * 0.08),
                Pos2::new(c.x - r * 0.08, c.y - r * 0.08),
            ];
            painter.add(egui::Shape::line(
                pts.into_iter().chain(std::iter::once(Pos2::new(c.x + r * 0.15, c.y - r))).collect(),
                Stroke::new(1.5_f32, color),
            ));
        }
        "bell" => {
            let top = Pos2::new(c.x, c.y - r * 0.75);
            let bl = Pos2::new(c.x - r * 0.72, c.y + r * 0.45);
            let br = Pos2::new(c.x + r * 0.72, c.y + r * 0.45);
            painter.add(egui::Shape::line(
                vec![bl, Pos2::new(c.x - r * 0.42, c.y - r * 0.35), top, Pos2::new(c.x + r * 0.42, c.y - r * 0.35), br, bl],
                Stroke::new(1.5_f32, color),
            ));
            painter.circle_filled(Pos2::new(c.x, c.y + r * 0.72), 1.6, color);
        }
        "music" => {
            painter.circle_filled(Pos2::new(c.x - r * 0.3, c.y + r * 0.45), r * 0.34, color);
            painter.line_segment(
                [Pos2::new(c.x, c.y + r * 0.45), Pos2::new(c.x, c.y - r * 0.7)],
                Stroke::new(1.6_f32, color),
            );
            painter.line_segment(
                [Pos2::new(c.x, c.y - r * 0.7), Pos2::new(c.x + r * 0.65, c.y - r * 0.45)],
                Stroke::new(1.8_f32, color),
            );
        }
        "mic" => {
            let body = Rect::from_center_size(Pos2::new(c.x, c.y - r * 0.2), Vec2::new(r * 0.75, r * 1.15));
            painter.rect_filled(body, CornerRadius::same(3), color);
            painter.line_segment(
                [Pos2::new(c.x, c.y + r * 0.42), Pos2::new(c.x, c.y + r * 0.85)],
                Stroke::new(1.5_f32, color),
            );
            painter.line_segment(
                [Pos2::new(c.x - r * 0.4, c.y + r * 0.85), Pos2::new(c.x + r * 0.4, c.y + r * 0.85)],
                Stroke::new(1.5_f32, color),
            );
        }
        "flame" => {
            let pts = vec![
                Pos2::new(c.x, c.y - r * 0.9),
                Pos2::new(c.x + r * 0.55, c.y),
                Pos2::new(c.x + r * 0.4, c.y + r * 0.7),
                Pos2::new(c.x, c.y + r * 0.85),
                Pos2::new(c.x - r * 0.4, c.y + r * 0.7),
                Pos2::new(c.x - r * 0.55, c.y),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        "game" => {
            let pad = Rect::from_center_size(c, Vec2::new(r * 1.85, r * 1.1));
            painter.rect_stroke(pad, CornerRadius::same(4), Stroke::new(1.5_f32, color), StrokeKind::Inside);
            painter.circle_filled(Pos2::new(c.x - r * 0.42, c.y), 1.6, color);
            painter.circle_filled(Pos2::new(c.x + r * 0.42, c.y), 1.6, color);
        }
        "star" => paint_icon(painter, rect, IconKind::Star(true), color),
        "horn" => {
            let pts = vec![
                Pos2::new(c.x - r * 0.75, c.y + r * 0.15),
                Pos2::new(c.x + r * 0.55, c.y - r * 0.68),
                Pos2::new(c.x + r * 0.55, c.y + r * 0.68),
                Pos2::new(c.x - r * 0.75, c.y + r * 0.4),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        _ => {
            // Default "wave"
            for (dx, fh) in [(-0.62_f32, 0.45_f32), (-0.2, 0.9), (0.22, 0.6), (0.62, 0.35)] {
                let x = c.x + dx * r;
                let h = fh * r;
                painter.line_segment(
                    [Pos2::new(x, c.y - h), Pos2::new(x, c.y + h)],
                    Stroke::new(1.8_f32, color),
                );
            }
        }
    }
}

pub struct WaveformSeekResult {
    pub dragging_secs: Option<f64>,
    pub commit_secs: Option<f64>,
}

#[allow(clippy::too_many_arguments)]
pub fn waveform_seek_bar(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    waveform: &[u8],
    current_secs: f64,
    total_secs: f64,
    trim_start_secs: f64,
    trim_end_secs: f64,
    accent: Color32,
) -> WaveformSeekResult {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());
    let painter = ui.painter();

    painter.rect_filled(rect, CornerRadius::same(5), BG_CANVAS);
    painter.rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(
            1.0_f32,
            if resp.hovered() || resp.dragged() {
                accent.linear_multiply(0.55)
            } else {
                BORDER_SUBTLE
            },
        ),
        StrokeKind::Inside,
    );

    let safe_total = total_secs.max(0.01);
    let progress_frac = (current_secs / safe_total).clamp(0.0, 1.0) as f32;
    let trim_start_frac = (trim_start_secs / safe_total).clamp(0.0, 1.0) as f32;
    let trim_end_frac = (trim_end_secs / safe_total).clamp(trim_start_frac as f64, 1.0) as f32;

    let inner = rect.shrink2(Vec2::new(4.0, 3.0));
    let bins = if waveform.is_empty() { 32 } else { waveform.len() };
    let step = inner.width() / bins as f32;
    let bar_w = (step * 0.62).clamp(1.5, 4.0);

    for i in 0..bins {
        let frac = (i as f32 + 0.5) / bins as f32;
        let amp = if waveform.is_empty() {
            0.22
        } else {
            (waveform[i] as f32 / 100.0).max(0.1)
        };
        let bar_h = (inner.height() * amp).max(3.0);
        let x = inner.left() + (i as f32 + 0.5) * step;
        let bar_rect = Rect::from_center_size(Pos2::new(x, inner.center().y), Vec2::new(bar_w, bar_h));

        let in_trim = frac >= trim_start_frac && frac <= trim_end_frac;
        let color = if !in_trim {
            Color32::from_rgb(0x28, 0x30, 0x3E)
        } else if frac <= progress_frac {
            accent
        } else {
            Color32::from_rgb(0x47, 0x55, 0x6B)
        };
        painter.rect_filled(bar_rect, CornerRadius::same(1), color);
    }

    // Draw trim boundary markers when trimmed.
    if trim_start_frac > 0.01 {
        let tx = inner.left() + inner.width() * trim_start_frac;
        painter.line_segment(
            [Pos2::new(tx, rect.top() + 1.0), Pos2::new(tx, rect.bottom() - 1.0)],
            Stroke::new(1.5_f32, PAUSED_AMBER),
        );
    }
    if trim_end_frac < 0.99 {
        let tx = inner.left() + inner.width() * trim_end_frac;
        painter.line_segment(
            [Pos2::new(tx, rect.top() + 1.0), Pos2::new(tx, rect.bottom() - 1.0)],
            Stroke::new(1.5_f32, PAUSED_AMBER),
        );
    }

    // Playhead hairline
    let px = inner.left() + inner.width() * progress_frac;
    painter.line_segment(
        [Pos2::new(px, rect.top() + 2.0), Pos2::new(px, rect.bottom() - 2.0)],
        Stroke::new(1.8_f32, TEXT_PRIMARY),
    );

    let mut dragging_secs = None;
    let mut commit_secs = None;

    if let Some(pos) = resp.interact_pointer_pos() {
        let frac = ((pos.x - inner.left()) / inner.width()).clamp(0.0, 1.0) as f64;
        let secs = frac * safe_total;
        if resp.dragged() {
            dragging_secs = Some(secs);
        } else if resp.drag_stopped() || resp.clicked() {
            commit_secs = Some(secs);
        }
    } else if resp.drag_stopped() {
        commit_secs = Some(current_secs);
    }

    if let Some(hover_pos) = resp.hover_pos() {
        let hx = hover_pos.x.clamp(inner.left(), inner.right());
        painter.line_segment(
            [Pos2::new(hx, rect.top() + 2.0), Pos2::new(hx, rect.bottom() - 2.0)],
            Stroke::new(1.0_f32, TEXT_MUTED),
        );
        let frac = ((hx - inner.left()) / inner.width()).clamp(0.0, 1.0) as f64;
        let tip_dur = Duration::from_secs_f64(frac * safe_total);
        resp.on_hover_text(format!("Seek to {}", format_duration(tip_dur)));
    }

    WaveformSeekResult {
        dragging_secs,
        commit_secs,
    }
}
