//! Ventanas de información: *Acerca de* y el registro de mensajes (F2).

use std::time::{Duration, Instant};

use egui::RichText;

use super::App;

/// Mensajes que guarda el registro (F2); los más viejos se van descartando.
pub(super) const MAX_LOG: usize = 500;

const REPO: &str = env!("CARGO_PKG_REPOSITORY");

/// "hace 5 s", "hace 3 min", "hace 1 h 20 min".
fn ago(t: Instant) -> String {
    let s = t.elapsed().as_secs();
    match s {
        0..=59 => format!("hace {} s", s),
        60..=3599 => format!("hace {} min", s / 60),
        _ => format!("hace {} h {} min", s / 3600, s % 3600 / 60),
    }
}

impl App {
    /// Registro de mensajes de la sesión (F2), como el *Message log* de ArrowVortex.
    pub(super) fn log_window(&mut self, ctx: &egui::Context) {
        if !self.show_log {
            return;
        }
        let mut open = true;
        let mut clear = false;
        let pin = self.is_pinned("Registro de mensajes");
        let win = egui::Window::new("Registro de mensajes").movable(!pin).open(&mut open).default_size([620.0, 340.0]).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("{} mensajes de esta sesión", self.log.len()));
                if ui.add_enabled(!self.log.is_empty(), egui::Button::new("Copiar todo")).clicked() {
                    let text: Vec<&str> = self.log.iter().map(|(_, m)| m.as_str()).collect();
                    ctx.copy_text(text.join("\n"));
                }
                if ui.add_enabled(!self.log.is_empty(), egui::Button::new("Limpiar")).clicked() {
                    clear = true;
                }
            });
            ui.separator();
            egui::ScrollArea::both().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                if self.log.is_empty() {
                    ui.weak("(sin mensajes)");
                }
                for (t, m) in &self.log {
                    ui.horizontal(|ui| {
                        ui.add_sized([96.0, 16.0], egui::Label::new(RichText::new(ago(*t)).weak()));
                        ui.label(m);
                    });
                }
            });
        });
        let pin = super::window_pin(ctx, win.as_ref().map(|r| &r.response), "Registro de mensajes", pin);
        self.set_pinned("Registro de mensajes", pin);
        if clear {
            self.log.clear();
        }
        self.show_log = open;
        // Para que "hace N s" avance mientras la ventana está abierta.
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    /// *Ayuda → Acerca de Step Charter*: versión, créditos, licencia y carpeta de datos.
    pub(super) fn about_window(&mut self, ctx: &egui::Context) {
        if !self.show_about {
            return;
        }
        if self.about_icon.is_none() {
            self.about_icon = image::load_from_memory(include_bytes!("../../assets/icon.png")).ok().map(|img| {
                let img = img.to_rgba8();
                let size = [img.width() as usize, img.height() as usize];
                ctx.load_texture("about_icon", egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), egui::TextureOptions::LINEAR)
            });
        }
        let icon = self.about_icon.clone();
        let mut open = true;
        let mut check = false;
        let pin = self.is_pinned("Acerca de Step Charter");
        let win = egui::Window::new("Acerca de Step Charter").movable(!pin).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.set_max_width(480.0);
            ui.horizontal(|ui| {
                if let Some(tex) = &icon {
                    ui.add(egui::Image::new((tex.id(), egui::vec2(64.0, 64.0))));
                }
                ui.vertical(|ui| {
                    ui.heading(crate::APP_NAME);
                    ui.horizontal(|ui| {
                        ui.label(format!("Versión {}", env!("CARGO_PKG_VERSION")));
                        if ui.small_button("Buscar actualizaciones").clicked() {
                            check = true;
                        }
                    });
                    ui.label("Editor de charts para Pump It Up, escrito en Rust.");
                });
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.label("Basado en ");
                ui.hyperlink_to("ArrowVortex", "https://github.com/uvcat7/ArrowVortex");
                ui.label(
                    ": de ArrowVortex vienen la idea, la interfaz, los atajos, el comportamiento del editor, \
                     las texturas del noteskin pump y de los diamantes del snap, y el ícono (recoloreado). \
                     El mérito del diseño original es de sus autores.",
                );
            });
            ui.add_space(4.0);
            ui.label("Los noteskins de XSanity, StepF2, StepMania y demás simuladores pertenecen a sus autores y no se distribuyen con Step Charter.");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Licencia:");
                ui.hyperlink_to("GNU GPL v3.0 o posterior", format!("{}/blob/main/LICENSE", REPO));
            });
            ui.horizontal(|ui| {
                ui.label("Código, versiones y novedades:");
                ui.hyperlink_to(REPO.trim_start_matches("https://"), REPO);
            });
            if let Some(dir) = eframe::storage_dir(crate::APP_NAME) {
                ui.separator();
                ui.label("Carpeta de datos (ajustes, noteskins importados, copias automáticas y registro de errores):");
                ui.horizontal(|ui| {
                    ui.monospace(dir.display().to_string());
                    if ui.button("Abrir").clicked() {
                        super::open_folder(&dir);
                    }
                });
            }
        });
        let pin = super::window_pin(ctx, win.as_ref().map(|r| &r.response), "Acerca de Step Charter", pin);
        self.set_pinned("Acerca de Step Charter", pin);
        self.show_about = open;
        if check {
            self.show_update = true;
            self.start_update_check(true);
        }
    }
}
