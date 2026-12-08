//! UCS de Andamiro (`.ucs`): importarlo como chart nuevo de la canción abierta o abrirlo como
//! canción nueva con el audio del mismo nombre (como Step Edit Lite con las muestras
//! `CS###.ucs` + `CS###.mp3` de ucs.piugame.com).

use std::path::{Path, PathBuf};

use super::App;
use crate::simfile::timing::{BpmSeg, TimingData};
use crate::simfile::ucs::{self, Imported, Sample, Ucs};
use crate::simfile::{self, style, Chart, Song};

const AUDIO_EXT: &[&str] = &["ogg", "mp3", "wav", "flac"];
/// Página de UCS de Andamiro y su lista de muestras oficiales (`CS###.ucs` + `CS###.mp3`).
const SITE_URL: &str = "https://ucs.piugame.com/";
const SAMPLES_URL: &str = "https://ucs.piugame.com/sample_download/list.php";

pub(super) fn is_ucs(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("ucs"))
}

/// Nombre de una muestra oficial de la página: `CS` y el número de la canción (`CS019`).
fn is_sample_name(stem: &str) -> bool {
    stem.len() > 2 && stem.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("cs")) && stem.as_bytes()[2..].iter().all(u8::is_ascii_digit)
}

/// ¿Corre (o borra) algún cambio de BPM insertar o borrar filas en `at`? Se mueven los de esa
/// fila en adelante, salvo el del beat 0 (ver `edit::insert_rows_timing`).
pub(super) fn insert_moves_bpm(bpms: &[BpmSeg], at: i32) -> bool {
    bpms.iter().any(|b| b.row > 0 && b.row >= at)
}

/// Cuánto se corrió el offset del editor respecto del Delay oficial, en ms, y si pasa de un
/// cuarto de beat (entonces puede haber quedado en otro beat: ver `bpm_lock_offset_text`).
pub(super) fn offset_shift(sample: &Sample, offset: f64) -> (f64, bool) {
    let ms = (offset - sample.offset()) * 1000.0;
    let beat_ms = sample.bpms.first().map_or(500.0, |b| 60_000.0 / b.bpm.max(0.001));
    (ms, ms.abs() > beat_ms / 4.0 + 0.5)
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
    /// Elige un `.ucs`: como canción nueva (`new_song`, o si no hay canción abierta) o como chart
    /// nuevo de la canción abierta.
    pub(super) fn import_ucs_dialog(&mut self, new_song: bool) {
        let title = if new_song { "Abrir una muestra UCS (CS###.ucs)" } else { "Agregar un UCS a la canción" };
        let mut dlg = rfd::FileDialog::new().set_title(title).add_filter("UCS de Andamiro", &["ucs"]).add_filter("Todos", &["*"]);
        if let Some(dir) = self.song.as_ref().and_then(|s| s.dir()).or_else(|| self.recent.first().and_then(|p| p.parent().map(|d| d.to_path_buf()))) {
            dlg = dlg.set_directory(dir);
        }
        let Some(path) = dlg.pick_file() else { return };
        if self.song.is_some() && !new_song {
            self.import_ucs(&path);
        } else {
            self.new_song_from_ucs(&path);
        }
    }

    /// *Archivo → UCS de Andamiro*: para qué sirve el UCS (jugar en la máquina con las canciones
    /// originales, no XSanity), cómo hacer uno que quede sincronizado con la muestra oficial de
    /// la página y los botones para abrir una muestra o agregar un `.ucs`.
    pub(super) fn ucs_window(&mut self, ctx: &egui::Context) {
        if !self.show_ucs {
            return;
        }
        const TITLE: &str = "UCS de Andamiro";
        let mut open = true;
        let (mut open_sample, mut add) = (false, false);
        let has_song = self.song.is_some();
        let pin = self.is_pinned(TITLE);
        let win = super::pinned_window(ctx, TITLE, pin).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.label(egui::RichText::new("Para jugar tus charts en las máquinas de Pump It Up, con las canciones originales.").strong());
            ui.label(
                "El UCS (User Custom Step) es el formato del canal U.C.S de las máquinas. Para XSanity u \
                 otros simuladores, guarda el .ssc de siempre: un UCS no lleva minas, rolls, fakes, warps, \
                 speeds ni scrolls, y sólo sirve con las canciones oficiales.",
            );
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Cómo hacer uno que quede sincronizado en la máquina").strong());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.label("1. Descarga la muestra de la canción en la página de UCS de Andamiro (Download → U.C.S Download sample): ");
                ui.hyperlink_to("muestras oficiales", SAMPLES_URL);
                ui.label(". Trae CS###.ucs y CS###.mp3: el audio de la máquina con el BPM y el Delay (el offset) de los charts oficiales.");
            });
            ui.label("2. Descomprímela y ábrela aquí con «Abrir una muestra»: se crea la canción con ese mp3 y el tempo oficial.");
            ui.label(
                "3. Chartea con el BPM de la muestra: queda bloqueado. Si el audio no calza con las líneas de beat (hay \
                 muestras cuyo mp3 viene corrido), mueve el offset: sólo cambia cómo suena aquí, porque al exportar se usa \
                 el Delay oficial, el de la máquina. Lo más seguro es usar el audio de la canción oficial, si lo tienes \
                 (Propiedades de la canción → Música).",
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.label("4. Guarda el chart como CS###.ucs (el número de la muestra) y súbelo con tu cuenta en ");
                ui.hyperlink_to("ucs.piugame.com", SITE_URL);
                ui.label(". Regístralo en un Game SLOT (hasta 10 por cuenta, uno por canción) y juégalo con tu tarjeta AM.PASS en el canal U.C.S. (Exportar a UCS todavía no está listo.)");
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Abrir una muestra (CS###.ucs)...").on_hover_text("Canción nueva con el .ucs y el .mp3 del mismo nombre").clicked() {
                    open_sample = true;
                }
                if ui
                    .add_enabled(has_song, egui::Button::new("Agregar un .ucs a esta canción..."))
                    .on_hover_text("Chart nuevo de la canción abierta, con el tempo del UCS")
                    .on_disabled_hover_text("Abre una canción primero")
                    .clicked()
                {
                    add = true;
                }
            });
        });
        let pin = super::window_pin(ctx, win.as_ref().map(|r| &r.response), TITLE, pin);
        self.set_pinned(TITLE, pin);
        self.show_ucs = open;
        if open_sample {
            self.show_ucs = false;
            self.request(super::Pending::OpenUcs);
        } else if add {
            self.show_ucs = false;
            // Agregar un chart no pierde nada: sin confirmar aunque haya cambios.
            self.pending = Some(super::Pending::ImportUcs);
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
        if let Some(s) = Sample::from_song(song).filter(|s| !s.same_bpms(&im.timing.bpms)) {
            self.msg(format!(
                "No se agregó {}: esta canción es la muestra oficial {} y su BPM ({}) está bloqueado, pero ese UCS tiene otro BPM. Ábrelo como canción aparte.",
                file_name(path),
                s.code,
                s.bpm_text()
            ));
            return;
        }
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
        let sample = is_sample_name(&name);
        if sample {
            song.set_params(ucs::SAMPLE_TAG, Sample::new(&name, &u, &im.timing).params());
        }
        let (chart, estimated) = build_chart(path, &im, &song.timing, false);
        song.charts.push(chart);
        self.close_song();
        self.song = Some(song);
        self.chart_idx = 0;
        self.rebuild_timing();
        self.set_cursor_beat(0.0);
        self.load_media(true, true);
        self.dirty = true;
        let tempo = match (audio.is_some(), sample) {
            (false, true) => "como canción nueva desde la muestra oficial, sin audio (agrégalo en Propiedades de la canción); el BPM queda bloqueado",
            (false, false) => "como canción nueva, sin audio (agrégalo en Propiedades de la canción)",
            (true, true) => "como canción nueva desde la muestra oficial: el BPM queda bloqueado y, si el audio no calza con las líneas de beat, puedes mover el offset (al exportar se usa el Delay oficial)",
            (true, false) => "como canción nueva",
        };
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

    /// La muestra oficial de la que salió la canción abierta (entonces su BPM está bloqueado).
    pub(super) fn ucs_sample(&self) -> Option<Sample> {
        self.song.as_ref().and_then(Sample::from_song)
    }

    /// Si el BPM está bloqueado (muestra oficial), lo avisa sin repetir el mismo mensaje
    /// seguido y devuelve `true`.
    pub(super) fn bpm_locked_notice(&mut self) -> bool {
        let Some(s) = self.ucs_sample() else { return false };
        let m = format!(
            "El BPM de la muestra oficial {} está bloqueado ({} BPM) para que el chart funcione en la máquina. Para acomodar el audio, mueve el offset.",
            s.code,
            s.bpm_text()
        );
        if self.messages.last().is_none_or(|(_, t)| *t != m) {
            self.msg(m);
        }
        true
    }

    /// Al final de cada cuadro: si algo cambió los BPM de una muestra oficial (en la canción o
    /// en un chart con timing propio), vuelven a los oficiales. Las herramientas de tempo ya no
    /// lo permiten; esto cubre cualquier camino que se escape y un `.ssc` cambiado a mano.
    pub(super) fn enforce_ucs_bpm(&mut self) {
        let Some(s) = self.ucs_sample() else { return };
        let Some(song) = self.song.as_mut() else { return };
        let mut fixed = false;
        for td in std::iter::once(&mut song.timing).chain(song.charts.iter_mut().filter_map(|c| c.timing.as_mut())) {
            if !s.same_bpms(&td.bpms) {
                td.bpms = s.bpms.clone();
                fixed = true;
            }
        }
        if fixed {
            self.dirty = true;
            self.after_timing_change();
            self.bpm_locked_notice();
        }
    }

    /// Deja de tratar la canción como muestra oficial: el BPM se puede cambiar otra vez (un
    /// paso de deshacer).
    pub(super) fn unlock_ucs_sample(&mut self) {
        let Some(s) = self.ucs_sample() else { return };
        self.meta_begin();
        if let Some(song) = self.song.as_mut() {
            song.header.retain(|t| t.key() != ucs::SAMPLE_TAG);
        }
        self.dirty = true;
        self.msg(format!("La canción ya no se trata como la muestra oficial {}: el BPM se puede cambiar (Ctrl+Z lo vuelve a bloquear).", s.code));
    }
}

/// Lo que muestra el panel izquierdo bajo el BPM de una muestra oficial: el Delay oficial y
/// cuánto se corrió el offset, con su explicación; `true` si conviene revisarlo (más de un
/// cuarto de beat: el audio puede haber quedado calzado en otro beat).
pub(super) fn bpm_lock_offset_text(sample: &Sample, offset: f64) -> (String, String, bool) {
    let (ms, far) = offset_shift(sample, offset);
    let text = if ms.abs() < 0.5 {
        format!("Muestra {}: Delay oficial {} ms", sample.code, sample.delay_text())
    } else {
        format!("Muestra {}: Delay oficial {} ms · offset corrido {:+.0} ms", sample.code, sample.delay_text(), ms)
    };
    let mut tip = String::from(
        "El BPM está bloqueado. Al exportar a UCS se usa el Delay oficial (el de la máquina, que toca el audio oficial): \
         el offset del editor sólo acomoda el audio con que charteas, por si la muestra viene corrida.",
    );
    if far {
        tip.push_str(
            "\n\nMoviste el offset más de un cuarto de beat: revisa que el primer beat siga siendo el de la canción. Si el \
             audio quedó calzado un beat antes o después, en la máquina todas las notas quedan un beat corridas. Lo más \
             seguro es chartear con el audio de la canción oficial (Propiedades de la canción → Música).",
        );
    }
    (text, tip, far)
}

#[cfg(test)]
mod tests {
    use crate::simfile::timing::{BpmSeg, ROWS_PER_BEAT};
    use crate::simfile::ucs::Sample;

    const B: i32 = ROWS_PER_BEAT;

    fn sample(bpm: f64, delay_ms: f64) -> Sample {
        Sample { code: "CS833".into(), delay_ms, bpms: vec![BpmSeg { row: 0, bpm }] }
    }

    #[test]
    fn offset_corrido_respecto_del_delay_oficial() {
        // 130 BPM: un beat = 461,5 ms, un cuarto = 115,4 ms. Delay 45 = offset −0,045.
        let s = sample(130.0, 45.0);
        let (ms, far) = super::offset_shift(&s, -0.045);
        assert!(ms.abs() < 1e-6 && !far);
        let (ms, far) = super::offset_shift(&s, 0.129);
        assert!((ms - 174.0).abs() < 1e-6 && far, "Do the Dance con el audio de la muestra");
        assert!(!super::offset_shift(&s, -0.145).1, "100 ms: menos de un cuarto de beat");
        let (text, tip, far) = super::bpm_lock_offset_text(&s, 0.129);
        assert_eq!(text, "Muestra CS833: Delay oficial 45 ms · offset corrido +174 ms");
        assert!(far && tip.contains("un beat corridas"));
        assert_eq!(super::bpm_lock_offset_text(&s, -0.045).0, "Muestra CS833: Delay oficial 45 ms");
    }

    #[test]
    fn insertar_beats_y_cambios_de_bpm() {
        let bpms = vec![BpmSeg { row: 0, bpm: 130.0 }, BpmSeg { row: 32 * B, bpm: 65.0 }];
        assert!(!super::insert_moves_bpm(&bpms[..1], 4 * B), "el del beat 0 no se mueve");
        assert!(!super::insert_moves_bpm(&bpms, 33 * B));
        assert!(super::insert_moves_bpm(&bpms, 32 * B));
        assert!(super::insert_moves_bpm(&bpms, 8 * B));
    }

    #[test]
    fn nombres_de_muestra() {
        assert!(super::is_sample_name("CS019"));
        assert!(super::is_sample_name("cs840"));
        assert!(!super::is_sample_name("CS"));
        assert!(!super::is_sample_name("CS019 mío"));
        assert!(!super::is_sample_name("ñu123"));
    }
}
