//! WinUI 3 / Fluent 2 palette and hand-drawn controls.
//!
//! All controls (navigation items, pane toggle, buttons, slider, editable
//! value box, toggle switch, progress ring) are painted directly with egui's
//! painter so their appearance follows Fluent Design rather than egui defaults.

use egui::{Align, Align2, Color32, CornerRadius, FontId, Id, Key, Layout, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};

#[derive(Debug, Clone)]
pub struct FluentPalette {
    pub dark: bool,
    pub mica: Color32,
    pub pane: Color32,
    pub card: Color32,
    pub card_stroke: Color32,
    pub control_fill: Color32,
    pub control_fill_secondary: Color32,
    pub control_fill_disabled: Color32,
    pub control_stroke: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_disabled: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    pub text_on_accent: Color32,
    pub danger: Color32,
    pub danger_hover: Color32,
    pub warning: Color32,
    pub warning_hover: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub selected: Color32,
    pub separator: Color32,
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    // Mica layers are translucent on Windows so the desktop tint shows through;
    // on other platforms use opaque surfaces.
    let alpha = if cfg!(windows) { a } else { 255 };
    Color32::from_rgba_premultiplied(
        (r as u32 * alpha as u32 / 255) as u8,
        (g as u32 * alpha as u32 / 255) as u8,
        (b as u32 * alpha as u32 / 255) as u8,
        alpha,
    )
}

impl FluentPalette {
    pub fn from_dark(dark: bool) -> Self {
        if dark {
            Self {
                dark,
                mica: rgba(32, 32, 32, 235),
                pane: rgba(38, 38, 38, 220),
                card: rgba(43, 43, 43, 232),
                card_stroke: Color32::from_white_alpha(24),
                control_fill: Color32::from_gray(49),
                control_fill_secondary: Color32::from_gray(59),
                control_fill_disabled: Color32::from_gray(44),
                control_stroke: Color32::from_white_alpha(48),
                text_primary: Color32::from_gray(255),
                text_secondary: Color32::from_gray(197),
                text_disabled: Color32::from_gray(122),
                accent: Color32::from_rgb(96, 205, 255),
                accent_hover: Color32::from_rgb(138, 219, 255),
                accent_pressed: Color32::from_rgb(180, 232, 255),
                text_on_accent: Color32::from_gray(10),
                danger: Color32::from_rgb(241, 112, 123),
                danger_hover: Color32::from_rgb(255, 138, 148),
                warning: Color32::from_rgb(244, 179, 86),
                warning_hover: Color32::from_rgb(255, 199, 122),
                hover: Color32::from_white_alpha(18),
                pressed: Color32::from_white_alpha(28),
                selected: Color32::from_white_alpha(24),
                separator: Color32::from_white_alpha(20),
            }
        } else {
            Self {
                dark,
                mica: rgba(243, 243, 243, 238),
                pane: rgba(249, 249, 249, 224),
                card: rgba(255, 255, 255, 240),
                card_stroke: Color32::from_black_alpha(16),
                control_fill: Color32::from_gray(255),
                control_fill_secondary: Color32::from_rgb(243, 243, 243),
                control_fill_disabled: Color32::from_rgb(240, 240, 240),
                control_stroke: Color32::from_black_alpha(48),
                text_primary: Color32::from_rgb(26, 26, 26),
                text_secondary: Color32::from_rgb(93, 93, 93),
                text_disabled: Color32::from_rgb(157, 157, 157),
                accent: Color32::from_rgb(0, 103, 192),
                accent_hover: Color32::from_rgb(0, 90, 158),
                accent_pressed: Color32::from_rgb(0, 66, 117),
                text_on_accent: Color32::from_gray(255),
                danger: Color32::from_rgb(196, 43, 28),
                danger_hover: Color32::from_rgb(168, 36, 23),
                warning: Color32::from_rgb(232, 153, 46),
                warning_hover: Color32::from_rgb(209, 132, 30),
                hover: Color32::from_black_alpha(12),
                pressed: Color32::from_black_alpha(20),
                selected: Color32::from_black_alpha(16),
                separator: Color32::from_black_alpha(14),
            }
        }
    }

    pub fn muted(&self, color: Color32) -> Color32 {
        mix(color, self.control_fill_disabled, 0.62)
    }

    pub fn font(&self, size: f32) -> FontId {
        FontId::new(size, egui::FontFamily::Proportional)
    }
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let lerp = |x: u8, y: u8| (x as f32 * (1.0 - t) + y as f32 * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        lerp(a.r(), b.r()),
        lerp(a.g(), b.g()),
        lerp(a.b(), b.b()),
        lerp(a.a(), b.a()),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Accent,
    Warning,
    Danger,
    Subtle,
}

/// A WinUI 3 style rounded button, painted by hand.
pub fn fluent_button(
    ui: &mut Ui,
    label: &str,
    width: f32,
    height: f32,
    enabled: bool,
    variant: ButtonVariant,
    palette: &FluentPalette,
) -> bool {
    let resp = ui.allocate_response(
        Vec2::new(width, height),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    let rect = resp.rect;
    let radius = 6.0;

    let (fill, hover_fill, pressed_fill, text_color, stroke) = match variant {
        ButtonVariant::Accent => (
            palette.accent,
            palette.accent_hover,
            palette.accent_pressed,
            palette.text_on_accent,
            None,
        ),
        ButtonVariant::Warning => (
            palette.warning,
            palette.warning_hover,
            palette.warning_hover,
            palette.text_on_accent,
            None,
        ),
        ButtonVariant::Danger => (
            palette.danger,
            palette.danger_hover,
            palette.danger_hover,
            palette.text_on_accent,
            None,
        ),
        ButtonVariant::Subtle => (
            palette.control_fill,
            mix(palette.control_fill, palette.hover, 1.0),
            mix(palette.control_fill, palette.pressed, 1.0),
            palette.text_primary,
            Some(Stroke::new(1.0, palette.control_stroke)),
        ),
    };

    let fill = if !enabled {
        palette.control_fill_disabled
    } else if resp.is_pointer_button_down_on() {
        pressed_fill
    } else if resp.hovered() {
        hover_fill
    } else {
        fill
    };
    let text_color = if enabled { text_color } else { palette.text_disabled };

    ui.painter()
        .rect_filled(rect, CornerRadius::same(6), fill);
    if let Some(stroke) = stroke {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            if enabled { stroke } else { Stroke::new(1.0, palette.muted(palette.control_stroke)) },
            StrokeKind::Inside,
        );
    }
    if enabled && resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            CornerRadius::same((radius + 2.0) as u8),
            Stroke::new(2.0, palette.accent),
            StrokeKind::Inside,
        );
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        palette.font(14.0),
        text_color,
    );

    let keyboard = enabled
        && resp.has_focus()
        && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
    enabled && (resp.clicked() || keyboard)
}

/// Fluent `TextBox` with a custom painted frame; supports full keyboard editing.
pub fn fluent_text_box(
    ui: &mut Ui,
    id: Id,
    text: &mut String,
    width: f32,
    enabled: bool,
    invalid: bool,
    font: FontId,
    palette: &FluentPalette,
) -> Response {
    let height = 34.0;
    let rect = Rect::from_min_size(ui.cursor().min, Vec2::new(width, height));
    let outer = ui.allocate_rect(rect, if enabled { Sense::click() } else { Sense::hover() });

    let fill = if enabled {
        palette.control_fill
    } else {
        palette.control_fill_disabled
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(5), fill);

    let inner = rect.shrink2(Vec2::new(10.0, 5.0));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("fluent_text_box")
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.set_clip_rect(rect);
    let edit = child.add(
        egui::TextEdit::singleline(text)
            .id(id)
            .frame(egui::Frame::NONE)
            .font(font)
            .interactive(enabled)
            .text_color(if enabled {
                palette.text_primary
            } else {
                palette.text_disabled
            })
            .desired_width(inner.width()),
    );

    let border = if !enabled {
        Stroke::new(1.0, palette.muted(palette.control_stroke))
    } else if invalid {
        Stroke::new(2.0, palette.danger)
    } else if edit.has_focus() {
        Stroke::new(2.0, palette.accent)
    } else {
        Stroke::new(1.0, palette.control_stroke)
    };
    ui.painter()
        .rect_stroke(rect, CornerRadius::same(5), border, StrokeKind::Inside);

    if outer.clicked() {
        edit.request_focus();
    }
    edit
}

/// WinUI 3 `Slider`: track, accent fill, circular thumb, pointer drag + keyboard.
pub fn fluent_slider(
    ui: &mut Ui,
    value: &mut u64,
    min: u64,
    max: u64,
    enabled: bool,
    palette: &FluentPalette,
) -> bool {
    let height = 32.0;
    let resp = ui.allocate_response(
        Vec2::new(ui.available_width(), height),
        if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let rect = resp.rect;
    let track = Rect::from_min_max(
        pos2(rect.left() + 10.0, rect.center().y - 2.0),
        pos2(rect.right() - 10.0, rect.center().y + 2.0),
    );
    let span = max.saturating_sub(min).max(1);
    let ratio = ((*value).saturating_sub(min).min(span)) as f32 / span as f32;
    let thumb_x = track.left() + ratio * track.width();
    let center = pos2(thumb_x, rect.center().y);

    let track_fill = if enabled {
        palette.control_fill_secondary
    } else {
        palette.muted(palette.control_fill_secondary)
    };
    let active_fill = if enabled {
        palette.accent
    } else {
        palette.muted(palette.accent)
    };

    ui.painter()
        .rect_filled(track, CornerRadius::same(2), track_fill);
    if ratio > 0.0 {
        let active = Rect::from_min_max(
            track.left_top(),
            pos2(thumb_x, track.bottom()),
        );
        ui.painter()
            .rect_filled(active, CornerRadius::same(2), active_fill);
    }

    // Subtle shadow ring + WinUI slider thumb.
    ui.painter()
        .circle_filled(center, 11.0, palette.hover);
    let thumb_color = if enabled {
        palette.accent
    } else {
        palette.muted(palette.accent)
    };
    ui.painter().circle_filled(center, 8.5, thumb_color);
    ui.painter().circle_stroke(
        center,
        8.5,
        Stroke::new(
            2.0,
            if palette.dark {
                Color32::from_gray(245)
            } else {
                Color32::from_gray(255)
            },
        ),
    );
    if enabled && resp.has_focus() {
        ui.painter()
            .circle_stroke(center, 12.0, Stroke::new(2.0, palette.accent));
    }
    if !enabled {
        return false;
    }

    let mut changed = false;
    if resp.is_pointer_button_down_on() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0);
            let new_value = min + ((t * span as f32).round() as u64).min(span);
            if new_value != *value {
                *value = new_value;
                changed = true;
            }
            resp.request_focus();
        }
    }

    if resp.has_focus() {
        let step = (span / 100).max(1);
        let mut delta: i128 = 0;
        ui.input(|i| {
            if i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowDown) {
                delta -= step as i128;
            }
            if i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::ArrowUp) {
                delta += step as i128;
            }
            if i.key_pressed(Key::PageDown) {
                delta -= (step * 10) as i128;
            }
            if i.key_pressed(Key::PageUp) {
                delta += (step * 10) as i128;
            }
        });
        if delta != 0 {
            *value = ((*value as i128 + delta).clamp(min as i128, max as i128)) as u64;
            changed = true;
        }
        if ui.input(|i| i.key_pressed(Key::Home)) && *value != min {
            *value = min;
            changed = true;
        }
        if ui.input(|i| i.key_pressed(Key::End)) && *value != max {
            *value = max;
            changed = true;
        }
    }
    changed
}

/// WinUI 3 `ToggleSwitch` with Fluent styling and a checkmark when enabled.
pub fn fluent_toggle_switch(
    ui: &mut Ui,
    on: &mut bool,
    title: &str,
    description: &str,
    palette: &FluentPalette,
) -> bool {
    let row = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), 54.0));
    let resp = ui.allocate_rect(row, Sense::click());
    let sw = Rect::from_min_size(row.left_top() + Vec2::new(0.0, 3.0), Vec2::new(46.0, 22.0));
    let radius = 11.0;

    let fill = if *on {
        palette.accent
    } else {
        palette.control_fill_secondary
    };
    ui.painter()
        .rect_filled(sw, CornerRadius::same(radius as u8), fill);
    if !*on {
        ui.painter().rect_stroke(
            sw,
            CornerRadius::same(radius as u8),
            Stroke::new(1.0, palette.control_stroke),
            StrokeKind::Inside,
        );
    }

    let knob_x = if *on {
        sw.right() - 11.0
    } else {
        sw.left() + 11.0
    };
    let knob = pos2(knob_x, sw.center().y);
    ui.painter()
        .circle_filled(knob + Vec2::new(0.0, 1.0), 9.0, palette.hover);
    ui.painter().circle_filled(
        knob,
        8.5,
        if palette.dark {
            Color32::from_gray(245)
        } else {
            Color32::from_gray(255)
        },
    );
    if *on {
        // Small checkmark inside the knob to make the "checked" state obvious.
        let p = [
            pos2(knob.x - 3.5, knob.y + 0.2),
            pos2(knob.x - 1.0, knob.y + 2.8),
            pos2(knob.x + 3.8, knob.y - 2.6),
        ];
        for pair in p.windows(2) {
            ui.painter().line_segment(
                [pair[0], pair[1]],
                Stroke::new(1.8, palette.accent),
            );
        }
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            sw.expand(3.0),
            CornerRadius::same((radius + 3.0) as u8),
            Stroke::new(2.0, palette.accent),
            StrokeKind::Inside,
        );
    }

    ui.painter().text(
        pos2(row.left() + 60.0, row.top() + 13.0),
        Align2::LEFT_CENTER,
        title,
        palette.font(14.5),
        palette.text_primary,
    );
    ui.painter().text(
        pos2(row.left() + 60.0, row.top() + 35.0),
        Align2::LEFT_CENTER,
        description,
        palette.font(12.0),
        palette.text_secondary,
    );

    let keyboard = resp.has_focus()
        && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
    if resp.clicked() || keyboard {
        *on = !*on;
        resp.request_focus();
        true
    } else {
        false
    }
}

/// A rounded Fluent card with a title and custom content.
pub fn fluent_card<R>(
    ui: &mut Ui,
    title: &str,
    height: f32,
    palette: &FluentPalette,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    let rect = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), height));
    ui.allocate_rect(rect, Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(8), palette.card);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, palette.card_stroke),
        StrokeKind::Inside,
    );

    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("fluent_card", title))
            .max_rect(rect.shrink2(Vec2::new(20.0, 16.0)))
            .layout(Layout::top_down(Align::LEFT)),
    );
    child.set_clip_rect(rect);
    child.label(
        egui::RichText::new(title)
            .font(palette.font(14.0))
            .color(palette.text_secondary),
    );
    child.add_space(12.0);
    content(&mut child)
}

/// Custom-drawn NavigationView item with Fluent selection indicator.
pub fn draw_nav_item(
    ui: &mut Ui,
    rect: Rect,
    icon: &str,
    label: &str,
    selected: bool,
    expanded: bool,
    palette: &FluentPalette,
) -> bool {
    let resp = ui.allocate_rect(rect, Sense::click());
    let fill = if resp.is_pointer_button_down_on() {
        palette.pressed
    } else if selected {
        palette.selected
    } else if resp.hovered() {
        palette.hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), fill);
    }
    if selected {
        let bar = Rect::from_min_size(
            pos2(rect.left() + 2.0, rect.center().y - 10.0),
            Vec2::new(3.0, 20.0),
        );
        ui.painter()
            .rect_filled(bar, CornerRadius::same(2), palette.accent);
    }
    let icon_color = if selected {
        palette.accent
    } else {
        palette.text_primary
    };
    let icon_center = if expanded {
        pos2(rect.left() + 34.0, rect.center().y)
    } else {
        rect.center()
    };
    if icon == "chip" {
        draw_memory_icon(ui, icon_center, icon_color);
    } else {
        ui.painter().text(
            icon_center,
            Align2::CENTER_CENTER,
            icon,
            palette.font(19.0),
            icon_color,
        );
    }
    if expanded {
        ui.painter().text(
            pos2(rect.left() + 58.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            palette.font(14.0),
            if selected {
                palette.text_primary
            } else {
                palette.text_secondary
            },
        );
    }
    resp.clicked()
}

/// Hand-drawn memory chip icon for the NavigationView item.
fn draw_memory_icon(ui: &Ui, center: Pos2, color: Color32) {
    let body = Rect::from_center_size(center, Vec2::new(14.0, 12.0));
    let stroke = Stroke::new(1.4, color);
    ui.painter()
        .rect_stroke(body, CornerRadius::same(2), stroke, StrokeKind::Inside);
    let inner = Rect::from_center_size(center, Vec2::new(6.0, 5.0));
    ui.painter()
        .rect_stroke(inner, CornerRadius::same(1), stroke, StrokeKind::Inside);
    for i in -1..=1 {
        let dx = i as f32 * 4.0;
        ui.painter().line_segment(
            [pos2(center.x + dx, body.top() - 2.5), pos2(center.x + dx, body.top())],
            stroke,
        );
        ui.painter().line_segment(
            [pos2(center.x + dx, body.bottom()), pos2(center.x + dx, body.bottom() + 2.5)],
            stroke,
        );
    }
    for dy in [-3.0, 3.0] {
        ui.painter().line_segment(
            [pos2(body.left() - 2.5, center.y + dy), pos2(body.left(), center.y + dy)],
            stroke,
        );
        ui.painter().line_segment(
            [pos2(body.right(), center.y + dy), pos2(body.right() + 2.5, center.y + dy)],
            stroke,
        );
    }
}

/// Custom-drawn hamburger / pane toggle button.
pub fn draw_pane_toggle(
    ui: &mut Ui,
    rect: Rect,
    expanded: bool,
    palette: &FluentPalette,
) -> bool {
    let resp = ui.allocate_rect(rect, Sense::click());
    let fill = if resp.is_pointer_button_down_on() {
        palette.pressed
    } else if resp.hovered() {
        palette.hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), fill);
    }
    let stroke = Stroke::new(1.5, palette.text_primary);
    let cx = rect.center().x;
    let cy = rect.center().y;
    if expanded {
        // Three-line Fluent NavigationView icon.
        for dy in [-5.0, 0.0, 5.0] {
            ui.painter().line_segment(
                [pos2(cx - 8.0, cy + dy), pos2(cx + 8.0, cy + dy)],
                stroke,
            );
        }
    } else {
        ui.painter().line_segment(
            [pos2(cx - 8.0, cy - 5.0), pos2(cx + 8.0, cy - 5.0)],
            stroke,
        );
        ui.painter().line_segment(
            [pos2(cx - 8.0, cy), pos2(cx + 8.0, cy)],
            stroke,
        );
        ui.painter().line_segment(
            [pos2(cx - 6.0, cy + 5.0), pos2(cx + 6.0, cy + 5.0)],
            stroke,
        );
    }
    resp.clicked()
}

/// WinUI 3 `ProgressRing` (five rotating tapered-looking arcs).
pub fn draw_progress_ring(ui: &Ui, center: Pos2, radius: f32, time: f64, color: Color32) {
    let rotation = (time * 2.2) as f32;
    for i in 0..5 {
        let start = rotation + i as f32 * (std::f32::consts::TAU / 5.0);
        let sweep = 0.68_f32;
        let alpha = (40 + i * 42) as u8;
        let mut points = Vec::with_capacity(9);
        for s in 0..=8 {
            let angle = start + sweep * (s as f32 / 8.0);
            points.push(pos2(
                center.x + radius * angle.cos(),
                center.y + radius * angle.sin(),
            ));
        }
        ui.painter().add(Shape::Path(egui::epaint::PathShape {
            points,
            closed: false,
            fill: Color32::TRANSPARENT,
            stroke: Stroke::new(2.6, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)).into(),
        }));
    }
}

pub fn pos2(x: f32, y: f32) -> Pos2 {
    Pos2::new(x, y)
}
