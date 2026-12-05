//! UCS de Andamiro (`.ucs`): importarlo como chart nuevo de la canción abierta o abrirlo como
//! canción nueva con el audio del mismo nombre (como Step Edit Lite con las muestras
//! `CS###.ucs` + `CS###.mp3` de ucs.piugame.com).

use std::path::{Path, PathBuf};

use super::App;
use crate::simfile::timing::TimingData;
use crate::simfile::ucs::{self, Imported, Ucs};
use crate::simfile::{self, style, Chart, Song};

const AUDIO_EXT: &[&str] = &["ogg", "mp3", "wav", "flac"];

pub(super) fn is_ucs(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("ucs"))
}

fn file_name(path: &Path) -> String {
    path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string()
}

fn stem(path: &Path) -> String {
    path.file_stem().and_then(|n| n.to_str()).unwrap_or("UCS").to_string()
}

fn read(path: &Path) -> Result<Ucs, String> {
    let text = simfile::read_text(path).map_err(|e| format!("No se pudo leer {}: {}", path.display(), e))?;
    ucs::parse(&text).map_err(|e| format!("{} no es un UCS válido. {}", file_name(path), e))
}

/// Audio con el mismo nombre que el UCS en su carpeta (`CS019.ucs` → `CS019.mp3`).
fn same_stem_audio(path: &Path) -> Option<PathBuf> {
    let dir = path.parent()?;
    let want = stem(path).to_ascii_lowercase();
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            let same = p.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.to_ascii_lowercase() == want);
            let audio = p.extension().and_then(|e| e.to_str()).is_some_and(|e| AUDIO_EXT.contains(&e.to_ascii_lowercase().as_str()));
            same && audio
        })
        .collect();
    found.sort();
    found.into_iter().next()
}

/// Chart con las notas del UCS: Edit, con el nombre del archivo como descripción (como lo
/// muestra XSanity) y el nivel estimado como punto de partida (el UCS no trae nivel; `true`
/// si se pudo estimar).
fn build_chart(path: &Path, im: &Imported, timing: &TimingData, own_timing: bool) -> (Chart, bool) {
    let st = style::find(im.steps_type).copied().expect("estilo de pump");
    let mut chart = Chart::new(st);
    if st.id == "pump-double-p" {
        // D-Performance: un jugador (Double Performance), no co-op.
        chart.set_players(1);
    }
    chart.set("DESCRIPTION", &stem(path));
    chart.notes = im.notes.clone();
    let level = crate::rating::estimate(&chart, timing, &timing.build_table());
    if let Some(lv) = level {
        chart.set("METER", &(lv.round().clamp(1.0, 28.0) as i32).to_string());
    }
    chart.timing = own_timing.then(|| timing.clone());
    (chart, level.is_some())
}

impl App {
    pub(super) fn import_ucs_dialog(&mut self) {
        let mut dlg = rfd::FileDialog::new().set_title("Importar UCS").add_filter("UCS de Andamiro", &["ucs"]).add_filter("Todos", &["*"]);
        if let Some(dir) = self.song.as_ref().and_then(|s| s.dir()).or_else(|| self.recent.first().and_then(|p| p.parent().map(|d| d.to_path_buf()))) {
            dlg = dlg.set_directory(dir);
        }
        let Some(path) = dlg.pick_file() else { return };
        if self.song.is_some() {
            self.import_ucs(&path);
        } else {
            self.new_song_from_ucs(&path);
        }
    }

    /// Agrega el UCS como chart nuevo de la canción abierta, en un paso de deshacer. Lleva
    /// timing propio salvo que su tempo sea igual al de la canción.
    pub(super) fn import_ucs(&mut self, path: &Path) {
        let u = match read(path) {
            Ok(u) => u,
            Err(e) => {
                self.msg(e);
                return;
            }
        };
        let im = ucs::import(&u);
        let Some(song) = self.song.as_ref() else { return };
        let own = !ucs::same_tempo(&song.timing, &im.timing);
        let mut timing = im.timing.clone();
        if own {
            // Los ticks y combos no son tempo: los de la canción.
            timing.tick_counts = song.timing.tick_counts.clone();
            timing.combos = song.timing.combos.clone();
        }
        let (chart, estimated) = build_chart(path, &im, &timing, own);
        if let Some(e) = self.song_snapshot() {
            self.push_entry(e);
        }
        let song = self.song.as_mut().expect("canción abierta");
        song.charts.push(chart);
        let idx = song.charts.len() - 1;
        self.dirty = true;
        self.select_chart_force(idx);
        let tempo = if own {
            "con su propio tempo (BPM y delay del UCS)"
        } else {
            "con el tempo de la canción (es el mismo)"
        };
        self.report_ucs(path, &u, &im, tempo, estimated);
    }

    /// Canción nueva con el UCS como único chart. El audio es el del mismo nombre en la
    /// carpeta del UCS (o se pide) y el `.ssc` queda junto al audio con el nombre del UCS. Si
    /// ese `.ssc` ya existe, se abre y el UCS se le agrega como chart nuevo.
    pub(super) fn new_song_from_ucs(&mut self, path: &Path) {
        let u = match read(path) {
            Ok(u) => u,
            Err(e) => {
                self.msg(e);
                return;
            }
        };
        let name = stem(path);
        let open_existing = |app: &mut App, ssc: &Path| {
            app.msg(format!("Ya existe {}: se abre y el UCS se le agrega como chart nuevo.", file_name(ssc)));
            app.open_path(ssc);
            if app.song.as_ref().and_then(|s| s.path.as_deref()) == Some(ssc) {
                app.import_ucs(path);
            }
        };
        let ssc_here = path.with_extension("ssc");
        if ssc_here.exists() {
            open_existing(self, &ssc_here);
            return;
        }
        let audio = same_stem_audio(path).or_else(|| {
            let mut dlg = rfd::FileDialog::new().set_title(format!("Audio para {}", file_name(path))).add_filter("Audio", AUDIO_EXT);
            if let Some(dir) = path.parent() {
                dlg = dlg.set_directory(dir);
            }
            dlg.pick_file()
        });
        let mut song = match &audio {
            Some(a) => Song::new_for_audio(a),
            None => Song::default(),
        };
        let dir = audio.as_deref().and_then(|a| a.parent()).or(path.parent()).map(|d| d.to_path_buf());
        let ssc = dir.map(|d| d.join(format!("{}.ssc", name)));
        if let Some(p) = ssc.as_ref().filter(|p| p.exists()) {
            open_existing(self, p);
            return;
        }
        song.path = ssc;
        song.set("TITLE", &name);
        let im = ucs::import(&u);
        song.timing = im.timing.clone();
        let (chart, estimated) = build_chart(path, &im, &song.timing, false);
        song.charts.push(chart);
        self.close_song();
        self.song = Some(song);
        self.chart_idx = 0;
        self.rebuild_timing();
        self.set_cursor_beat(0.0);
        self.load_media(true, true);
        self.dirty = true;
        let tempo = if audio.is_some() { "como canción nueva" } else { "como canción nueva, sin audio (agrégalo en Propiedades de la canción)" };
        self.report_ucs(path, &u, &im, tempo, estimated);
    }

    /// Mensaje de lo importado, con los avisos en el registro (F2).
    fn report_ucs(&mut self, path: &Path, u: &Ucs, im: &Imported, how: &str, estimated: bool) {
        let mut notes: Vec<String> = u.warnings.clone();
        notes.extend(im.notes_report());
        for n in &notes {
            self.push_log(&format!("UCS {}: {}", file_name(path), n));
        }
        let name = self.chart().map(|c| c.short_name()).unwrap_or_default();
        let extra = if notes.is_empty() { String::new() } else { format!(" — {} (detalles en F2)", notes.join("; ")) };
        let level = if estimated { ", nivel estimado" } else { "" };
        self.msg(format!("UCS importado {}: {} ({} notas{}){}", how, name, im.notes.len(), level, extra));
    }
}
