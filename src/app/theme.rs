//! Tema de la interfaz (*Vista → Tema*): oscuro (el de siempre), claro, el de Windows, seis
//! temas con nombre (cuatro oscuros y dos claros) o uno personalizado con el color de fondo y el
//! de acento.
//!
//! El tema cambia los `Visuals` de egui (fondos, texto, botones, selección) y la [`Palette`], que
//! junta los colores con significado que egui no tiene (errores, avisos, *sin guardar*, el color
//! de cada tipo de chart…) en una versión para fondo oscuro y otra para fondo claro. El notefield
//! y el minimapa no cambian: son oscuros con cualquier tema, como en el juego.

use egui::{Color32, Theme, ThemePreference, Visuals};

use super::{pinned_window, window_pin, App};
use crate::notefield::{UiTheme, THEME_DEFAULT_ACCENT, THEME_DEFAULT_BG};

/// Colores con significado de la interfaz, legibles sobre el fondo del tema.
pub struct Palette {
    /// Errores y botones que borran.
    pub error: Color32,
    /// Avisos, *sin guardar*, el silencio y el pin de una ventana fijada.
    pub warning: Color32,
    /// Todo bien: sin choques entre jugadores, noteskin importado, actualización instalada.
    pub ok: Color32,
    /// La selección en la barra de estado.
    pub info: Color32,
    /// En la vista de juego, el speed o el scroll cuando no es 1x.
    pub changed: Color32,
    /// Archivos de la canción que no están en la carpeta.
    pub missing: Color32,
    /// El pin de una ventana sin fijar.
    pub subtle: Color32,
    /// Tipos de chart: single, double, half-double, co-op o routine, y los demás.
    pub single: Color32,
    pub double: Color32,
    pub half_double: Color32,
    pub multi: Color32,
    pub other_style: Color32,
}

/// Para fondo oscuro: los colores de siempre.
pub const DARK: Palette = Palette {
    error: Color32::from_rgb(240, 110, 90),
    warning: Color32::from_rgb(240, 180, 80),
    ok: Color32::from_rgb(120, 210, 120),
    info: Color32::from_rgb(130, 190, 255),
    changed: Color32::from_rgb(110, 220, 240),
    missing: Color32::from_rgb(240, 150, 90),
    subtle: Color32::from_gray(110),
    single: Color32::from_rgb(240, 110, 80),
    double: Color32::from_rgb(90, 200, 110),
    half_double: Color32::from_rgb(200, 130, 230),
    multi: Color32::from_rgb(240, 190, 60),
    other_style: Color32::from_gray(170),
};

/// Para fondo claro: los mismos tonos, más oscuros para que se lean sobre blanco.
pub const LIGHT: Palette = Palette {
    error: Color32::from_rgb(200, 40, 30),
    warning: Color32::from_rgb(170, 95, 0),
    ok: Color32::from_rgb(20, 125, 40),
    info: Color32::from_rgb(10, 90, 190),
    changed: Color32::from_rgb(0, 115, 145),
    missing: Color32::from_rgb(185, 75, 10),
    subtle: Color32::from_gray(150),
    single: Color32::from_rgb(200, 60, 30),
    double: Color32::from_rgb(20, 130, 50),
    half_double: Color32::from_rgb(140, 60, 180),
    multi: Color32::from_rgb(155, 105, 0),
    other_style: Color32::from_gray(100),
};

/// La paleta que va con estos `Visuals` (los de la ventana o el panel donde se dibuja).
pub fn palette(visuals: &Visuals) -> &'static Palette {
    if visuals.dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

/// Nombre del tema en el menú.
pub fn theme_label(theme: UiTheme) -> &'static str {
    match theme {
        UiTheme::Dark => "Oscuro",
        UiTheme::Light => "Claro",
        UiTheme::System => "El de Windows",
        UiTheme::Custom => "Personalizado",
        UiTheme::Slate => "Pizarra Ejecutiva",
        UiTheme::Forest => "Bosque Nocturno",
        UiTheme::Amber => "Grafito y Ámbar",
        UiTheme::Indigo => "Índigo Profundo",
        UiTheme::Paper => "Papel Tinta",
        UiTheme::Sand => "Arena Suave",
    }
}

/// Los temas con nombre, en el orden del menú: primero los oscuros.
pub const PRESETS: [UiTheme; 6] = [UiTheme::Slate, UiTheme::Forest, UiTheme::Amber, UiTheme::Indigo, UiTheme::Paper, UiTheme::Sand];

/// Para qué es cada tema con nombre (tooltip del menú).
pub fn preset_hint(theme: UiTheme) -> &'static str {
    match theme {
        UiTheme::Slate => "Profesional: azul cobalto sobre gris pizarra",
        UiTheme::Forest => "Calma y flujo: verde menta sobre verde casi negro",
        UiTheme::Amber => "Energía cálida: ámbar sobre grafito",
        UiTheme::Indigo => "Creativo y moderno: violeta sobre índigo oscuro",
        UiTheme::Paper => "Minimalista clásico: azul real sobre papel gris azulado",
        UiTheme::Sand => "Cálido: ocre sobre arena, color piel",
        _ => "",
    }
}

/// Colores de un tema con nombre.
#[derive(Clone, Copy, Debug)]
pub struct ThemeColors {
    /// Fondo de los paneles, la barra de menús y la de estado (el 60 % de la pantalla).
    pub bg: Color32,
    /// Ventanas, menús y tooltips (30 %).
    pub surface: Color32,
    /// Acento (10 %): selección, enlaces, botón apretado.
    pub accent: Color32,
    /// Texto principal.
    pub text: Color32,
}

/// Muestra del fondo, la superficie y el acento de un tema, en tres cuadritos.
pub fn swatches(ui: &mut egui::Ui, c: &ThemeColors) {
    let s = (ui.spacing().interact_size.y * 0.6).round();
    let border = ui.visuals().widgets.noninteractive.bg_stroke.color;
    ui.add_space(4.0);
    ui.spacing_mut().item_spacing.x = 2.0;
    for col in [c.bg, c.surface, c.accent] {
        let (r, _) = ui.allocate_exact_size(egui::vec2(s, s), egui::Sense::hover());
        ui.painter().rect(r, 2.0, col, egui::Stroke::new(1.0f32, border), egui::StrokeKind::Inside);
    }
}

/// Los colores de un tema con nombre (`None` para los demás).
pub fn preset_colors(theme: UiTheme) -> Option<ThemeColors> {
    const fn hex(v: u32) -> Color32 {
        Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }
    // El texto sobre el acento de cada tema (blanco, o casi negro en Bosque y Grafito) no se usa:
    // egui pinta el texto destacado (`strong`) con el color del botón apretado, así que ese color
    // tiene que leerse sobre el fondo, y el botón apretado lleva el texto principal.
    let c = |bg, surface, accent, text| Some(ThemeColors { bg: hex(bg), surface: hex(surface), accent: hex(accent), text: hex(text) });
    match theme {
        UiTheme::Slate => c(0x121417, 0x1C2026, 0x3B82F6, 0xF3F4F6),
        UiTheme::Forest => c(0x0F1714, 0x182420, 0x10B981, 0xECFDF5),
        UiTheme::Amber => c(0x161618, 0x222226, 0xF59E0B, 0xF4F4F5),
        UiTheme::Indigo => c(0x13111C, 0x1E1B2E, 0xA855F7, 0xF5F3FF),
        UiTheme::Paper => c(0xE6EAF0, 0xF0F3F7, 0x2563EB, 0x0F172A),
        UiTheme::Sand => c(0xEEDCC6, 0xF7ECDF, 0xD97706, 0x292524),
        _ => None,
    }
}

/// Lo que define el tema aplicado a egui: se vuelve a aplicar cuando cambia.
pub type ThemeKey = (UiTheme, [u8; 3], [u8; 3]);

/// Aplica el tema a egui. Con *El de Windows*, egui sigue solo los cambios de Windows.
pub fn apply_theme(ctx: &egui::Context, (theme, bg, accent): ThemeKey) {
    ctx.set_visuals_of(Theme::Dark, Visuals::dark());
    ctx.set_visuals_of(Theme::Light, Visuals::light());
    let pref = match theme {
        UiTheme::Dark => ThemePreference::Dark,
        UiTheme::Light => ThemePreference::Light,
        UiTheme::System => ThemePreference::System,
        _ => {
            let v = match preset_colors(theme) {
                Some(c) => preset_visuals(&c),
                None => custom_visuals(rgb(bg), rgb(accent)),
            };
            let t = if v.dark_mode { Theme::Dark } else { Theme::Light };
            ctx.set_visuals_of(t, v);
            t.into()
        }
    };
    ctx.set_theme(pref);
}

/// Los `Visuals` de un tema con nombre. Los paneles van con el fondo y las ventanas y los menús
/// con la superficie; los botones, las líneas y las filas alternas se alejan de la superficie
/// hacia el color del texto. Las etiquetas usan el texto principal un poco atenuado (los botones
/// y lo que está bajo el mouse, entero). El botón apretado y la selección van con tonos del
/// acento mezclado con la superficie, para que el texto (y el color de cada tipo de chart) se siga
/// leyendo encima.
pub fn preset_visuals(c: &ThemeColors) -> Visuals {
    let dark = is_dark(c.bg);
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    let on = |t: f32| mix(c.surface, c.text, t);
    let line = on(if dark { 0.16 } else { 0.18 });

    v.panel_fill = c.bg;
    v.window_fill = c.surface;
    v.faint_bg_color = on(0.035);
    v.extreme_bg_color = if dark { mix(c.bg, Color32::BLACK, 0.4) } else { on(0.045) };
    v.code_bg_color = on(0.12);
    v.window_stroke.color = line;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = c.surface;
    w.noninteractive.weak_bg_fill = c.surface;
    w.noninteractive.bg_stroke.color = line;
    w.noninteractive.fg_stroke.color = mix(c.text, c.bg, 0.18);
    w.inactive.bg_fill = on(if dark { 0.10 } else { 0.07 });
    w.inactive.weak_bg_fill = w.inactive.bg_fill;
    w.inactive.fg_stroke.color = mix(c.text, c.surface, 0.08);
    w.hovered.bg_fill = on(if dark { 0.16 } else { 0.12 });
    w.hovered.weak_bg_fill = w.hovered.bg_fill;
    w.hovered.bg_stroke.color = mix(c.accent, c.surface, 0.25);
    w.hovered.fg_stroke.color = c.text;
    // Este color es también el del texto destacado (`strong_text_color`): el texto principal.
    w.active.bg_fill = mix(c.accent, c.surface, 0.45);
    w.active.weak_bg_fill = w.active.bg_fill;
    w.active.bg_stroke.color = c.accent;
    w.active.fg_stroke.color = c.text;
    w.open.bg_fill = on(0.07);
    w.open.weak_bg_fill = w.open.bg_fill;
    w.open.bg_stroke.color = line;
    w.open.fg_stroke.color = c.text;

    if dark {
        v.selection.bg_fill = mix(c.accent, c.bg, 0.6);
        v.selection.stroke.color = mix(c.accent, c.text, 0.6);
    } else {
        v.selection.bg_fill = mix(c.accent, c.surface, 0.8);
        v.selection.stroke.color = mix(c.accent, c.text, 0.5);
    }
    v.hyperlink_color = with_contrast(c.accent, c.bg, c.text, 3.5);
    v.text_cursor.stroke.color = c.accent;
    v
}

/// Los `Visuals` del tema personalizado. Un fondo oscuro parte de los de egui oscuros y uno
/// claro de los claros; el texto, los botones y las líneas se alejan del fondo hacia el blanco
/// (o el negro) lo mismo que en esos, así se leen igual con cualquier fondo. El acento es el
/// color de la selección, de los enlaces, del cursor de texto y del borde de los botones bajo el
/// mouse.
pub fn custom_visuals(bg: Color32, accent: Color32) -> Visuals {
    let dark = is_dark(bg);
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    let ink = if dark { Color32::WHITE } else { Color32::BLACK };
    let shade = |t: f32| mix(bg, ink, t);
    // Cuánto se aleja cada cosa del fondo, medido en los temas de egui.
    let (text, button_text, line, button, hovered, active, open) = if dark {
        (0.50, 0.67, 0.15, 0.15, 0.19, 0.12, 0.08)
    } else {
        (0.68, 0.76, 0.24, 0.08, 0.12, 0.33, 0.11)
    };

    v.panel_fill = bg;
    v.window_fill = bg;
    v.faint_bg_color = shade(0.03);
    v.extreme_bg_color = if dark { mix(bg, Color32::BLACK, 0.6) } else { mix(bg, Color32::WHITE, 0.8) };
    v.code_bg_color = shade(0.15);
    v.window_stroke.color = shade(line);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = bg;
    w.noninteractive.weak_bg_fill = bg;
    w.noninteractive.bg_stroke.color = shade(line);
    w.noninteractive.fg_stroke.color = shade(text);
    w.inactive.bg_fill = shade(button);
    w.inactive.weak_bg_fill = shade(button);
    w.inactive.fg_stroke.color = shade(button_text);
    w.hovered.bg_fill = shade(hovered);
    w.hovered.weak_bg_fill = shade(hovered);
    w.hovered.bg_stroke.color = mix(accent, bg, 0.3);
    w.hovered.fg_stroke.color = shade(0.92);
    w.active.bg_fill = shade(active);
    w.active.weak_bg_fill = shade(active);
    w.active.bg_stroke.color = accent;
    w.active.fg_stroke.color = ink;
    w.open.bg_fill = shade(open);
    w.open.weak_bg_fill = shade(open);
    w.open.bg_stroke.color = shade(line);
    w.open.fg_stroke.color = shade(0.8);

    if dark {
        v.selection.bg_fill = mix(accent, Color32::BLACK, 0.45);
        v.selection.stroke.color = mix(accent, Color32::WHITE, 0.7);
        v.hyperlink_color = mix(accent, Color32::WHITE, 0.3);
    } else {
        v.selection.bg_fill = mix(accent, Color32::WHITE, 0.55);
        v.selection.stroke.color = mix(accent, Color32::BLACK, 0.55);
        v.hyperlink_color = mix(accent, Color32::BLACK, 0.3);
    }
    v.text_cursor.stroke.color = v.hyperlink_color;
    v
}

/// `color` tal cual si se lee sobre el fondo de estos `Visuals`; si no, oscurecido (en un tema
/// claro) o aclarado (en uno oscuro) lo justo para que se lea. Para los colores del notefield
/// que también salen en la interfaz (el del snap, los de los cambios de tempo), pensados para
/// fondo oscuro: con el tema oscuro no cambian.
pub fn readable(color: Color32, visuals: &Visuals) -> Color32 {
    let ink = if visuals.dark_mode { Color32::WHITE } else { Color32::BLACK };
    with_contrast(color, visuals.panel_fill, ink, 3.0)
}

/// `color` acercado a `ink` lo justo para contrastar al menos `min` con `bg`.
fn with_contrast(color: Color32, bg: Color32, ink: Color32, min: f32) -> Color32 {
    let mut c = color;
    let mut t = 0.0;
    while contrast(c, bg) < min && t < 1.0 {
        t += 0.05;
        c = mix(color, ink, t);
    }
    c
}

/// Contraste WCAG entre dos colores (de 1 a 21).
fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Si sobre este fondo el texto va claro: luminancia relativa bajo 0,18 (el gris medio a la
/// vista, donde el texto blanco y el negro contrastan parecido).
pub fn is_dark(bg: Color32) -> bool {
    luminance(bg) < 0.18
}

/// Luminancia relativa (WCAG) de un color sRGB, de 0 (negro) a 1 (blanco).
fn luminance(c: Color32) -> f32 {
    let lin = |x: u8| {
        let x = x as f32 / 255.0;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

/// Mezcla `a` con `b`: 0 = `a`, 1 = `b`.
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

impl App {
    /// Ventana *Colores del tema*: el fondo y el acento del tema personalizado. Los cambios se
    /// ven al momento y se guardan con los demás ajustes.
    pub(super) fn theme_window(&mut self, ctx: &egui::Context) {
        if !self.show_theme_colors {
            return;
        }
        let mut open = true;
        let title = "Colores del tema";
        let pin = self.is_pinned(title);
        let text_w = 300.0 * self.view.ui_scale;
        let win = pinned_window(ctx, title, pin).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.set_max_width(text_w);
            if self.view.theme != UiTheme::Custom {
                ui.label(format!("Ahora usas el tema «{}». Estos colores son los del tema personalizado.", theme_label(self.view.theme)));
                if ui.button("Usar el tema personalizado").clicked() {
                    self.view.theme = UiTheme::Custom;
                }
                ui.separator();
            }
            egui::Grid::new("theme_colors").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Fondo");
                egui::color_picker::color_edit_button_srgb(ui, &mut self.view.theme_bg).on_hover_text("El de los paneles, los menús y las ventanas");
                ui.end_row();
                ui.label("Acento");
                egui::color_picker::color_edit_button_srgb(ui, &mut self.view.theme_accent)
                    .on_hover_text("La selección, los enlaces, el cursor de texto y el borde de los botones bajo el mouse");
                ui.end_row();
            });
            ui.add_space(4.0);
            ui.weak("El texto, los botones y las líneas se calculan del fondo: con un fondo oscuro el texto va claro, y con uno claro, oscuro.");
            ui.add_space(4.0);
            let factory = self.view.theme_bg == THEME_DEFAULT_BG && self.view.theme_accent == THEME_DEFAULT_ACCENT;
            if ui.add_enabled(!factory, egui::Button::new("Colores de fábrica")).clicked() {
                self.view.theme_bg = THEME_DEFAULT_BG;
                self.view.theme_accent = THEME_DEFAULT_ACCENT;
            }
        });
        let pin = window_pin(ctx, win.as_ref().map(|r| &r.response), title, pin);
        self.set_pinned(title, pin);
        self.show_theme_colors = open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colors(p: &Palette) -> [(&'static str, Color32); 11] {
        [
            ("error", p.error),
            ("warning", p.warning),
            ("ok", p.ok),
            ("info", p.info),
            ("changed", p.changed),
            ("missing", p.missing),
            ("single", p.single),
            ("double", p.double),
            ("half_double", p.half_double),
            ("multi", p.multi),
            ("other_style", p.other_style),
        ]
    }

    #[test]
    fn paletas_legibles_sobre_su_fondo() {
        for (p, bg) in [(&DARK, Visuals::dark().panel_fill), (&LIGHT, Visuals::light().panel_fill)] {
            for (name, c) in colors(p) {
                assert!(contrast(c, bg) >= 3.5, "{} sobre {:?}: contraste {:.2}", name, bg, contrast(c, bg));
            }
        }
    }

    #[test]
    fn fondo_oscuro_o_claro() {
        assert!(is_dark(Color32::from_rgb(30, 34, 42)));
        assert!(is_dark(Color32::from_gray(100)));
        assert!(!is_dark(Color32::from_gray(140)));
        assert!(!is_dark(Color32::from_rgb(250, 240, 220)));
        // Un amarillo puro es claro aunque el azul esté en 0.
        assert!(!is_dark(Color32::from_rgb(255, 220, 0)));
    }

    #[test]
    fn personalizado_legible() {
        for bg in [Color32::from_rgb(30, 34, 42), Color32::from_rgb(60, 20, 40), Color32::from_rgb(245, 240, 230), Color32::from_rgb(200, 220, 255)] {
            let v = custom_visuals(bg, Color32::from_rgb(255, 120, 40));
            assert_eq!(v.dark_mode, is_dark(bg));
            assert_eq!(v.panel_fill, bg);
            let text = v.widgets.noninteractive.fg_stroke.color;
            assert!(contrast(text, bg) >= 4.5, "texto sobre {:?}: contraste {:.2}", bg, contrast(text, bg));
            assert!(contrast(v.strong_text_color(), bg) >= 4.5, "texto destacado sobre {:?}", bg);
            let button = v.widgets.inactive;
            assert!(contrast(button.fg_stroke.color, button.bg_fill) >= 4.5, "botón sobre {:?}", bg);
            assert!(contrast(v.selection.stroke.color, v.selection.bg_fill) >= 3.0, "selección sobre {:?}", bg);
        }
    }

    #[test]
    fn colores_del_notefield_legibles() {
        let (dark, light) = (Visuals::dark(), Visuals::light());
        for q in [4, 8, 12, 16, 24, 32, 48, 64, 192] {
            let c = crate::noteskin::quant_color(q);
            // Con el tema oscuro, los de siempre.
            assert_eq!(readable(c, &dark), c, "1/{}", q);
            assert!(contrast(readable(c, &light), light.panel_fill) >= 3.0, "1/{} en el tema claro", q);
        }
    }

    #[test]
    fn temas_con_nombre_legibles() {
        for (i, t) in PRESETS.into_iter().enumerate() {
            let c = preset_colors(t).unwrap();
            let v = preset_visuals(&c);
            let name = theme_label(t);
            assert_eq!(v.dark_mode, i < 4, "{}", name);
            assert_eq!((v.panel_fill, v.window_fill), (c.bg, c.surface), "{}", name);
            let label = v.widgets.noninteractive.fg_stroke.color;
            for (fondo, bg) in [("fondo", c.bg), ("superficie", c.surface)] {
                assert!(contrast(label, bg) >= 4.5, "{}: texto sobre el {}", name, fondo);
                assert!(contrast(v.strong_text_color(), bg) >= 4.5, "{}: texto destacado sobre el {}", name, fondo);
                for (what, col) in colors(palette(&v)) {
                    assert!(contrast(col, bg) >= 3.5, "{}: {} sobre el {} ({:.2})", name, what, fondo, contrast(col, bg));
                }
            }
            let b = v.widgets.inactive;
            assert!(contrast(b.fg_stroke.color, b.bg_fill) >= 4.5, "{}: botón", name);
            let a = v.widgets.active;
            assert!(contrast(a.fg_stroke.color, a.bg_fill) >= 3.0, "{}: botón apretado", name);
            assert!(contrast(v.selection.stroke.color, v.selection.bg_fill) >= 3.0, "{}: selección", name);
            assert!(contrast(v.hyperlink_color, c.bg) >= 3.5, "{}: enlaces", name);
        }
        assert!(preset_colors(UiTheme::Dark).is_none() && preset_colors(UiTheme::Custom).is_none());
    }

    #[test]
    fn mezcla() {
        assert_eq!(mix(Color32::BLACK, Color32::WHITE, 0.0), Color32::BLACK);
        assert_eq!(mix(Color32::BLACK, Color32::WHITE, 1.0), Color32::WHITE);
        assert_eq!(mix(Color32::from_gray(100), Color32::from_gray(200), 0.5), Color32::from_gray(150));
    }
}
