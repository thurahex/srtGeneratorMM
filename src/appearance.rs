use eframe::egui::{self, Color32, Stroke};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Light,
    Dark,
}

impl Theme {
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("dark") => Self::Dark,
            _ => Self::Light,
        }
    }

    pub fn setting(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn palette(self) -> Palette {
        let rgb = Color32::from_rgb;
        match self {
            Self::Light => Palette {
                background: rgb(245, 247, 250),
                surface: Color32::WHITE,
                border: rgb(197, 206, 217),
                text: rgb(19, 28, 42),
                secondary: rgb(67, 80, 99),
                accent: rgb(24, 73, 160),
                accent_text: Color32::WHITE,
                soft_accent: rgb(228, 237, 253),
                hover: rgb(234, 239, 247),
                error: rgb(155, 30, 42),
            },
            Self::Dark => Palette {
                background: rgb(19, 24, 34),
                surface: rgb(29, 36, 49),
                border: rgb(75, 89, 111),
                text: rgb(239, 244, 251),
                secondary: rgb(177, 190, 209),
                accent: rgb(160, 192, 255),
                accent_text: rgb(15, 32, 64),
                soft_accent: rgb(38, 55, 88),
                hover: rgb(44, 56, 77),
                error: rgb(255, 171, 177),
            },
        }
    }
}

pub struct Palette {
    pub background: Color32,
    pub surface: Color32,
    pub border: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub soft_accent: Color32,
    pub hover: Color32,
    pub error: Color32,
}

pub fn apply(context: &egui::Context, theme: Theme) {
    let palette = theme.palette();
    context.set_theme(match theme {
        Theme::Light => egui::Theme::Light,
        Theme::Dark => egui::Theme::Dark,
    });
    context.send_viewport_cmd(egui::ViewportCommand::SetTheme(match theme {
        Theme::Light => egui::SystemTheme::Light,
        Theme::Dark => egui::SystemTheme::Dark,
    }));
    let mut visuals = match theme {
        Theme::Light => egui::Visuals::light(),
        Theme::Dark => egui::Visuals::dark(),
    };
    visuals.panel_fill = palette.background;
    visuals.window_fill = palette.surface;
    visuals.window_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.extreme_bg_color = palette.surface;
    visuals.faint_bg_color = palette.hover;
    visuals.hyperlink_color = palette.accent;
    visuals.error_fg_color = palette.error;
    visuals.selection.bg_fill = palette.soft_accent;
    visuals.selection.stroke = Stroke::new(1.0_f32, palette.accent);

    visuals.widgets.noninteractive.fg_stroke.color = palette.text;
    visuals.widgets.noninteractive.bg_fill = palette.surface;
    visuals.widgets.noninteractive.bg_stroke.color = palette.border;
    for (widgets, fill, border) in [
        (
            &mut visuals.widgets.inactive,
            palette.surface,
            palette.border,
        ),
        (&mut visuals.widgets.hovered, palette.hover, palette.accent),
        (
            &mut visuals.widgets.active,
            palette.soft_accent,
            palette.accent,
        ),
        (
            &mut visuals.widgets.open,
            palette.soft_accent,
            palette.accent,
        ),
    ] {
        widgets.fg_stroke.color = palette.text;
        widgets.bg_fill = fill;
        widgets.weak_bg_fill = fill;
        widgets.bg_stroke = Stroke::new(1.0_f32, border);
        widgets.corner_radius = 7.0.into();
    }

    context.style_mut(|style| {
        style.visuals = visuals;
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.interact_size.y = 30.0;
        if let Some(body) = style.text_styles.get_mut(&egui::TextStyle::Body) {
            body.size = 15.0;
        }
        if let Some(button) = style.text_styles.get_mut(&egui::TextStyle::Button) {
            button.size = 14.0;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Color32) -> f32 {
        let [r, g, b, _] = color.to_array().map(|v| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        r * 0.2126 + g * 0.7152 + b * 0.0722
    }

    fn contrast(foreground: Color32, background: Color32) -> f32 {
        let a = luminance(foreground);
        let b = luminance(background);
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn both_themes_keep_text_and_actions_readable() {
        for theme in [Theme::Light, Theme::Dark] {
            let context = egui::Context::default();
            apply(&context, theme);
            let visuals = &context.style().visuals;
            let p = theme.palette();
            assert_eq!(visuals.dark_mode, theme == Theme::Dark);
            assert_eq!(visuals.text_color(), p.text);
            for background in [p.background, p.surface, p.hover, p.soft_accent] {
                for foreground in [p.text, p.secondary, p.accent, p.error] {
                    assert!(contrast(foreground, background) >= 4.5);
                }
            }
            assert!(contrast(p.accent_text, p.accent) >= 4.5);
        }
    }
}
