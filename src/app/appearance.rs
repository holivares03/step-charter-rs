//! Apariencia de la interfaz: tamaño de la interfaz (*Vista → Tamaño de la interfaz*).
//!
//! egui dibuja todo con sus tamaños de fábrica (el texto normal mide 12,5 px), que en pantallas
//! grandes se ve chico. El tamaño de la interfaz multiplica los estilos de texto de egui y, con
//! ellos, los controles que van con el texto (alto de los botones, casillas, márgenes de los
//! menús…), así la interfaz crece pareja. El notefield y el minimapa no cambian: tienen su
//! propia escala (el tamaño de las notas).

/// Tamaño de la interfaz mínimo y máximo (1 = el de egui).
pub const UI_SCALE_MIN: f32 = 1.0;
pub const UI_SCALE_MAX: f32 = 1.5;
/// Opciones del menú.
pub const UI_SCALE_PRESETS: [f32; 6] = [1.0, 1.1, 1.2, 1.3, 1.4, 1.5];

/// Ajusta un tamaño de la interfaz guardado o pedido a uno válido (entre 100 % y 150 %, en
/// porcentajes enteros).
pub fn clamp_ui_scale(scale: f32) -> f32 {
    if !scale.is_finite() {
        return 1.0;
    }
    ((scale * 100.0).round() / 100.0).clamp(UI_SCALE_MIN, UI_SCALE_MAX)
}

/// "125 %".
pub fn ui_scale_label(scale: f32) -> String {
    format!("{:.0} %", scale * 100.0)
}

/// Estilos de texto de egui multiplicados por `scale`.
fn text_styles(scale: f32) -> std::collections::BTreeMap<egui::TextStyle, egui::FontId> {
    egui::style::default_text_styles()
        .into_iter()
        .map(|(style, font)| (style, egui::FontId::new(font.size * scale, font.family)))
        .collect()
}

/// Medidas de egui que van con el texto, multiplicadas por `scale`. Se parte siempre de las de
/// fábrica, así cambiar el tamaño varias veces no acumula redondeos.
fn spacing(scale: f32) -> egui::style::Spacing {
    let d = egui::style::Spacing::default();
    let margin = |m: egui::Margin| {
        let f = |v: i8| ((v as f32) * scale).round().clamp(0.0, i8::MAX as f32) as i8;
        egui::Margin { left: f(m.left), right: f(m.right), top: f(m.top), bottom: f(m.bottom) }
    };
    egui::style::Spacing {
        item_spacing: d.item_spacing * scale,
        window_margin: margin(d.window_margin),
        menu_margin: margin(d.menu_margin),
        button_padding: d.button_padding * scale,
        indent: d.indent * scale,
        interact_size: d.interact_size * scale,
        slider_width: d.slider_width * scale,
        slider_rail_height: d.slider_rail_height * scale,
        combo_width: d.combo_width * scale,
        text_edit_width: d.text_edit_width * scale,
        icon_width: d.icon_width * scale,
        icon_width_inner: d.icon_width_inner * scale,
        icon_spacing: d.icon_spacing * scale,
        tooltip_width: d.tooltip_width * scale,
        menu_width: d.menu_width * scale,
        menu_spacing: d.menu_spacing * scale,
        combo_height: d.combo_height * scale,
        ..d
    }
}

/// Aplica el tamaño de la interfaz (no toca los colores). Va a los estilos claro y
/// oscuro de egui, así no se pierde si egui cambia de uno a otro.
pub fn apply_ui_scale(ctx: &egui::Context, scale: f32) {
    let scale = clamp_ui_scale(scale);
    ctx.all_styles_mut(|s| {
        s.text_styles = text_styles(scale);
        s.spacing = spacing(scale);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_y_pasos() {
        assert_eq!(clamp_ui_scale(1.0), 1.0);
        assert_eq!(clamp_ui_scale(0.5), UI_SCALE_MIN);
        assert_eq!(clamp_ui_scale(9.0), UI_SCALE_MAX);
        assert_eq!(clamp_ui_scale(f32::NAN), 1.0);
        // Porcentajes enteros.
        assert!((clamp_ui_scale(1.334) - 1.33).abs() < 1e-6);
        assert!((clamp_ui_scale(1.126) - 1.13).abs() < 1e-6);
        for p in UI_SCALE_PRESETS {
            assert_eq!(clamp_ui_scale(p), p);
        }
        assert_eq!(ui_scale_label(1.25), "125 %");
    }

    #[test]
    fn escala_desde_los_valores_de_fabrica() {
        // Al 100 % queda exactamente como egui.
        assert_eq!(text_styles(1.0), egui::style::default_text_styles());
        let d = egui::style::Spacing::default();
        let s1 = spacing(1.0);
        assert_eq!(s1.interact_size, d.interact_size);
        assert_eq!(s1.window_margin, d.window_margin);
        // Al 150 % el texto normal mide 18,75 px y los controles crecen con él.
        let body = text_styles(1.5)[&egui::TextStyle::Body].size;
        assert_eq!(body, 18.75);
        let s = spacing(1.5);
        assert_eq!(s.interact_size, d.interact_size * 1.5);
        assert_eq!(s.icon_width, d.icon_width * 1.5);
        assert_eq!(s.menu_margin.left, 9);
        // Lo que no va con el texto (la barra de desplazamiento) no cambia.
        assert_eq!(s.scroll.bar_width, d.scroll.bar_width);
    }
}
