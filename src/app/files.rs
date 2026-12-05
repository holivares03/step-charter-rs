//! Archivos: abrir, cerrar y guardar, cambios sin guardar, recientes, autoguardado y
//! recuperación, y carga de la música y el fondo.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::RichText;

use super::{App, Loaded, Pending, MAX_RECENT, fmt_time};
use crate::audio;
use crate::waveform::Waveform;
use crate::simfile::style::Game;
use crate::simfile::{self, SimFormat, Song};

impl App {
    pub(super) fn request(&mut self, p: Pending) {
        if self.dirty {
            self.confirm = Some(p);
        } else {
            self.pending = Some(p);
        }
    }

    pub(super) fn run_pending(&mut self, ctx: &egui::Context) {
        let Some(p) = self.pending.take() else { return };
        match p {
            Pending::Open(path) => self.open_path(&path),
            Pending::OpenDialog => {
                let mut dlg = rfd::FileDialog::new()
                    .add_filter("Simfiles", &["ssc", "sm", "ucs"])
                    .add_filter("Audio (simfile nuevo)", &["ogg", "mp3", "wav", "flac"])
                    .add_filter("UCS de Andamiro (simfile nuevo)", &["ucs"])
                    .add_filter("Todos", &["*"]);
                if let Some(dir) = self.song.as_ref().and_then(|s| s.dir()).or_else(|| self.recent.first().and_then(|p| p.parent().map(|d| d.to_path_buf()))) {
                    dlg = dlg.set_directory(dir);
                }
                if let Some(path) = dlg.pick_file() {
                    self.open_path(&path);
                }
            }
            Pending::NewFromAudio => self.new_song_from_audio_dialog(),
            Pending::ImportUcs => self.import_ucs_dialog(false),
            Pending::OpenUcs => self.import_ucs_dialog(true),
            Pending::Close => self.close_song(),
            Pending::Quit => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Pending::Recover(dir) => self.recover(&dir),
            Pending::Restart => self.restart(ctx),
        }
    }

    pub(super) fn close_song(&mut self) {
        self.audio.stop();
        self.audio.set_music(None);
        self.song = None;
        self.music = None;
        self.waveform = None;
        self.filtered = None;
        self.background = None;
        self.dirty = false;
        self.undo.clear();
        self.redo.clear();
        self.clear_selection();
        self.new_chart = None;
        self.confirm_delete_chart = None;
        self.preview_stop = None;
        self.loop_rows = None;
        self.sync_mode = false;
        self.visual_sync = None;
        self.tempo_row_pin = None;
        self.audio_status.clear();
        self.load_gen += 1;
    }

    pub(super) fn open_path(&mut self, path: &Path) {
        let is_audio = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| matches!(e.to_ascii_lowercase().as_str(), "ogg" | "mp3" | "wav" | "flac"))
            .unwrap_or(false);
        if is_audio {
            self.new_song_from_audio(path);
            return;
        }
        if super::ucs::is_ucs(path) {
            self.new_song_from_ucs(path);
            return;
        }
        let song = match simfile::load(path) {
            Ok(s) => s,
            Err(e) => {
                self.msg(e);
                return;
            }
        };
        let n_charts = song.charts.len();
        self.install_song(song);
        self.add_recent(path);
        self.msg(format!("Abierto: {} ({} charts)", path.file_name().and_then(|n| n.to_str()).unwrap_or(""), n_charts));
    }

    /// Cierra la canción actual y pone esta en su lugar (al abrir un archivo o recuperar una
    /// copia automática).
    fn install_song(&mut self, song: Song) {
        self.close_song();
        for w in &song.warnings {
            self.push_log(w);
            self.messages.push((Instant::now(), w.clone()));
        }
        let first_pump = song.charts.iter().position(|c| c.style.game == Game::Pump).unwrap_or(0);
        let path = song.path.clone();
        self.song = Some(song);
        self.chart_idx = first_pump;
        self.current_player = 1;
        self.view_player = 0;
        self.rebuild_timing();
        // La canción puede estar en otro simulador con más noteskins.
        let dirs = self.compute_skin_dirs(path.as_deref());
        if dirs != self.skin_dirs {
            self.set_skin_dirs(dirs);
        } else {
            self.refresh_player_skins();
        }
        self.set_cursor_beat(0.0);
        // Audio y fondo en segundo plano.
        self.load_media(true, true);
    }

    /// Recupera la copia automática de una ventana que se cerró mal: queda abierta con
    /// cambios sin guardar y, al guardar, va a su archivo original.
    fn recover(&mut self, dir: &Path) {
        let Some(i) = self.orphans.iter().position(|o| o.dir == dir) else { return };
        let orphan = self.orphans.remove(i);
        match orphan.load() {
            Ok(song) => {
                self.install_song(song);
                self.dirty = true;
                // Se copia a la sesión de esta ventana antes de borrar la vieja; si no se pudo,
                // la vieja se conserva para no quedarse sin ninguna.
                if self.autosave_now() {
                    orphan.discard();
                }
                let target = match &orphan.path {
                    Some(p) => format!("Ctrl+S lo guarda en {}", p.display()),
                    None => "guárdalo con Ctrl+S".to_string(),
                };
                self.msg(format!("Recuperado: {} ({}).", orphan.name(), target));
            }
            Err(e) => {
                self.msg(e);
                self.orphans.insert(i, orphan);
            }
        }
    }

    /// Escribe la copia automática de la canción (si cambió desde la última). `true` si la
    /// copia quedó al día.
    pub(super) fn autosave_now(&mut self) -> bool {
        let (Some(session), Some(song)) = (self.autosave.as_mut(), self.song.as_ref()) else { return false };
        match session.write(song) {
            Ok(_) => {
                self.autosave_last = Some(Instant::now());
                true
            }
            Err(e) => {
                self.msg(format!("Autoguardado: {}", e));
                false
            }
        }
    }

    /// Llamado en cada cuadro: con cambios sin guardar, escribe la copia cada `autosave_min`
    /// minutos; sin cambios (se guardó, se descartó o se cerró), la borra.
    pub(super) fn autosave_tick(&mut self, ctx: &egui::Context) {
        // Después de un error, la copia que se hizo se deja como está.
        if self.crash.is_some() {
            return;
        }
        if !self.dirty || self.song.is_none() || self.autosave_min == 0 {
            self.autosave_due = None;
            self.autosave_last = None;
            if let Some(s) = self.autosave.as_mut() {
                s.clear();
            }
            return;
        }
        if self.autosave.is_none() {
            return;
        }
        let now = Instant::now();
        let interval = Duration::from_secs(u64::from(self.autosave_min) * 60);
        let due = *self.autosave_due.get_or_insert(now + interval);
        if now >= due {
            self.autosave_now();
            self.autosave_due = Some(now + interval);
        }
        // Que el cuadro siguiente llegue a tiempo aunque no se toque nada.
        if let Some(due) = self.autosave_due {
            ctx.request_repaint_after(due.saturating_duration_since(now));
        }
    }

    pub(super) fn set_autosave_min(&mut self, min: u32) {
        self.autosave_min = min;
        self.autosave_due = None;
        self.msg(match min {
            0 => "Autoguardado desactivado".to_string(),
            1 => "Autoguardado cada minuto".to_string(),
            m => format!("Autoguardado cada {} minutos", m),
        });
    }

    /// Ventana para recuperar las copias que dejaron ventanas que se cerraron mal.
    pub(super) fn recovery_window(&mut self, ctx: &egui::Context) {
        if !self.show_recovery || self.orphans.is_empty() || self.confirm.is_some() {
            return;
        }
        let mut chosen: Option<(PathBuf, bool)> = None;
        let mut later = false;
        egui::Window::new("Recuperar cambios sin guardar")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label("Step Charter no se cerró bien la última vez y quedaron copias automáticas de cambios que no se guardaron:");
                ui.add_space(6.0);
                for o in &self.orphans {
                    ui.group(|ui| {
                        ui.set_width(540.0);
                        ui.horizontal(|ui| {
                            ui.strong(o.name());
                            ui.label(RichText::new(o.age_text()).weak());
                            // De derecha a izquierda: el primero queda en el extremo.
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Descartar").on_hover_text("Borra esta copia").clicked() {
                                    chosen = Some((o.dir.clone(), false));
                                }
                                if ui.button("Recuperar").on_hover_text("Abre la copia con sus cambios; Ctrl+S la guarda en el archivo original").clicked() {
                                    chosen = Some((o.dir.clone(), true));
                                }
                            });
                        });
                        let file = match &o.path {
                            Some(p) => p.display().to_string(),
                            None => "Simfile nuevo, sin archivo".to_string(),
                        };
                        ui.label(RichText::new(file).small().weak());
                    });
                }
                ui.add_space(6.0);
                if ui.button("Decidir después").on_hover_text("Las copias se conservan: están en Archivo → Recuperar cambios sin guardar y se vuelven a ofrecer al abrir Step Charter").clicked() {
                    later = true;
                }
            });
        match chosen {
            Some((dir, true)) => self.request(Pending::Recover(dir)),
            Some((dir, false)) => {
                if let Some(i) = self.orphans.iter().position(|o| o.dir == dir) {
                    self.orphans.remove(i).discard();
                }
            }
            None => {}
        }
        if later {
            self.show_recovery = false;
        }
    }

    /// Carga en segundo plano el audio (#MUSIC) y/o el fondo (#BACKGROUND) de la canción.
    pub(super) fn load_media(&mut self, music: bool, background: bool) {
        let Some(song) = self.song.as_ref() else { return };
        let music_path = song.music_path();
        let bg_path = song.file_resource("BACKGROUND");
        let gen = self.load_gen;
        if music {
            match music_path {
                Some(mp) => {
                    self.audio_status = "Cargando…".into();
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        let r = audio::decode_file(&mp).map(|a| {
                            let a = Arc::new(a);
                            let wf = Waveform::build(a.clone());
                            (a, Arc::new(wf))
                        });
                        let _ = tx.send(Loaded::Audio(gen, r));
                    });
                }
                None => {
                    self.audio_status = "Sin audio (no se encontró #MUSIC)".into();
                    self.audio.stop();
                    self.audio.set_music(None);
                    self.music = None;
                    self.waveform = None;
                }
            }
        }
        if background {
            match bg_path {
                Some(bp) => {
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        let r = image::open(&bp).map_err(|e| e.to_string()).map(|img| {
                            let img = if img.width() > 1920 || img.height() > 1080 { img.thumbnail(1920, 1080) } else { img };
                            let rgba = img.to_rgba8();
                            egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw())
                        });
                        let _ = tx.send(Loaded::Background(gen, r));
                    });
                }
                None => self.background = None,
            }
        }
    }

    pub(super) fn poll_loaders(&mut self, ctx: &egui::Context) {
        while let Ok(l) = self.rx.try_recv() {
            match l {
                Loaded::Audio(gen, r) if gen == self.load_gen => match r {
                    Ok((a, wf)) => {
                        self.audio_status = format!("{} · {:.0} Hz", fmt_time(a.duration()), a.rate);
                        self.audio.set_music(Some(a.clone()));
                        self.music = Some(a);
                        self.waveform = Some(wf);
                        self.update_ticks();
                    }
                    Err(e) => {
                        self.audio_status = format!("Error: {}", e);
                        self.msg(format!("Audio: {}", e));
                    }
                },
                Loaded::Background(gen, Ok(img)) if gen == self.load_gen => {
                    self.background = Some(ctx.load_texture("background", img, egui::TextureOptions::LINEAR));
                }
                Loaded::Filtered(gen, key, wf) => {
                    if self.filter_job.is_some_and(|(g, _)| g == gen) {
                        self.filter_job = None;
                    }
                    if gen == self.load_gen {
                        self.filtered = Some((key, wf));
                    }
                }
                Loaded::UpdateChecked(r) => self.on_update_checked(r),
                Loaded::UpdateInstalled(r) => self.on_update_installed(r),
                Loaded::Tempo(id, r) => self.on_detected(id, r),
                _ => {}
            }
        }
    }

    /// Pone el archivo al principio de los recientes.
    fn add_recent(&mut self, path: &Path) {
        let abs = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let abs = PathBuf::from(abs.to_string_lossy().trim_start_matches(r"\\?\").to_string());
        self.recent.retain(|p| p != &abs);
        self.recent.insert(0, abs);
        self.recent.truncate(MAX_RECENT);
    }

    pub(super) fn save(&mut self, save_as: bool) {
        let Some(song) = self.song.as_ref() else { return };
        let target = match (&song.path, song.format, save_as) {
            (Some(p), SimFormat::Ssc, false) => Some(p.clone()),
            (Some(p), SimFormat::Sm, false) => Some(p.with_extension("ssc")),
            _ => {
                let mut dlg = rfd::FileDialog::new().add_filter("StepMania 5 (.ssc)", &["ssc"]);
                if let Some(p) = &song.path {
                    if let Some(d) = p.parent() {
                        dlg = dlg.set_directory(d);
                    }
                    if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                        dlg = dlg.set_file_name(format!("{}.ssc", stem));
                    }
                }
                dlg.save_file()
            }
        };
        let Some(target) = target else { return };
        match simfile::save_ssc(song, &target) {
            Ok(()) => {
                let reload = simfile::load(&target);
                let song = self.song.as_mut().unwrap();
                song.path = Some(target.clone());
                song.format = SimFormat::Ssc;
                // Las notas guardadas pasan a ser el estado "original".
                if let Ok(saved) = reload {
                    for (c, s) in song.charts.iter_mut().zip(saved.charts) {
                        c.notes_raw = s.notes_raw;
                        c.notes_orig = s.notes_orig;
                    }
                }
                self.dirty = false;
                // Un simfile nuevo (desde un audio) o un "guardar como" también va a recientes.
                self.add_recent(&target);
                self.msg(format!("Guardado: {}", target.display()));
            }
            Err(e) => self.msg(e),
        }
    }

    pub(super) fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(p) = self.confirm.clone() else { return };
        egui::Window::new("Cambios sin guardar")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label("Hay cambios sin guardar. ¿Qué quieres hacer?");
                ui.horizontal(|ui| {
                    if ui.button("Guardar").clicked() {
                        self.save(false);
                        self.confirm = None;
                        if !self.dirty {
                            self.pending = Some(p.clone());
                        }
                    }
                    if ui.button("Descartar").clicked() {
                        self.dirty = false;
                        self.confirm = None;
                        self.pending = Some(p.clone());
                    }
                    if ui.button("Cancelar").clicked() {
                        self.confirm = None;
                    }
                });
            });
    }
}
