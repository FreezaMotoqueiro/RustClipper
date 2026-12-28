//! Sistema de design: cores, tipografia, medidas e componentes reutilizáveis.
//! As páginas não definem cores nem tamanhos próprios.

mod icons;
mod widgets;

pub use icons::{Icon, icon};
pub use widgets::*;

use eframe::egui::{self, *};
use std::sync::Arc;

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub const BG: Color32 = rgb(0x0A0A0A);
pub const BG2: Color32 = rgb(0x121212);
pub const NAV: Color32 = rgb(0x151515);
pub const PANEL: Color32 = rgb(0x1B1B1B);
pub const PANEL2: Color32 = rgb(0x171717);
pub const INPUT: Color32 = rgb(0x101010);
pub const HOVER: Color32 = rgb(0x282828);
pub const PRESSED: Color32 = rgb(0x333333);
pub const BORDER: Color32 = rgb(0x303030);
pub const BORDER_HOVER: Color32 = rgb(0x484848);
pub const DIVIDER: Color32 = rgb(0x2A2A2A);
pub const TEXT: Color32 = rgb(0xF2F2F2);
pub const TEXT2: Color32 = rgb(0xB0B0B0);
pub const MUTED: Color32 = rgb(0x969696);
pub const DISABLED: Color32 = rgb(0x707070);
pub const ACCENT: Color32 = rgb(0xC24B4B);
pub const ACCENT_HOVER: Color32 = rgb(0xD65C5C);
pub const ACCENT_PRESSED: Color32 = rgb(0xA83D3D);
pub const ACCENT_SUBTLE: Color32 = rgb(0x382020);
/// Botão vermelho sob o ponteiro. `ACCENT_HOVER` não contrasta o bastante com
/// o texto branco.
pub const ACCENT_FILL_HOVER: Color32 = rgb(0xB54343);
pub const RECORDING: Color32 = rgb(0xFF4545);
pub const SUCCESS: Color32 = rgb(0x55B982);
pub const WARNING: Color32 = rgb(0xE8AE44);
pub const INFO: Color32 = rgb(0x6FA8DC);
pub const ERROR: Color32 = rgb(0xF05454);
pub const AUDIO_GREEN: Color32 = rgb(0x62D676);
pub const AUDIO_YELLOW: Color32 = rgb(0xE6D24A);
pub const AUDIO_ORANGE: Color32 = rgb(0xED983C);
pub const AUDIO_RED: Color32 = rgb(0xF04E4E);

pub mod size {
    pub const APP: f32 = 18.0;
    pub const TITLE: f32 = 20.0;
    pub const SECTION: f32 = 15.0;
    pub const NAV: f32 = 14.0;
    pub const BODY: f32 = 14.0;
    pub const SECONDARY: f32 = 13.0;
    pub const SMALL: f32 = 12.0;
    pub const TOP_BAR: f32 = 54.0;
    pub const SUB_BAR: f32 = 40.0;
    pub const TECH_BAR: f32 = 36.0;
    pub const CONTROL: f32 = 34.0;
    pub const MAIN_BUTTON: f32 = 42.0;
}

pub mod radius {
    pub const PANEL: f32 = 3.0;
    pub const BUTTON: f32 = 4.0;
    pub const INPUT: f32 = 3.0;
    pub const THUMB: f32 = 4.0;
    pub const DIALOG: f32 = 6.0;
}

/// Espaço entre painéis e margem externa.
pub const GAP: f32 = 8.0;
pub const PAD: f32 = 16.0;

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn apply(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    for (name, data) in [
        ("inter", &include_bytes!("../../assets/Inter-Regular.otf")[..]),
        ("inter-semibold", &include_bytes!("../../assets/Inter-SemiBold.otf")[..]),
    ] {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(data)));
    }
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let with = |first: &str| {
        let mut v = vec![first.to_string()];
        v.extend(fallback.iter().cloned());
        v
    };
    fonts.families.insert(FontFamily::Name("bold".into()), with("inter-semibold"));
    fonts.families.insert(FontFamily::Proportional, with("inter"));
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);

    ctx.all_styles_mut(|s| {
        let v = &mut s.visuals;
        *v = Visuals::dark();
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.window_shadow = Shadow::NONE;
        v.popup_shadow = Shadow::NONE;
        v.window_corner_radius = radius::DIALOG.into();
        v.menu_corner_radius = radius::BUTTON.into();
        v.extreme_bg_color = INPUT;
        v.text_edit_bg_color = Some(INPUT);
        v.faint_bg_color = BG2;
        v.selection.bg_fill = ACCENT_PRESSED;
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.hyperlink_color = ACCENT_HOVER;
        v.warn_fg_color = WARNING;
        v.error_fg_color = ERROR;
        v.slider_trailing_fill = true;
        v.weak_text_color = Some(MUTED);
        for (w, bg, line, text) in [
            (&mut v.widgets.noninteractive, PANEL, DIVIDER, TEXT),
            (&mut v.widgets.inactive, PANEL2, BORDER, TEXT),
            (&mut v.widgets.hovered, HOVER, BORDER_HOVER, TEXT),
            (&mut v.widgets.active, PRESSED, ACCENT, TEXT),
            (&mut v.widgets.open, HOVER, BORDER_HOVER, TEXT),
        ] {
            w.bg_fill = bg;
            w.weak_bg_fill = bg;
            w.bg_stroke = Stroke::new(1.0, line);
            w.fg_stroke = Stroke::new(1.0, text);
            w.corner_radius = radius::BUTTON.into();
            w.expansion = 0.0;
        }
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.spacing.interact_size.y = size::CONTROL;
        s.spacing.slider_width = 180.0;
        s.spacing.combo_width = 190.0;
        s.spacing.menu_margin = 4.0.into();
        s.spacing.scroll = style::ScrollStyle::solid();
        s.spacing.scroll.bar_width = 8.0;
        s.text_styles.insert(TextStyle::Heading, bold_font(size::TITLE));
        s.text_styles.insert(TextStyle::Body, FontId::proportional(size::BODY));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(size::BODY));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(size::SMALL));
    });
}

/// Duração das transições, ou nenhuma se o usuário pediu menos movimento.
pub fn set_motion(ctx: &Context, reduce: bool) {
    let time = if reduce { 0.0 } else { 0.1 };
    if ctx.global_style().animation_time != time {
        ctx.all_styles_mut(|s| s.animation_time = time);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f32 {
        let f = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }
    fn contrast(a: Color32, b: Color32) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_is_readable_on_every_surface() {
        for bg in [BG, BG2, NAV, PANEL, PANEL2, INPUT, HOVER] {
            for text in [TEXT, TEXT2, MUTED] {
                assert!(contrast(text, bg) >= 4.5, "{text:?} em {bg:?}: {}", contrast(text, bg));
            }
            for shape in [ACCENT, ACCENT_HOVER, RECORDING, SUCCESS, WARNING, ERROR] {
                assert!(contrast(shape, bg) >= 3.0, "{shape:?} em {bg:?}: {}", contrast(shape, bg));
            }
        }
        for fill in [ACCENT, ACCENT_FILL_HOVER, ACCENT_PRESSED] {
            assert!(contrast(Color32::WHITE, fill) >= 4.5, "{fill:?}");
        }
        for c in [AUDIO_GREEN, AUDIO_YELLOW, AUDIO_ORANGE, AUDIO_RED] {
            assert!(contrast(c, PANEL) >= 4.5);
        }
    }
}
