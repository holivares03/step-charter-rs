//! *Vista → Ajustes del waveform*: la ventana de ajustes (como *Waveform settings* de
//! ArrowVortex) y el waveform filtrado, que se calcula en segundo plano: filtrar la canción
//! entera tarda un momento.

use std::sync::Arc;
use std::time::Duration;

use super::{pinned_window, window_pin, App, Loaded};
use crate::waveform::{self, FilterKind, Preset, WaveLuminance, WaveShape, Waveform};

impl App {
    /// El waveform filtrado que se dibuja, si el filtro está activado. Mientras se calcula el de
    /// unos ajustes nuevos, sigue el anterior.
    pub(super) fn filtered_waveform(&self) -> Option<&Waveform> {
        self.filtered.as_ref().filter(|_| self.view.waveform.filter_on).map(|(_, w)| w.as_ref())
    }

    /// Pide el waveform filtrado si cambiaron el filtro o el audio. Uno a la vez: si al terminar
    /// los ajustes ya cambiaron (se movió la intensidad), se pide el siguiente.
    pub(super) fn update_filter(&mut self) {
        let s = self.view.waveform;
        let Some(music) = self.music.clone().filter(|_| s.filter_on) else {
            // Sin filtro, fuera el audio filtrado (ocupa lo mismo que el original).
            self.filtered = None;
            return;
        };
        let want = (s.filter_kind, s.filter_strength);
        if self.filtered.as_ref().is_some_and(|(k, _)| *k == want) || self.filter_job.is_some_and(|(gen, _)| gen == self.load_gen) {
            return;
        }
        let gen = self.load_gen;
        self.filter_job = Some((gen, want));
        let (tx, ctx) = (self.tx.clone(), self.egui_ctx.clone());
        std::thread::spawn(move || {
            let audio = waveform::filter_audio(&music, want.0, want.1);
            let wf = Waveform::build(Arc::new(audio));
            let _ = tx.send(Loaded::Filtered(gen, want, Arc::new(wf)));
            ctx.request_repaint();
        });
    }

    /// Ventana *Ajustes del waveform*. Los cambios se ven al momento y se guardan con la vista.
    pub(super) fn waveform_window(&mut self, ctx: &egui::Context) {
        if !self.show_waveform_settings {
            return;
        }
        let mut open = true;
        let title = "Ajustes del waveform";
        let pin = self.is_pinned(title);
        let text_w = 330.0 * self.view.ui_scale;
        let filtering = self.view.waveform.filter_on && self.music.is_some() && self.filtered.as_ref().is_none_or(|(k, _)| *k != (self.view.waveform.filter_kind, self.view.waveform.filter_strength));
        let win = pinned_window(ctx, title, pin).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.set_max_width(text_w);
            let s = &mut self.view.waveform;
            if !self.view.show_waveform {
                ui.horizontal(|ui| {
                    ui.weak("El waveform está oculto.");
                    if ui.small_button("Mostrarlo").clicked() {
                        self.view.show_waveform = true;
                    }
                });
                ui.separator();
            }
            ui.horizontal(|ui| {
                ui.label("Preset");
                let current = s.preset();
                for p in Preset::ALL {
                    let tip = match p {
                        Preset::StepCharter => "El de Step Charter: verde sobre negro semitransparente (se ve el fondo de la canción)",
                        Preset::Vortex => "El de ArrowVortex: verde sobre negro",
                        Preset::DDReam => "El otro de ArrowVortex: amarillo sobre verde, con signo y sin suavizado",
                    };
                    if ui.selectable_label(current == Some(p), p.name()).on_hover_text(tip).clicked() {
                        s.apply_preset(p);
                    }
                }
            });
            ui.add_space(4.0);
            egui::Grid::new("waveform_settings").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Fondo");
                ui.color_edit_button_srgba_unmultiplied(&mut s.bg).on_hover_text("El de las columnas del notefield (con transparencia, deja ver el fondo de la canción)");
                ui.end_row();
                ui.label("Onda");
                ui.color_edit_button_srgba_unmultiplied(&mut s.wave);
                ui.end_row();
                ui.label("Filtro");
                ui.color_edit_button_srgba_unmultiplied(&mut s.filter_color).on_hover_text("El del waveform filtrado cuando va encima del original");
                ui.end_row();
                ui.label("Luminancia");
                ui.horizontal(|ui| {
                    ui.radio_value(&mut s.luminance, WaveLuminance::Uniform, "Uniforme");
                    ui.radio_value(&mut s.luminance, WaveLuminance::Amplitude, "Según la amplitud").on_hover_text("Los picos más fuertes, más brillantes");
                });
                ui.end_row();
                ui.label("Forma");
                ui.horizontal(|ui| {
                    ui.radio_value(&mut s.shape, WaveShape::Rectified, "Rectificada").on_hover_text("El canal izquierdo hacia la izquierda y el derecho hacia la derecha, cada uno con su pico más alto");
                    ui.radio_value(&mut s.shape, WaveShape::Signed, "Con signo").on_hover_text("La parte negativa de la onda hacia la izquierda y la positiva hacia la derecha (de los dos canales juntos)");
                });
                ui.end_row();
                ui.label("Suavizado");
                ui.horizontal(|ui| {
                    for (v, name) in [(0u8, "No"), (1, "2×"), (2, "3×"), (3, "4×")] {
                        ui.radio_value(&mut s.smoothing, v, name);
                    }
                })
                .response
                .on_hover_text("Bordes más suaves: cada fila del waveform promedia varias muestras");
                ui.end_row();
            });

            ui.separator();
            ui.checkbox(&mut s.filter_on, "Filtro de frecuencias")
                .on_hover_text("Muestra sólo una parte del sonido: los agudos (pasa altos), que marcan bien el ataque de cada golpe, o los graves (pasa bajos), el bombo y el bajo. Sirve para sincronizar.");
            ui.add_enabled_ui(s.filter_on, |ui| {
                egui::Grid::new("waveform_filter").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Tipo");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut s.filter_kind, FilterKind::HighPass, "Pasa altos").on_hover_text("Deja los agudos: platillos, hi-hats, el ataque de los golpes");
                        ui.radio_value(&mut s.filter_kind, FilterKind::LowPass, "Pasa bajos").on_hover_text("Deja los graves: bombo y bajo");
                    });
                    ui.end_row();
                    ui.label("Intensidad");
                    ui.horizontal(|ui| {
                        ui.add(egui::Slider::new(&mut s.filter_strength, 0.0..=1.0).show_value(false));
                        let hz = waveform::cutoff_hz(s.filter_kind, s.filter_strength);
                        let what = if s.filter_kind == FilterKind::HighPass { "desde" } else { "hasta" };
                        ui.label(format!("{} {}", what, fmt_hz(hz))).on_hover_text("Frecuencia de corte: el filtro deja pasar las frecuencias desde ahí hacia arriba (pasa altos) o hacia abajo (pasa bajos)");
                    });
                    ui.end_row();
                });
                ui.checkbox(&mut s.filter_overlay, "Encima del waveform original").on_hover_text("Con el color del filtro; si no, se ve sólo el filtrado (con el color de la onda)");
                if filtering {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak("Filtrando…");
                    });
                }
            });
        });
        if filtering {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let pin = window_pin(ctx, win.as_ref().map(|r| &r.response), title, pin);
        self.set_pinned(title, pin);
        self.show_waveform_settings = open;
    }
}

/// "2 000 Hz", "20 kHz", "69 Hz".
fn fmt_hz(hz: f64) -> String {
    if hz >= 10_000.0 {
        format!("{:.0} kHz", hz / 1000.0)
    } else if hz >= 1000.0 {
        format!("{:.1} kHz", hz / 1000.0).replace('.', ",")
    } else {
        format!("{:.0} Hz", hz)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frecuencias() {
        assert_eq!(fmt_hz(2000.0), "2,0 kHz");
        assert_eq!(fmt_hz(20000.0), "20 kHz");
        assert_eq!(fmt_hz(69.0), "69 Hz");
    }
}
