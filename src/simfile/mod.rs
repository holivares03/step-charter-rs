//! Modelo de simfile (canción + charts) y carga/guardado de .ssc / .sm.

pub mod msd;
pub mod notes;
pub mod sm;
pub mod ssc;
pub mod style;
pub mod timing;

use std::path::{Path, PathBuf};

use notes::{Note, ParseStats};
use style::Style;
use timing::TimingData;

/// Un tag `#NOMBRE:params;` conservado tal cual (para no perder datos desconocidos).
#[derive(Debug, Clone)]
pub struct Tag {
    pub name: String,
    pub params: Vec<String>,
    /// Texto fuente original del valor (con comentarios); se reescribe tal cual
    /// mientras siga representando los mismos `params`.
    pub raw: Option<String>,
}

/// Dos tags son iguales si tienen el mismo nombre y valor (el texto fuente no cuenta).
impl PartialEq for Tag {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.params == other.params
    }
}

impl Tag {
    pub fn new(name: &str, value: &str) -> Self {
        Tag { name: name.to_string(), params: vec![value.to_string()], raw: None }
    }

    pub fn from_msd(v: &msd::MsdValue) -> Self {
        Tag { name: v.tag.trim().to_string(), params: v.params.clone(), raw: Some(v.raw.clone()) }
    }

    /// Texto a escribir: el original si sigue siendo válido, o uno escapado.
    pub fn source_text(&self) -> String {
        if let Some(raw) = &self.raw {
            let probe = msd::parse(&format!("#X:{};", raw));
            if probe.len() == 1 && probe[0].params == self.params {
                return raw.clone();
            }
        }
        msd::escape_params(&self.params)
    }
    pub fn key(&self) -> String {
        self.name.trim().to_ascii_uppercase()
    }
    pub fn value(&self) -> String {
        self.params.join(":")
    }
}

/// Tags de timing que pueden aparecer en la canción o en cada chart (split timing).
pub const TIMING_KEYS: &[&str] = &[
    "OFFSET", "BPMS", "STOPS", "DELAYS", "WARPS", "TIMESIGNATURES", "TICKCOUNTS", "COMBOS", "SPEEDS", "SCROLLS",
    "FAKES", "LABELS",
];

pub fn is_timing_key(key: &str) -> bool {
    TIMING_KEYS.contains(&key) || key == "FREEZES"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimFormat {
    Ssc,
    Sm,
}

fn get_tag(tags: &[Tag], key: &str) -> Option<String> {
    tags.iter().rev().find(|t| t.key() == key).map(|t| t.value())
}

/// Fija un tag con varios parámetros (`#DISPLAYBPM:120:180;`).
fn set_tag_params(tags: &mut Vec<Tag>, key: &str, params: Vec<String>) {
    if let Some(t) = tags.iter_mut().rev().find(|t| t.key() == key) {
        t.params = params;
        t.raw = None;
    } else {
        tags.push(Tag { name: key.to_string(), params, raw: None });
    }
}

fn set_tag(tags: &mut Vec<Tag>, key: &str, value: &str) {
    if let Some(t) = tags.iter_mut().rev().find(|t| t.key() == key) {
        t.params = vec![value.to_string()];
        t.raw = None;
    } else {
        tags.push(Tag::new(key, value));
    }
}

#[derive(Debug, Clone)]
pub struct Chart {
    /// Tags del chart en su orden original (sin NOTEDATA ni NOTES).
    pub tags: Vec<Tag>,
    pub style: Style,
    pub players: u8,
    /// `true` si los bloques `&` separan jugadores.
    pub separated: bool,
    /// Timing propio del chart (split timing) o `None` si usa el de la canción.
    pub timing: Option<TimingData>,
    pub notes: Vec<Note>,
    pub num_cols: usize,
    pub num_blocks: usize,
    /// Texto original de `#NOTES` y las notas tal como se cargaron: si no cambian,
    /// se escribe el texto original sin tocar.
    pub notes_raw: Option<String>,
    pub notes_orig: Vec<Note>,
    pub stats: ParseStats,
}

impl Chart {
    pub fn new(style: Style) -> Self {
        let mut c = Chart {
            tags: Vec::new(),
            style,
            players: style.default_players,
            separated: false,
            timing: None,
            notes: Vec::new(),
            num_cols: style.num_cols(),
            num_blocks: 1,
            notes_raw: None,
            notes_orig: Vec::new(),
            stats: ParseStats::default(),
        };
        // Mismo orden de tags que escribe StepMania 5 / StepF2.
        c.set("CHARTNAME", "");
        c.set("STEPSTYPE", style.id);
        c.set("DESCRIPTION", "");
        c.set("DIFFICULTY", "Edit");
        c.set("METER", "1");
        c.set("RADARVALUES", "0,0,0,0,0");
        c.set("CREDIT", "");
        if style.id.ends_with("-p") {
            c.set("SEPARATENOTES", "NO");
            c.set("PLAYERS", &style.default_players.to_string());
        }
        c.separated = style.id.ends_with("-routine");
        if c.separated {
            c.num_blocks = c.players.max(1) as usize;
        }
        c
    }

    /// Cambia el tipo de chart. Sólo entre estilos con el mismo número de columnas,
    /// para no perder notas. Devuelve `false` si no se puede.
    pub fn set_style(&mut self, style: Style) -> bool {
        if style.num_cols() != self.num_cols {
            return false;
        }
        self.style = style;
        self.set("STEPSTYPE", style.id);
        self.separated = style.id.ends_with("-routine") || self.get_or("SEPARATENOTES").eq_ignore_ascii_case("YES");
        self.players = self.players.max(style.default_players).max(1);
        if style.id.ends_with("-p") && self.get("PLAYERS").is_none() {
            self.set("PLAYERS", &self.players.to_string());
        }
        if self.separated {
            self.num_blocks = self.num_blocks.max(self.players as usize);
        }
        true
    }

    /// Cambia el número de jugadores (charts co-op).
    pub fn set_players(&mut self, players: u8) {
        let players = players.clamp(1, 9);
        self.players = players;
        self.set("PLAYERS", &players.to_string());
        if self.separated {
            self.num_blocks = self.num_blocks.max(players as usize);
        }
    }

    pub fn get(&self, key: &str) -> Option<String> {
        get_tag(&self.tags, key)
    }
    pub fn get_or(&self, key: &str) -> String {
        self.get(key).unwrap_or_default().trim().to_string()
    }
    pub fn set(&mut self, key: &str, value: &str) {
        set_tag(&mut self.tags, key, value)
    }

    pub fn steps_type(&self) -> String {
        self.get_or("STEPSTYPE")
    }
    pub fn meter(&self) -> i32 {
        self.get_or("METER").parse::<f64>().map(|v| v as i32).unwrap_or(0)
    }
    pub fn difficulty(&self) -> String {
        self.get_or("DIFFICULTY")
    }
    pub fn description(&self) -> String {
        self.get_or("DESCRIPTION")
    }
    pub fn credit(&self) -> String {
        self.get_or("CREDIT")
    }

    /// Nombre corto estilo Pump: `S23`, `D24`, `DP3 (2P)`...
    /// Chart co-op: `pump-double-p` con 2 jugadores o más.
    pub fn is_coop(&self) -> bool {
        self.style.id == "pump-double-p" && self.players >= 2
    }

    /// Nombre del tipo de chart: un `pump-double-p` de un jugador es un Double Performance.
    pub fn style_name(&self) -> &'static str {
        if self.style.id == "pump-double-p" && self.players < 2 {
            "Pump Double Performance"
        } else {
            self.style.name
        }
    }

    pub fn short_name(&self) -> String {
        // Los co-op, como en Pump: CO-OP x2 … x5 (su nivel, 50 o 99, no es una dificultad).
        if self.is_coop() {
            return format!("CO-OP x{}", self.players);
        }
        let mut s = format!("{}{}", self.style.short, self.meter());
        if self.players > 1 {
            s.push_str(&format!(" ({}P)", self.players));
        }
        s
    }

    pub fn display_name(&self) -> String {
        let mut parts = vec![self.short_name(), self.difficulty()];
        let desc = self.description();
        let credit = self.credit();
        if !desc.is_empty() {
            parts.push(desc);
        }
        if !credit.is_empty() && credit != self.description() {
            parts.push(format!("por {}", credit));
        }
        parts.retain(|p| !p.is_empty());
        parts.join(" · ")
    }

    pub fn notes_changed(&self) -> bool {
        !notes::same_notes(&self.notes, &self.notes_orig)
    }

    pub fn last_row(&self) -> i32 {
        self.notes.iter().map(|n| n.end_row.max(n.row)).max().unwrap_or(0)
    }

    /// Cuenta de notas por tipo (taps, holds, rolls, minas, saltos...).
    pub fn counts(&self) -> NoteCounts {
        let mut c = NoteCounts::default();
        let mut rows: std::collections::BTreeMap<(u8, i32), u32> = std::collections::BTreeMap::new();
        for n in &self.notes {
            match n.kind {
                notes::NoteKind::Mine => c.mines += 1,
                notes::NoteKind::Hold => c.holds += 1,
                notes::NoteKind::Roll => c.rolls += 1,
                notes::NoteKind::Lift => c.lifts += 1,
                notes::NoteKind::Tap => c.taps += 1,
                _ => c.other += 1,
            }
            if n.fake {
                c.fakes += 1;
            }
            if !matches!(n.kind, notes::NoteKind::Mine) && !n.fake {
                *rows.entry((n.player, n.row)).or_insert(0) += 1;
            }
        }
        c.steps = rows.len() as u32;
        c.jumps = rows.values().filter(|&&v| v >= 2).count() as u32;
        c
    }
}

#[derive(Debug, Clone, Default)]
pub struct NoteCounts {
    pub steps: u32,
    pub taps: u32,
    pub jumps: u32,
    pub holds: u32,
    pub rolls: u32,
    pub mines: u32,
    pub lifts: u32,
    pub fakes: u32,
    pub other: u32,
}

#[derive(Debug, Clone)]
pub struct Song {
    pub path: Option<PathBuf>,
    pub format: SimFormat,
    /// Tags de cabecera en su orden original.
    pub header: Vec<Tag>,
    pub timing: TimingData,
    pub charts: Vec<Chart>,
    pub warnings: Vec<String>,
}

impl Default for Song {
    fn default() -> Self {
        let mut s = Song {
            path: None,
            format: SimFormat::Ssc,
            header: Vec::new(),
            timing: TimingData::default(),
            charts: Vec::new(),
            warnings: Vec::new(),
        };
        for k in ["VERSION", "TITLE", "SUBTITLE", "ARTIST", "TITLETRANSLIT", "SUBTITLETRANSLIT", "ARTISTTRANSLIT", "GENRE", "CREDIT", "MUSIC", "BANNER", "BACKGROUND", "CDTITLE", "SAMPLESTART", "SAMPLELENGTH", "SELECTABLE", "OFFSET", "BPMS", "STOPS"] {
            s.header.push(Tag::new(k, ""));
        }
        s.set("VERSION", "0.83");
        s.set("SELECTABLE", "YES");
        s.set("OFFSET", "0.000000");
        s.set("BPMS", "0.000000=120.000000");
        s.timing.bpms.push(timing::BpmSeg { row: 0, bpm: 120.0 });
        s
    }
}

impl Song {
    pub fn get(&self, key: &str) -> Option<String> {
        get_tag(&self.header, key)
    }
    pub fn get_or(&self, key: &str) -> String {
        self.get(key).unwrap_or_default().trim().to_string()
    }
    pub fn set(&mut self, key: &str, value: &str) {
        set_tag(&mut self.header, key, value)
    }
    pub fn set_params(&mut self, key: &str, params: Vec<String>) {
        set_tag_params(&mut self.header, key, params)
    }

    /// Simfile nuevo (sin charts) para un audio: `<carpeta del audio>/<nombre>.ssc`.
    pub fn new_for_audio(audio: &Path) -> Song {
        let mut s = Song::default();
        let stem = audio.file_stem().and_then(|n| n.to_str()).unwrap_or("nuevo").to_string();
        let file = audio.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        s.set("TITLE", &stem);
        s.set("MUSIC", &file);
        s.path = audio.parent().map(|d| d.join(format!("{}.ssc", stem)));
        s
    }

    pub fn title(&self) -> String {
        self.get_or("TITLE")
    }
    pub fn artist(&self) -> String {
        self.get_or("ARTIST")
    }

    pub fn dir(&self) -> Option<PathBuf> {
        self.path.as_ref().and_then(|p| p.parent().map(|d| d.to_path_buf()))
    }

    /// Ruta absoluta del audio (`#MUSIC`), buscando sin distinguir mayúsculas.
    pub fn music_path(&self) -> Option<PathBuf> {
        let music = self.get_or("MUSIC");
        let dir = self.dir()?;
        if !music.is_empty() {
            if let Some(p) = resolve_case_insensitive(&dir, &music) {
                return Some(p);
            }
        }
        // Sin #MUSIC válido: primer archivo de audio de la carpeta.
        let mut found: Vec<PathBuf> = std::fs::read_dir(&dir)
            .ok()?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| matches!(e.to_ascii_lowercase().as_str(), "ogg" | "mp3" | "wav" | "flac"))
                    .unwrap_or(false)
            })
            .collect();
        found.sort();
        found.into_iter().next()
    }

    pub fn file_resource(&self, key: &str) -> Option<PathBuf> {
        let v = self.get_or(key);
        if v.is_empty() {
            return None;
        }
        resolve_case_insensitive(&self.dir()?, &v)
    }

    /// Timing efectivo de un chart (el suyo o el de la canción).
    pub fn chart_timing(&self, chart: usize) -> &TimingData {
        self.charts.get(chart).and_then(|c| c.timing.as_ref()).unwrap_or(&self.timing)
    }

    /// Segundo de `#LASTSECONDHINT` (el *Last second hint* de XSanity y StepMania 5), si está
    /// fijado. XSanity calcula con él el último segundo de la canción (ver `last_note_second`),
    /// hasta donde llegan la barra de progreso y el tiempo restante del gameplay; no cambia
    /// cuándo termina la canción: XSanity siempre toca el audio hasta el final (medido en los
    /// puntajes guardados de la biblioteca, con notas antes y después del final del audio).
    pub fn last_second_hint(&self) -> Option<f64> {
        self.get_or("LASTSECONDHINT").parse::<f64>().ok().filter(|t| t.is_finite() && *t > 0.0)
    }

    /// Fija (`Some`) o quita (`None`) `#LASTSECONDHINT`, con 6 decimales como StepMania. Si el
    /// tag no estaba, va después de los de timing, donde lo escribe StepMania.
    pub fn set_last_second_hint(&mut self, t: Option<f64>) {
        let Some(t) = t.filter(|t| t.is_finite() && *t > 0.0) else {
            self.header.retain(|tag| tag.key() != "LASTSECONDHINT");
            return;
        };
        let value = format!("{:.6}", t);
        if self.get("LASTSECONDHINT").is_some() {
            self.set("LASTSECONDHINT", &value);
            return;
        }
        const AFTER: [&str; 13] = ["OFFSET", "BPMS", "STOPS", "DELAYS", "WARPS", "TIMESIGNATURES", "TICKCOUNTS", "COMBOS", "SPEEDS", "SCROLLS", "FAKES", "LABELS", "DIVISION"];
        let at = self.header.iter().rposition(|tag| AFTER.contains(&tag.key().as_str())).map_or(self.header.len(), |i| i + 1);
        self.header.insert(at, Tag::new("LASTSECONDHINT", &value));
    }

    /// Si `#LASTSECONDHINT` cambia el último segundo de la canción: si queda después de la
    /// última nota (o en ella, con 10 ms de margen: hay editores que lo guardan justo ahí).
    pub fn hint_has_effect(hint: f64, last_note: Option<f64>) -> bool {
        last_note.is_none_or(|l| hint > l - 0.01)
    }

    /// Segundo de la última nota como lo cuenta XSanity para el último segundo de la canción
    /// (`Song::ReCalculateRadarValuesAndLastSecond` de StepMania 5): el más tardío entre los
    /// charts con notas, cada uno con su timing, sin los *Edit* si la canción tiene más de un
    /// chart. El último segundo es lo más tarde entre esto y `#LASTSECONDHINT`. `None` si no
    /// cuenta ningún chart: sin el tag, XSanity guarda -1 (lo dice su caché en las canciones
    /// con todos los charts en *Edit*) y su barra de progreso no avanza.
    pub fn last_note_second(&self) -> Option<f64> {
        let skip_edits = self.charts.len() > 1;
        let mut last: Option<f64> = None;
        for (i, c) in self.charts.iter().enumerate() {
            let row = c.last_row();
            if row <= 0 || (skip_edits && c.difficulty().eq_ignore_ascii_case("edit")) || c.steps_type() == "lights-cabinet" {
                continue;
            }
            let t = timing::TimingTable::new(self.chart_timing(i)).time_at_row(row);
            last = Some(last.map_or(t, |l| l.max(t)));
        }
        last
    }

    /// Timing propio de un chart para editarlo; si usa el de la canción, primero se le crea
    /// uno (copia del de la canción). Así los gimmicks y los cambios de tempo de un chart no
    /// llegan a los demás.
    pub fn own_timing_mut(&mut self, chart: usize) -> Option<&mut TimingData> {
        let Song { timing, charts, .. } = self;
        let c = charts.get_mut(chart)?;
        Some(c.timing.get_or_insert_with(|| timing.clone()))
    }

    /// Cambia el offset de la canción y corre lo mismo el de los charts con timing propio (la
    /// música es la misma para todos). `false` si no cambió.
    pub fn set_offset_all(&mut self, new: f64) -> bool {
        let delta = new - self.timing.offset;
        if delta.abs() < 1e-9 {
            return false;
        }
        self.timing.offset = new;
        for td in self.charts.iter_mut().filter_map(|c| c.timing.as_mut()) {
            td.offset += delta;
        }
        true
    }

    /// Cambia el BPM inicial de la canción y el de los charts con timing propio que empezaban
    /// con ese mismo BPM; los que empiezan con otro (un gimmick) no se tocan. `false` si no
    /// cambió.
    pub fn set_first_bpm_all(&mut self, new: f64) -> bool {
        let Some(old) = self.timing.bpms.first().map(|b| b.bpm) else { return false };
        if new <= 0.0 || (new - old).abs() < 1e-9 {
            return false;
        }
        self.timing.bpms[0].bpm = new;
        for td in self.charts.iter_mut().filter_map(|c| c.timing.as_mut()) {
            if let Some(b) = td.bpms.first_mut().filter(|b| (b.bpm - old).abs() < 1e-3) {
                b.bpm = new;
            }
        }
        true
    }
}

pub fn resolve_case_insensitive(dir: &Path, rel: &str) -> Option<PathBuf> {
    let direct = dir.join(rel);
    if direct.exists() {
        return Some(direct);
    }
    let want = rel.replace('\\', "/").to_ascii_lowercase();
    let file_name = want.rsplit('/').next().unwrap_or(&want).to_string();
    std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| {
        p.file_name().and_then(|n| n.to_str()).map(|n| n.to_ascii_lowercase() == file_name).unwrap_or(false)
    })
}

/// Lee un archivo de texto tolerando BOM y codificaciones no UTF-8 (Latin-1).
pub fn read_text(path: &Path) -> std::io::Result<String> {
    let bytes = std::fs::read(path)?;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&bytes);
    Ok(match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    })
}

pub fn load(path: &Path) -> Result<Song, String> {
    let text = read_text(path).map_err(|e| format!("No se pudo leer {}: {}", path.display(), e))?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let mut song = match ext.as_str() {
        "sm" => sm::load_str(&text),
        _ => ssc::load_str(&text),
    };
    song.path = Some(path.to_path_buf());
    Ok(song)
}

/// Guarda como .ssc. La primera vez que se sobrescribe un archivo deja una copia
/// `.bak` del original (no se vuelve a pisar en guardados posteriores).
pub fn save_ssc(song: &Song, path: &Path) -> Result<(), String> {
    let text = ssc::write_string(song);
    if path.exists() {
        let mut bak = path.as_os_str().to_owned();
        bak.push(".bak");
        let bak = PathBuf::from(bak);
        if !bak.exists() {
            std::fs::copy(path, &bak).map_err(|e| format!("No se pudo crear la copia {}: {}", bak.display(), e))?;
        }
    }
    write_atomic(path, text.as_bytes()).map_err(|e| format!("No se pudo guardar {}: {}", path.display(), e))
}

/// Escribe un archivo sin dejarlo a medias: primero en `<archivo>.tmp` (hasta el disco) y
/// después lo pone en lugar del original. Si se corta la luz o la app se cae mientras
/// escribe, el original queda como estaba.
///
/// Si no se puede reemplazar (otro programa tiene el archivo abierto sin permitirlo), se
/// escribe directamente, como antes.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let written = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        std::fs::write(path, data)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song_with_charts() -> Song {
        let mut s = Song::default(); // 120 BPM, offset 0
        let pump = style::find("pump-single").copied().unwrap();
        for _ in 0..3 {
            s.charts.push(Chart::new(pump));
        }
        // Chart 1: timing propio con el mismo BPM; chart 2: un gimmick a 17,75.
        s.charts[1].timing = Some(s.timing.clone());
        let mut gimmick = s.timing.clone();
        gimmick.bpms[0].bpm = 17.75;
        gimmick.offset = 0.05;
        s.charts[2].timing = Some(gimmick);
        s
    }

    #[test]
    fn last_second_hint() {
        let mut s = song_with_charts();
        assert_eq!(s.last_second_hint(), None);
        assert_eq!(s.last_note_second(), None, "sin notas");
        // Va después de los tags de timing (BPMS y STOPS en el Song nuevo), no al final.
        s.set("BACKGROUND", "bg.png");
        s.header.push(Tag::new("BGCHANGES", ""));
        s.set_last_second_hint(Some(100.143623));
        let keys: Vec<String> = s.header.iter().map(|t| t.key()).collect();
        let at = keys.iter().position(|k| k == "LASTSECONDHINT").unwrap();
        assert_eq!(keys[at - 1], "STOPS");
        assert_eq!(s.get("LASTSECONDHINT").as_deref(), Some("100.143623"));
        assert_eq!(s.last_second_hint(), Some(100.143623));
        // Se guarda como lo escribe StepMania, después del timing y antes de los BGCHANGES.
        let text = ssc::write_string(&s);
        let at_hint = text.find("#LASTSECONDHINT:100.143623;").unwrap();
        assert!(text.find("#STOPS:").unwrap() < at_hint && at_hint < text.find("#BGCHANGES:").unwrap());
        // Cambiarlo no lo mueve; quitarlo borra el tag.
        s.set_last_second_hint(Some(3.0));
        assert_eq!(s.header.iter().position(|t| t.key() == "LASTSECONDHINT"), Some(at));
        assert_eq!(s.get("LASTSECONDHINT").as_deref(), Some("3.000000"));
        s.set_last_second_hint(None);
        assert!(s.get("LASTSECONDHINT").is_none());
        // 0 o negativo no cuenta (StepMania no lo escribe).
        s.set("LASTSECONDHINT", "0");
        assert_eq!(s.last_second_hint(), None);
        // Tiene efecto si queda después de la última nota, o en ella (10 ms de margen).
        assert!(Song::hint_has_effect(10.0, None));
        assert!(Song::hint_has_effect(100.143623, Some(100.144)));
        assert!(!Song::hint_has_effect(3.0, Some(99.9)));
    }

    #[test]
    fn ultima_nota_de_la_cancion() {
        use notes::{Note, NoteKind};
        let mut s = song_with_charts();
        for c in &mut s.charts {
            c.set("DIFFICULTY", "Hard");
        }
        // Chart 0 (120 BPM): nota en el beat 8 = 4 s. Chart 2 (17,75 BPM, offset 0,05): beat 1.
        s.charts[0].notes.push(Note::new(8 * timing::ROWS_PER_BEAT, 0, NoteKind::Tap));
        s.charts[2].notes.push(Note::new(timing::ROWS_PER_BEAT, 0, NoteKind::Tap));
        let gimmick = 60.0 / 17.75 - 0.05;
        assert!((s.last_note_second().unwrap() - 4.0).abs() < 1e-9);
        // Un hold cuenta hasta su cola.
        let mut hold = Note::new(4 * timing::ROWS_PER_BEAT, 1, NoteKind::Hold);
        hold.end_row = 12 * timing::ROWS_PER_BEAT;
        s.charts[0].notes.push(hold);
        assert!((s.last_note_second().unwrap() - 6.0).abs() < 1e-9);
        // Los Edit no cuentan si la canción tiene más de un chart (como en XSanity); cada chart
        // va con su timing, así que manda el del gimmick.
        s.charts[0].set("DIFFICULTY", "Edit");
        assert!((s.last_note_second().unwrap() - gimmick).abs() < 1e-9);
        // Todos Edit: no cuenta ninguno (XSanity guarda -1).
        for c in &mut s.charts {
            c.set("DIFFICULTY", "Edit");
        }
        assert_eq!(s.last_note_second(), None);
        // Un solo chart Edit sí cuenta.
        s.charts.truncate(1);
        assert!((s.last_note_second().unwrap() - 6.0).abs() < 1e-9);
    }

    #[test]
    fn el_timing_propio_se_crea_al_editar() {
        let mut s = song_with_charts();
        assert!(s.charts[0].timing.is_none());
        s.own_timing_mut(0).unwrap().scrolls.push(timing::ScrollSeg { row: 48, ratio: 2.0 });
        // El scroll quedó sólo en el chart 0; la canción y los demás no lo tienen.
        assert_eq!(s.charts[0].timing.as_ref().unwrap().scrolls.len(), 1);
        assert!(s.timing.scrolls.is_empty());
        assert!(s.charts[1].timing.as_ref().unwrap().scrolls.is_empty());
        assert!(s.own_timing_mut(9).is_none());
    }

    #[test]
    fn offset_y_bpm_de_la_cancion_para_todos() {
        let mut s = song_with_charts();
        assert!(s.set_offset_all(0.1));
        assert!((s.timing.offset - 0.1).abs() < 1e-9);
        assert!((s.chart_timing(1).offset - 0.1).abs() < 1e-9);
        // El chart con otro offset conserva la diferencia.
        assert!((s.chart_timing(2).offset - 0.15).abs() < 1e-9);
        assert!(!s.set_offset_all(0.1));

        assert!(s.set_first_bpm_all(142.0));
        assert_eq!(s.timing.bpms[0].bpm, 142.0);
        assert_eq!(s.chart_timing(0).bpms[0].bpm, 142.0); // usa el de la canción
        assert_eq!(s.chart_timing(1).bpms[0].bpm, 142.0);
        assert_eq!(s.chart_timing(2).bpms[0].bpm, 17.75); // gimmick: no se toca
        assert!(!s.set_first_bpm_all(0.0));
    }

    #[test]
    fn write_atomic_crea_y_reemplaza_sin_dejar_temporal() {
        let dir = std::env::temp_dir().join(format!("step-charter-atomic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("cancion.ssc");
        write_atomic(&file, b"uno").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"uno");
        write_atomic(&file, b"dos, mas largo").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"dos, mas largo");
        assert!(!dir.join("cancion.ssc.tmp").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
