//! Ventanas de información: *Acerca de* y el registro de mensajes (F2).

use std::time::{Duration, Instant};

use egui::RichText;

use super::{window_pin, App};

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
        let win = super::pinned_window(ctx, "Registro de mensajes", pin).open(&mut open).default_size([620.0, 340.0]).show(ctx, |ui| {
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
        let win = super::pinned_window(ctx, "Acerca de Step Charter", pin).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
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

    pub(super) fn shortcuts_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_shortcuts;
        let pin = self.is_pinned("Atajos de teclado");
        // Las descripciones largas se parten en varias líneas y la lista se recorre con la rueda:
        // entera no cabe en la pantalla, menos con la interfaz agrandada.
        let desc_w = 440.0 * self.view.ui_scale;
        let max_h = super::window_body_max_height(ctx);
        let win = super::fit_to_screen(super::pinned_window(ctx, "Atajos de teclado", pin), ctx).open(&mut open).resizable(false).show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
                egui::Grid::new("keys").num_columns(2).striped(true).show(ui, |ui| {
                    for (k, d) in [
                        ("Ctrl+O / Ctrl+S / Ctrl+Shift+S", "Abrir / Guardar / Guardar como"),
                        ("Espacio", "Reproducir / pausa"),
                        ("L", "Repetir en bucle la selección (sin selección, el compás del cursor); otra vez L lo quita"),
                        ("B (mantener) / Alt+B", "Visual sync (vista por tiempo): mover con el mouse la línea del ancla hasta el golpe; B no corre lo demás, Alt+B sí"),
                        ("Ctrl+Alt+Q…P / Ctrl+Alt+L", "Editor de tempo en la fila del ancla: Q BPM, W stop, E delay, R warp, T compás, Y ticks, U combo, I speed, O scroll, P fake, L label"),
                        ("↑ ↓ / rueda del mouse", "Mover el cursor según el snap"),
                        ("← →", "Cambiar snap (sin snap, 1/4 … 1/16, 1/20, 1/24 … 1/192 y el personalizado de Vista → Snap)"),
                        ("Re Pág / Av Pág", "Compás anterior / siguiente"),
                        ("Shift+Re Pág / Shift+Av Pág", "Beat anterior / siguiente"),
                        ("Inicio / Fin", "Inicio / final del chart"),
                        ("Ctrl+↑ / Ctrl+↓", "Inicio / final del stream (notas a la misma distancia)"),
                        ("F5 / F6", "Chart anterior / siguiente"),
                        ("+ / − , Ctrl+rueda", "Zoom"),
                        ("Ctrl + / Ctrl −, Ctrl+Alt+rueda", "Tamaño de las notas"),
                        ("1..9, 0", "Poner/quitar nota en la columna (mantener + mover el cursor = hold, hacia abajo o hacia arriba; con la música sonando, al instante)"),
                        ("Shift+1..0", "Igual, pero mantener + mover crea un roll"),
                        ("Alt+1..0", "Poner/quitar mina"),
                        ("Shift+J", "Avanzar el cursor un snap al poner una nota (activar / desactivar)"),
                        ("/", "Co-op: jugador de las notas nuevas o, con selección, pasarla al siguiente"),
                        ("Ctrl+Z / Ctrl+Y", "Deshacer / rehacer"),
                        ("Tab", "Empezar / cerrar una región en el cursor"),
                        ("Arrastrar con el mouse", "Selección rectangular (notas y cajas de tempo); con Shift suma cajas"),
                        ("Click del medio (rueda)", "Llevar el cursor ahí"),
                        ("Click", "Quitar la selección (no mueve el cursor)"),
                        ("Shift+click", "Seleccionar desde el cursor hasta ahí"),
                        ("Click en una caja de tempo", "Seleccionarla y editarla (valor, beat, borrar)"),
                        ("Shift+click en una caja", "Sumarla o quitarla de la selección"),
                        ("Ctrl+A / Esc", "Seleccionar todo / quitar selección"),
                        ("Ctrl+Shift+A", "Seleccionar todo, también los cambios de tempo"),
                        ("Shift+Inicio / Shift+Fin", "Seleccionar antes / después del cursor"),
                        ("Ctrl+Inicio / Ctrl+Fin", "Ir al inicio / final de la selección"),
                        ("Ctrl+C / Ctrl+X / Ctrl+V", "Copiar / cortar / pegar en el cursor (notas y cajas de tempo)"),
                        ("Ctrl+Shift+V", "Pegar sin borrar lo que ya hay en la región (Insert Paste)"),
                        ("Supr", "Borrar la selección (notas y cajas de tempo)"),
                        ("Y / T / G", "Espejo horizontal / vertical / completo"),
                        ("Ctrl+R", "Recuantizar: las notas seleccionadas fuera del snap van a la línea más cercana, sin desfasarlas"),
                        ("º (tecla bajo Esc)", "Holds ↔ rolls en la selección"),
                        ("Shift+T (o Shift+S)", "Editor de tempo y sincronía"),
                        ("Ctrl+B", "Cambio de BPM límite (en el cursor o encerrando la selección)"),
                        ("Shift+P / Shift+C", "Propiedades de la canción / del chart"),
                        ("Shift+N / Ctrl+Supr", "Nuevo chart / borrar chart"),
                        ("F3 / F4", "Tick de beat / tick de notas"),
                        ("Shift+↑ / Shift+↓", "Volumen (quita el silencio)"),
                        ("M", "Silenciar la música (los ticks siguen sonando)"),
                        ("Shift+← / Shift+→", "Velocidad de reproducción"),
                        ("Shift+V", "Vista por tiempo / por filas"),
                        ("Shift+G", "Vista de juego: #SCROLLS y #SPEEDS como en XSanity"),
                        ("Shift+R", "Reverse scroll"),
                        ("Click / arrastrar en el minimapa", "Ir a esa parte del chart (rueda: de compás en compás)"),
                        ("Ctrl+rueda en el minimapa", "Zoom del minimapa"),
                        ("Shift+M", "Mostrar / ocultar el minimapa"),
                        ("F1", "Esta ventana"),
                        ("F2", "Registro de mensajes de la sesión"),
                    ] {
                        ui.monospace(k);
                        ui.scope(|ui| {
                            ui.set_max_width(desc_w);
                            ui.add(egui::Label::new(d).wrap());
                        });
                        ui.end_row();
                    }
                });
            });
        });
        let pin = window_pin(ctx, win.as_ref().map(|r| &r.response), "Atajos de teclado", pin);
        self.set_pinned("Atajos de teclado", pin);
        self.show_shortcuts = open;
    }
}
