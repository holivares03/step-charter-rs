//! Interfaz del actualizador (ver `crate::update`): buscar al abrir o desde *Ayuda*, avisar
//! (la ventana se abre sola una vez por versión y queda el aviso en la barra de estado),
//! descargar e instalar en segundo plano y reiniciar.

use std::sync::atomic::Ordering;
use std::time::Duration;

use egui::RichText;

use super::{App, Loaded, Pending};
use crate::update::{self, Release, Version};

/// Si al encontrar la versión `new` hay que abrir sola la ventana: sólo al buscar al abrir la
/// app (desde el menú ya está abierta) y si esa versión no se mostró antes (`seen`).
fn auto_open(seen: Option<Version>, new: Version, manual: bool) -> bool {
    !manual && seen != Some(new)
}

/// Estado del actualizador.
#[derive(Default)]
pub(super) enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading(Release),
    /// Instalada: se usa al volver a abrir la app.
    Installed(Release),
    /// Falló la búsqueda o la instalación (con la versión, si ya se sabía cuál era).
    Failed(String, Option<Release>),
}

impl App {
    /// Busca la última versión en segundo plano. `manual`: desde el menú (avisa también si
    /// no hay nada nuevo o si falla).
    pub(super) fn start_update_check(&mut self, manual: bool) {
        if matches!(self.update_state, UpdateState::Checking | UpdateState::Downloading(_)) {
            return;
        }
        // Una versión ya instalada no se vuelve a buscar.
        if let UpdateState::Installed(_) = self.update_state {
            self.show_update = manual;
            return;
        }
        self.update_state = UpdateState::Checking;
        self.update_manual = manual;
        let tx = self.tx.clone();
        let ctx = self.egui_ctx.clone();
        std::thread::spawn(move || {
            let r = update::fetch_latest();
            let _ = tx.send(Loaded::UpdateChecked(r));
            ctx.request_repaint();
        });
    }

    pub(super) fn on_update_checked(&mut self, r: Result<Release, String>) {
        let current = update::current_version();
        self.update_state = match r {
            Ok(rel) if rel.version > current => {
                self.msg(format!("Hay una versión nueva de Step Charter: {} (Ayuda → Buscar actualizaciones).", update::fmt_version(rel.version)));
                // Se abre una vez por versión: si la cierras, queda el aviso de la barra de estado.
                self.update_auto_open |= auto_open(self.update_seen, rel.version, self.update_manual);
                self.update_seen = Some(rel.version);
                UpdateState::Available(rel)
            }
            Ok(_) => {
                if self.update_manual {
                    self.msg(format!("Tienes la última versión de Step Charter ({}).", update::fmt_version(current)));
                }
                UpdateState::UpToDate
            }
            Err(e) => {
                if self.update_manual {
                    self.msg(e.clone());
                    UpdateState::Failed(e, None)
                } else {
                    // Al abrir no se molesta: sólo queda en el registro (F2).
                    self.push_log(&format!("Buscar actualizaciones: {}", e));
                    UpdateState::Idle
                }
            }
        };
    }

    /// Descarga e instala la versión disponible en segundo plano.
    fn start_install(&mut self) {
        let (UpdateState::Available(rel) | UpdateState::Failed(_, Some(rel))) = &self.update_state else { return };
        let Some(exe) = self.exe_path.clone() else {
            self.update_state = UpdateState::Failed("no se encontró el ejecutable de Step Charter".into(), Some(rel.clone()));
            return;
        };
        let rel = rel.clone();
        self.update_progress.store(0, Ordering::Relaxed);
        self.update_state = UpdateState::Downloading(rel.clone());
        let (tx, ctx, progress) = (self.tx.clone(), self.egui_ctx.clone(), self.update_progress.clone());
        std::thread::spawn(move || {
            let r = update::download_and_install(&rel, &exe, &progress);
            let _ = tx.send(Loaded::UpdateInstalled(r));
            ctx.request_repaint();
        });
    }

    pub(super) fn on_update_installed(&mut self, r: Result<(), String>) {
        let UpdateState::Downloading(rel) = std::mem::take(&mut self.update_state) else { return };
        self.update_state = match r {
            Ok(()) => {
                self.msg(format!("Se instaló Step Charter {}: se usará al volver a abrirlo.", update::fmt_version(rel.version)));
                UpdateState::Installed(rel)
            }
            Err(e) => {
                self.msg(e.clone());
                UpdateState::Failed(e, Some(rel))
            }
        };
    }

    /// Cierra y vuelve a abrir la app (ya actualizada) con la misma canción. La nueva se
    /// lanza en `on_exit`, después de que se guardan los ajustes.
    pub(super) fn restart(&mut self, ctx: &egui::Context) {
        self.restart_on_exit = true;
        self.allow_close = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Lanza la app otra vez (desde `on_exit`).
    pub(super) fn spawn_restarted(&self) {
        let Some(exe) = &self.exe_path else { return };
        let mut cmd = std::process::Command::new(exe);
        if let Some(p) = self.song.as_ref().and_then(|s| s.path.clone()).filter(|p| p.is_file()) {
            cmd.arg(p);
        }
        let _ = cmd.spawn();
    }

    /// Aviso en la barra de estado cuando hay una versión nueva o ya instalada.
    pub(super) fn update_status_item(&mut self, ui: &mut egui::Ui) {
        let text = match &self.update_state {
            UpdateState::Available(r) => format!("⬆ Step Charter {} disponible", update::fmt_version(r.version)),
            UpdateState::Downloading(_) => "⬆ Descargando la actualización…".to_string(),
            UpdateState::Installed(_) => "⬆ Actualizado: reinicia para usarlo".to_string(),
            _ => return,
        };
        ui.separator();
        if ui.add(egui::Label::new(RichText::new(text).color(super::theme::palette(ui.visuals()).ok)).sense(egui::Sense::click())).on_hover_text("Ver la actualización").clicked() {
            self.show_update = true;
        }
    }

    /// Ventana *Actualizaciones*.
    pub(super) fn update_window(&mut self, ctx: &egui::Context) {
        // La que se abre sola espera a que se cierre el aviso de recuperar copias, para no taparlo.
        if self.update_auto_open && !self.show_recovery {
            self.update_auto_open = false;
            self.show_update = true;
        }
        if !self.show_update {
            return;
        }
        let current = update::fmt_version(update::current_version());
        let dev = self.exe_path.as_deref().map(update::is_dev_build).unwrap_or(true);
        let mut open = true;
        let mut action: Option<&'static str> = None;
        let pin = self.is_pinned("Actualizaciones");
        let win = super::pinned_window(ctx, "Actualizaciones", pin).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.set_width(520.0);
            match &self.update_state {
                UpdateState::Idle | UpdateState::Checking => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Buscando actualizaciones…");
                    });
                }
                UpdateState::UpToDate => {
                    ui.label(format!("Tienes la última versión ({}).", current));
                }
                UpdateState::Available(rel) | UpdateState::Failed(_, Some(rel)) => {
                    if let UpdateState::Failed(e, _) = &self.update_state {
                        ui.colored_label(super::theme::palette(ui.visuals()).error, e);
                        ui.add_space(4.0);
                    }
                    ui.label(RichText::new(format!("Hay una versión nueva: {} (tienes {}).", update::fmt_version(rel.version), current)).strong());
                    if !rel.notes.trim().is_empty() {
                        ui.add_space(4.0);
                        ui.label("Novedades:");
                        // Lo que queda de pantalla después del resto de la ventana (unas 180 px).
                        let max_h = (super::window_body_max_height(ctx) - 180.0).clamp(160.0, 520.0);
                        egui::ScrollArea::vertical().max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
                            super::markdown::show(ui, rel.notes.trim());
                        });
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let can = !dev && rel.asset.as_ref().map(|a| a.sha256.is_some()).unwrap_or(false);
                        let why = if dev {
                            "Es una compilación de desarrollo (cargo build): actualízala con git pull y cargo build"
                        } else {
                            "Esta versión no trae el .zip para Windows con su SHA-256: descárgala desde GitHub"
                        };
                        let size = rel.asset.as_ref().map(|a| a.size as f64 / 1_048_576.0).unwrap_or(0.0);
                        let label = if size > 0.0 { format!("Descargar e instalar ({:.1} MB)", size) } else { "Descargar e instalar".to_string() };
                        if ui.add_enabled(can, egui::Button::new(label)).on_disabled_hover_text(why).clicked() {
                            action = Some("install");
                        }
                        ui.hyperlink_to("Ver en GitHub", &rel.page);
                    });
                    ui.small("Se descarga de GitHub, se comprueba con su SHA-256 y se reemplaza el .exe; la versión nueva se usa al volver a abrir Step Charter.");
                }
                UpdateState::Downloading(rel) => {
                    let got = self.update_progress.load(Ordering::Relaxed) as f32;
                    let total = rel.asset.as_ref().map(|a| a.size).unwrap_or(0) as f32;
                    ui.label(format!("Descargando Step Charter {}…", update::fmt_version(rel.version)));
                    let frac = if total > 0.0 { (got / total).min(1.0) } else { 0.0 };
                    ui.add(egui::ProgressBar::new(frac).text(format!("{:.1} / {:.1} MB", got / 1_048_576.0, total / 1_048_576.0)));
                }
                UpdateState::Installed(rel) => {
                    ui.colored_label(super::theme::palette(ui.visuals()).ok, format!("Se instaló Step Charter {}.", update::fmt_version(rel.version)));
                    ui.label("Se usará la próxima vez que abras Step Charter.");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Reiniciar ahora").on_hover_text("Cierra y vuelve a abrir Step Charter con la misma canción (si hay cambios sin guardar, primero pregunta)").clicked() {
                            action = Some("restart");
                        }
                        ui.hyperlink_to("Ver las novedades", &rel.page);
                    });
                }
                UpdateState::Failed(e, None) => {
                    ui.colored_label(super::theme::palette(ui.visuals()).error, e);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Reintentar").clicked() {
                            action = Some("retry");
                        }
                        ui.hyperlink_to("Ver las versiones en GitHub", format!("{}/releases", env!("CARGO_PKG_REPOSITORY")));
                    });
                }
            }
            ui.separator();
            ui.checkbox(&mut self.update_check, "Buscar actualizaciones al abrir Step Charter")
                .on_hover_text("Consulta a GitHub la última versión publicada cada vez que se abre la app; si hay una nueva, abre esta ventana (una vez por versión) y lo avisa en la barra de estado");
        });
        let pin = super::window_pin(ctx, win.as_ref().map(|r| &r.response), "Actualizaciones", pin);
        self.set_pinned("Actualizaciones", pin);
        match action {
            Some("install") => self.start_install(),
            Some("restart") => self.request(Pending::Restart),
            Some("retry") => self.start_update_check(true),
            _ => {}
        }
        if matches!(self.update_state, UpdateState::Checking | UpdateState::Downloading(_)) {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        self.show_update = open;
    }
}

#[cfg(test)]
mod tests {
    use super::auto_open;

    #[test]
    fn se_abre_sola_una_vez_por_version() {
        // Al abrir la app, con una versión que no se mostró: se abre.
        assert!(auto_open(None, (0, 8, 0), false));
        assert!(auto_open(Some((0, 7, 0)), (0, 8, 0), false));
        // La misma versión otra vez: queda sólo el aviso de la barra de estado.
        assert!(!auto_open(Some((0, 8, 0)), (0, 8, 0), false));
        // Desde el menú la ventana ya está abierta.
        assert!(!auto_open(None, (0, 8, 0), true));
    }
}
