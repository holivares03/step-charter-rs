//! UCS (*User Custom Step*) de Andamiro: el formato de Step Edit Lite y del canal U.C.S de
//! Pump It Up (ucs.piugame.com). XSanity también carga los `.ucs` de la carpeta de la canción.
//!
//! ```text
//! :Format=1
//! :Mode=Single            Single, Double, S-Performance o D-Performance
//! :BPM=142                cada :BPM= empieza un bloque
//! :Delay=160              ms; en el primer bloque, cuándo suena la primera fila
//! :Beat=4                 beats por compás
//! :Split=2                filas por beat
//! X..M.                   . nada, X tap, M inicio de hold, H cuerpo, W final
//! ```
//!
//! En el primer bloque, `Delay` es el momento de la primera fila (lo contrario del `#OFFSET`
//! de StepMania: `Delay = -OFFSET × 1000`); en los demás es una pausa antes de su primera
//! fila (un `#DELAYS` de StepMania), como lo lee XSanity.

use super::notes::{sort_notes, Note, NoteKind};
use super::timing::{self, row_to_beat, BpmSeg, StopSeg, TimeSigSeg, TimingData, ROWS_PER_BEAT};
use super::Song;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Single,
    Double,
    SinglePerformance,
    DoublePerformance,
}

impl Mode {
    fn parse(s: &str) -> Option<Mode> {
        match s.trim().to_ascii_lowercase().as_str() {
            "single" => Some(Mode::Single),
            "double" => Some(Mode::Double),
            "s-performance" => Some(Mode::SinglePerformance),
            "d-performance" => Some(Mode::DoublePerformance),
            _ => None,
        }
    }

    pub fn cols(self) -> usize {
        match self {
            Mode::Single | Mode::SinglePerformance => 5,
            Mode::Double | Mode::DoublePerformance => 10,
        }
    }

    /// Steps type equivalente: los Performance son los `-p` de un jugador (SP y DP).
    pub fn steps_type(self) -> &'static str {
        match self {
            Mode::Single => "pump-single",
            Mode::Double => "pump-double",
            Mode::SinglePerformance => "pump-single-p",
            Mode::DoublePerformance => "pump-double-p",
        }
    }
}

/// Un bloque (*division* en Step Edit Lite): su tempo y sus filas.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub bpm: f64,
    pub delay_ms: f64,
    pub beat: i32,
    pub split: i32,
    /// Una fila por línea, con un carácter por columna (`.`, `X`, `M`, `H` o `W`).
    pub rows: Vec<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct Ucs {
    pub mode: Mode,
    pub blocks: Vec<Block>,
    /// Cosas que se ignoraron al leer (no impiden importar).
    pub warnings: Vec<String>,
}

fn number(v: &str) -> Option<f64> {
    v.trim().replace(',', ".").parse::<f64>().ok().filter(|x| x.is_finite())
}

fn integer(v: &str) -> Option<i32> {
    number(v).filter(|x| x.fract() == 0.0 && *x >= 1.0 && *x <= 10_000.0).map(|x| x as i32)
}

/// Lee un `.ucs`. Es estricto con lo que cambia las notas (el modo, el ancho de las filas, los
/// caracteres y los valores del tempo) y tolerante con lo demás: CRLF o LF, líneas vacías y
/// directivas que no son del formato oficial (como `:Speed=` o `:Noteskin=`), que se ignoran
/// con un aviso.
pub fn parse(text: &str) -> Result<Ucs, String> {
    let mut mode: Option<Mode> = None;
    let mut format_seen = false;
    let mut blocks: Vec<Block> = Vec::new();
    // El bloque actual sólo está completo cuando llegó su :Split=.
    let mut split_seen = true;
    let mut ignored: Vec<String> = Vec::new();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (i, raw) in text.lines().enumerate() {
        let n = i + 1;
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(body) = line.strip_prefix(':') {
            let (name, value) = body.split_once('=').ok_or_else(|| format!("Línea {}: falta el «=» en «{}».", n, line))?;
            let name = name.trim().to_ascii_lowercase();
            match name.as_str() {
                "format" => {
                    if value.trim() != "1" {
                        return Err(format!("Línea {}: formato UCS {} desconocido (sólo se conoce el 1).", n, value.trim()));
                    }
                    format_seen = true;
                }
                "mode" => {
                    let m = Mode::parse(value).ok_or_else(|| format!("Línea {}: modo «{}» desconocido (Single, Double, S-Performance o D-Performance).", n, value.trim()))?;
                    if mode.is_some_and(|old| old != m) {
                        return Err(format!("Línea {}: el modo cambia a mitad del archivo.", n));
                    }
                    mode = Some(m);
                }
                "bpm" => {
                    if !split_seen {
                        return Err(format!("Línea {}: al bloque anterior le falta el :Split=.", n));
                    }
                    let bpm = number(value).filter(|b| *b > 0.0).ok_or_else(|| format!("Línea {}: BPM «{}» no válido.", n, value.trim()))?;
                    blocks.push(Block { bpm, delay_ms: 0.0, beat: 4, split: 0, rows: Vec::new() });
                    split_seen = false;
                }
                "delay" | "beat" | "split" => {
                    let Some(b) = blocks.last_mut() else {
                        return Err(format!("Línea {}: «{}» antes del primer :BPM=.", n, line));
                    };
                    match name.as_str() {
                        "delay" => b.delay_ms = number(value).ok_or_else(|| format!("Línea {}: Delay «{}» no válido.", n, value.trim()))?,
                        "beat" => b.beat = integer(value).ok_or_else(|| format!("Línea {}: Beat «{}» no válido.", n, value.trim()))?,
                        _ => {
                            b.split = integer(value).ok_or_else(|| format!("Línea {}: Split «{}» no válido.", n, value.trim()))?;
                            split_seen = true;
                        }
                    }
                }
                _ => {
                    let shown = body.split('=').next().unwrap_or("").trim().to_string();
                    if !ignored.contains(&shown) {
                        ignored.push(shown);
                    }
                }
            }
            continue;
        }
        let m = mode.ok_or_else(|| format!("Línea {}: hay notas antes del :Mode=.", n))?;
        let Some(b) = blocks.last_mut() else {
            return Err(format!("Línea {}: hay notas antes del primer :BPM=.", n));
        };
        if !split_seen {
            return Err(format!("Línea {}: al bloque le falta el :Split=.", n));
        }
        if line.len() != m.cols() {
            return Err(format!("Línea {}: la fila «{}» tiene {} columnas y el modo usa {}.", n, line, line.chars().count(), m.cols()));
        }
        let row: Vec<u8> = line.bytes().map(|c| c.to_ascii_uppercase()).collect();
        if let Some(bad) = row.iter().find(|c| !matches!(c, b'.' | b'X' | b'M' | b'H' | b'W')) {
            return Err(format!("Línea {}: carácter «{}» desconocido en la fila «{}».", n, *bad as char, line));
        }
        b.rows.push(row);
    }
    let mode = mode.ok_or("Al archivo le falta el :Mode=.")?;
    if blocks.is_empty() {
        return Err("El archivo no tiene ningún bloque (:BPM=).".into());
    }
    if !split_seen {
        return Err("Al último bloque le falta el :Split=.".into());
    }
    let mut warnings = Vec::new();
    if !format_seen {
        warnings.push("Al archivo le falta el :Format=1; se leyó igual.".to_string());
    }
    if !ignored.is_empty() {
        let names: Vec<String> = ignored.iter().map(|s| format!(":{}", s)).collect();
        warnings.push(format!("Se ignoró {} (no es del formato oficial).", names.join(", ")));
    }
    Ok(Ucs { mode, blocks, warnings })
}

/// Lo que sale de un UCS para un chart: su tempo, sus notas y lo que hubo que ajustar.
#[derive(Debug, Clone)]
pub struct Imported {
    pub steps_type: &'static str,
    pub timing: TimingData,
    pub notes: Vec<Note>,
    /// Notas que no caían justo en una fila del editor (48 por beat) y se corrieron a la más
    /// cercana (pasa con Split que no divide a 48, como 5, 32 o 64).
    pub rounded: usize,
    /// Notas que quedaron en la misma fila y columna que otra (al redondear) y se juntaron.
    pub merged: usize,
    /// Holds mal formados (sin `M` o sin `W`) que se arreglaron como se pudo.
    pub broken_holds: usize,
}

impl Imported {
    /// Avisos para mostrar después de importar.
    pub fn notes_report(&self) -> Vec<String> {
        let mut v = Vec::new();
        if self.rounded > 0 {
            v.push(format!("{} notas no caían en una fila del editor (48 por beat) y se corrieron a la más cercana", self.rounded));
        }
        if self.merged > 0 {
            v.push(format!("{} notas coincidían con otra en la misma flecha y quedó una", self.merged));
        }
        if self.broken_holds > 0 {
            v.push(format!("{} holds sin inicio o sin final se arreglaron", self.broken_holds));
        }
        v
    }
}

/// Convierte el UCS en tempo y notas de StepMania. Un bloque nuevo sólo pone un cambio de BPM
/// si el BPM cambia (los Split distintos no hacen falta: el editor usa beats, no filas).
pub fn import(u: &Ucs) -> Imported {
    let mut td = TimingData { offset: -u.blocks[0].delay_ms / 1000.0, ..Default::default() };
    let rows_per_beat = ROWS_PER_BEAT as f64;
    let cols = u.mode.cols();
    let mut notes: Vec<Note> = Vec::new();
    let mut rounded = 0usize;
    let mut broken = 0usize;
    // Hold abierto en cada columna: (fila de inicio, última fila con H).
    let mut open: Vec<Option<(i32, i32)>> = vec![None; cols];
    let mut start_beat = 0.0f64;
    let mut cur_beat_sig = 4;
    let close = |notes: &mut Vec<Note>, col: usize, start: i32, end: i32| {
        if end > start {
            let mut n = Note::new(start, col as u8, NoteKind::Hold);
            n.end_row = end;
            notes.push(n);
        } else {
            notes.push(Note::new(start, col as u8, NoteKind::Tap));
        }
    };
    for (i, b) in u.blocks.iter().enumerate() {
        let start_row = (start_beat * rows_per_beat).round() as i32;
        match td.bpms.last_mut() {
            // Un bloque sin filas antes de éste: manda el BPM de éste.
            Some(last) if last.row == start_row => last.bpm = b.bpm,
            Some(last) if (last.bpm - b.bpm).abs() < 1e-9 => {}
            _ => td.bpms.push(BpmSeg { row: start_row, bpm: b.bpm }),
        }
        if i > 0 && b.delay_ms != 0.0 {
            match td.delays.last_mut() {
                Some(d) if d.row == start_row => d.seconds += b.delay_ms / 1000.0,
                _ => td.delays.push(StopSeg { row: start_row, seconds: b.delay_ms / 1000.0 }),
            }
        }
        if b.beat != cur_beat_sig {
            td.time_sigs.retain(|s| s.row != start_row);
            td.time_sigs.push(TimeSigSeg { row: start_row, num: b.beat, den: 4 });
            cur_beat_sig = b.beat;
        }
        let split = b.split as f64;
        for (j, row) in b.rows.iter().enumerate() {
            let exact = (start_beat + j as f64 / split) * rows_per_beat;
            let r = exact.round() as i32;
            let off_grid = (exact - r as f64).abs() > 1e-6;
            for (c, &ch) in row.iter().enumerate() {
                match ch {
                    b'X' => {
                        if let Some((s, e)) = open[c].take() {
                            broken += 1;
                            close(&mut notes, c, s, e);
                        }
                        notes.push(Note::new(r, c as u8, NoteKind::Tap));
                        rounded += off_grid as usize;
                    }
                    b'M' => {
                        if let Some((s, e)) = open[c].take() {
                            broken += 1;
                            close(&mut notes, c, s, e);
                        }
                        open[c] = Some((r, r));
                        rounded += off_grid as usize;
                    }
                    b'H' => match open[c].as_mut() {
                        Some(h) => h.1 = r,
                        None => {
                            broken += 1;
                            open[c] = Some((r, r));
                        }
                    },
                    b'W' => match open[c].take() {
                        Some((s, _)) => close(&mut notes, c, s, r),
                        None => {
                            broken += 1;
                            notes.push(Note::new(r, c as u8, NoteKind::Tap));
                        }
                    },
                    _ => {}
                }
            }
        }
        start_beat += b.rows.len() as f64 / split;
    }
    for (c, h) in open.iter_mut().enumerate() {
        if let Some((s, e)) = h.take() {
            broken += 1;
            close(&mut notes, c, s, e);
        }
    }
    sort_notes(&mut notes);
    let before = notes.len();
    notes.dedup_by(|a, b| a.row == b.row && a.col == b.col);
    let merged = before - notes.len();
    Imported { steps_type: u.mode.steps_type(), timing: td, notes, rounded, merged, broken_holds: broken }
}

/// ¿El tempo de un UCS importado es el mismo que el de la canción? Entonces el chart puede
/// usar el de la canción en vez de llevar uno propio. Cuenta todo lo que mueve las notas o
/// cómo se ven (los labels, ticks y combos no).
pub fn same_tempo(song: &TimingData, ucs: &TimingData) -> bool {
    let sigs = |td: &TimingData| -> Vec<(i32, i32, i32)> {
        td.time_sigs.iter().map(|s| (s.row, s.num, s.den)).filter(|&s| s != (0, 4, 4)).collect()
    };
    (song.offset - ucs.offset).abs() < 0.0005
        && song.bpms.len() == ucs.bpms.len()
        && song.bpms.iter().zip(&ucs.bpms).all(|(a, b)| a.row == b.row && (a.bpm - b.bpm).abs() < 1e-6)
        && song.delays.len() == ucs.delays.len()
        && song.delays.iter().zip(&ucs.delays).all(|(a, b)| a.row == b.row && (a.seconds - b.seconds).abs() < 1e-6)
        && song.stops.is_empty()
        && song.warps.is_empty()
        && song.fakes.is_empty()
        && song.speeds.iter().all(|s| (s.ratio - 1.0).abs() < 1e-9)
        && song.scrolls.iter().all(|s| (s.ratio - 1.0).abs() < 1e-9)
        && sigs(song) == sigs(ucs)
}

/// Tag del `.ssc` de una canción abierta desde una muestra oficial (`CS###.ucs`):
/// `#UCSSAMPLE:CS833:45:0.000000=130.000000;` = código, Delay oficial en ms y BPM oficiales.
/// Con él, el BPM queda bloqueado y al exportar se usa el Delay oficial: en la máquina suena el
/// audio oficial, así que el offset del editor sólo acomoda el audio con que se chartea (hay
/// muestras cuyo mp3 viene corrido respecto de su propio Delay).
pub const SAMPLE_TAG: &str = "UCSSAMPLE";

/// La muestra oficial de la que salió una canción (ver `SAMPLE_TAG`).
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub code: String,
    pub delay_ms: f64,
    pub bpms: Vec<BpmSeg>,
}

/// Un número sin ceros de más: 45, -120, 77.5.
fn fmt_num(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".to_string() } else { s.to_string() }
}

impl Sample {
    /// La muestra `code` (el nombre del archivo, `CS833`) con el tempo importado de su UCS.
    pub fn new(code: &str, u: &Ucs, imported: &TimingData) -> Sample {
        Sample { code: code.to_ascii_uppercase(), delay_ms: u.blocks.first().map_or(0.0, |b| b.delay_ms), bpms: imported.bpms.clone() }
    }

    pub fn from_song(song: &Song) -> Option<Sample> {
        let tag = song.header.iter().rev().find(|t| t.key() == SAMPLE_TAG)?;
        let code = tag.params.first()?.trim().to_string();
        let delay_ms = tag.params.get(1)?.trim().parse::<f64>().ok().filter(|v| v.is_finite())?;
        let bpms = timing::parse_bpms(tag.params.get(2)?);
        (!code.is_empty() && !bpms.is_empty()).then_some(Sample { code, delay_ms, bpms })
    }

    /// Los parámetros del tag.
    pub fn params(&self) -> Vec<String> {
        let bpms: Vec<String> = self.bpms.iter().map(|b| format!("{:.6}={:.6}", row_to_beat(b.row), b.bpm)).collect();
        vec![self.code.clone(), fmt_num(self.delay_ms), bpms.join(",")]
    }

    /// El `#OFFSET` que corresponde al Delay oficial.
    pub fn offset(&self) -> f64 {
        -self.delay_ms / 1000.0
    }

    /// ¿Son los BPM oficiales? (con la precisión con que se guardan).
    pub fn same_bpms(&self, bpms: &[BpmSeg]) -> bool {
        self.bpms.len() == bpms.len() && self.bpms.iter().zip(bpms).all(|(a, b)| a.row == b.row && (a.bpm - b.bpm).abs() < 1e-3)
    }

    /// El primer BPM oficial, sin ceros de más.
    pub fn bpm_text(&self) -> String {
        self.bpms.first().map_or_else(String::new, |b| fmt_num(b.bpm))
    }

    pub fn delay_text(&self) -> String {
        fmt_num(self.delay_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = ":Format=1\n:Mode=Single\n:BPM=142\n:Delay=160\n:Beat=4\n:Split=2\nX....\n.....\n..M..\n..H..\n..W..\n:BPM=284\n:Delay=0\n:Beat=4\n:Split=4\n....X\n";

    #[test]
    fn lee_una_muestra_simple() {
        let u = parse(SAMPLE).unwrap();
        assert_eq!(u.mode, Mode::Single);
        assert_eq!(u.blocks.len(), 2);
        assert!(u.warnings.is_empty());
        let im = import(&u);
        assert_eq!(im.steps_type, "pump-single");
        assert!((im.timing.offset + 0.160).abs() < 1e-9);
        // El segundo bloque empieza en el beat 2,5 (5 filas de 1/2 beat).
        assert_eq!(im.timing.bpms, vec![BpmSeg { row: 0, bpm: 142.0 }, BpmSeg { row: 120, bpm: 284.0 }]);
        assert_eq!(im.notes.len(), 3);
        assert_eq!((im.notes[0].row, im.notes[0].col, im.notes[0].kind), (0, 0, NoteKind::Tap));
        assert_eq!((im.notes[1].row, im.notes[1].end_row, im.notes[1].kind), (48, 96, NoteKind::Hold));
        assert_eq!((im.notes[2].row, im.notes[2].col), (120, 4));
        assert_eq!(im.rounded + im.merged + im.broken_holds, 0);
    }

    #[test]
    fn crlf_bom_y_directivas_extra() {
        let text = "\u{feff}:Format=1\r\n:Mode=Double\r\n:BPM=155.0\r\n:Delay=45.0\r\n:Beat=4\r\n:Split=3\r\n:Speed=0.5:0\r\n:Noteskin=1\r\n.........X\r\n";
        let u = parse(text).unwrap();
        assert_eq!(u.mode.cols(), 10);
        assert_eq!(u.blocks[0].rows.len(), 1);
        assert_eq!(u.warnings.len(), 1);
        assert!(u.warnings[0].contains(":Speed") && u.warnings[0].contains(":Noteskin"));
        let im = import(&u);
        assert_eq!(im.notes[0].col, 9);
    }

    #[test]
    fn el_mismo_bpm_no_repite_cambios_y_el_delay_es_una_pausa() {
        let text = ":Format=1\n:Mode=Single\n:BPM=170\n:Delay=-890\n:Beat=4\n:Split=1\nX....\n:BPM=170\n:Delay=250\n:Beat=3\n:Split=16\n.X...\n";
        let im = import(&parse(text).unwrap());
        assert!((im.timing.offset - 0.890).abs() < 1e-9);
        assert_eq!(im.timing.bpms.len(), 1);
        assert_eq!(im.timing.delays, vec![StopSeg { row: 48, seconds: 0.25 }]);
        assert_eq!(im.timing.time_sigs, vec![TimeSigSeg { row: 48, num: 3, den: 4 }]);
    }

    #[test]
    fn split_que_no_divide_a_48_redondea() {
        // 1/32 de beat = 1,5 filas del editor: las filas impares se corren.
        let text = ":Format=1\n:Mode=Single\n:BPM=120\n:Delay=0\n:Beat=4\n:Split=32\nX....\nX....\n.X...\n";
        let im = import(&parse(text).unwrap());
        assert_eq!(im.rounded, 1);
        assert_eq!(im.notes.iter().map(|n| n.row).collect::<Vec<_>>(), vec![0, 2, 3]);
    }

    #[test]
    fn holds_mal_formados() {
        let text = ":Format=1\n:Mode=Single\n:BPM=120\n:Delay=0\n:Beat=4\n:Split=1\nM.W..\nH....\nX....\n";
        let im = import(&parse(text).unwrap());
        // M sin W (cerrado por la X) y W sin M.
        assert_eq!(im.broken_holds, 2);
        assert_eq!(im.notes.len(), 3);
        assert_eq!((im.notes[0].kind, im.notes[0].end_row), (NoteKind::Hold, 48));
    }

    #[test]
    fn errores_con_numero_de_linea() {
        assert!(parse(":Format=1\n:Mode=Triple\n").unwrap_err().contains("Línea 2"));
        assert!(parse(":Format=1\n:Mode=Single\n:BPM=120\n:Delay=0\n:Beat=4\n:Split=4\nX...\n").unwrap_err().contains("Línea 7"));
        assert!(parse(":Format=1\n:Mode=Single\n:BPM=120\n:Delay=0\n:Beat=4\n:Split=4\nX..Z.\n").unwrap_err().contains("«Z»"));
        assert!(parse(":Format=1\n:Mode=Single\n:BPM=0\n").is_err());
        assert!(parse(":Format=1\n:Mode=Single\n:BPM=120\n:Delay=0\nX....\n").is_err());
    }

    /// Compara con la conversión del propio XSanity: al cargar un `.ucs` de la carpeta de una
    /// canción, XSanity guarda su chart en `<nombre>.ssc.ext`. Las notas deben sonar en el
    /// mismo momento. `cargo test ucs_igual_que_xsanity -- --ignored --nocapture` (carpeta en
    /// STEPCHARTER_SONGS; por defecto D:/XSanity/Songs).
    #[test]
    #[ignore]
    fn ucs_igual_que_xsanity() {
        use crate::simfile::{read_text, ssc};
        let root = std::env::var("STEPCHARTER_SONGS").unwrap_or_else(|_| "D:/XSanity/Songs".into());
        let mut stack = vec![std::path::PathBuf::from(root)];
        let mut checked = 0;
        while let Some(dir) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                if !p.extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case("ucs")) {
                    continue;
                }
                let ext = std::path::PathBuf::from(format!("{}.ssc.ext", p.with_extension("").display()));
                let Ok(ext_text) = read_text(&ext) else { continue };
                let name = p.file_name().unwrap().to_str().unwrap().to_string();
                let xs = ssc::load_str(&ext_text);
                let Some(xc) = xs.charts.iter().find(|c| c.description() == name) else { continue };
                assert!(xc.num_cols == 5 || xc.num_cols == 10);
                let im = import(&parse(&read_text(&p).unwrap()).unwrap());
                let ours_tt = im.timing.build_table();
                let xs_td = xc.timing.as_ref().unwrap_or(&xs.timing);
                let xs_tt = xs_td.build_table();
                let times = |notes: &[Note], tt: &crate::simfile::timing::TimingTable| -> Vec<(i64, u8, i64)> {
                    let mut v: Vec<(i64, u8, i64)> = notes
                        .iter()
                        .filter(|n| matches!(n.kind, NoteKind::Tap | NoteKind::Hold))
                        .map(|n| ((tt.time_at_row(n.row) * 1000.0).round() as i64, n.col, (tt.time_at_row(n.end_row) * 1000.0).round() as i64))
                        .collect();
                    v.sort();
                    v
                };
                // XSanity escribe cada compás en una sola línea (todas sus filas seguidas), así
                // que sus notas se leen aparte: N filas por compás de 4 beats; 1 tap, 2 hold, 3 cola.
                let cols = im.notes.iter().map(|n| n.col as usize + 1).max().unwrap_or(5).max(if xc.num_cols == 10 { 10 } else { 5 });
                let raw = ext_text.split(&format!("#DESCRIPTION:{};", name)).nth(1).unwrap();
                let raw = raw.split("#NOTES:").nth(1).unwrap().split(';').next().unwrap();
                let mut xs_notes: Vec<Note> = Vec::new();
                let mut open: Vec<Option<i32>> = vec![None; cols];
                for (m, measure) in raw.split(',').enumerate() {
                    let chars: Vec<u8> = measure.bytes().filter(|c| c.is_ascii_alphanumeric()).collect();
                    let n_rows = chars.len() / cols;
                    for r in 0..n_rows {
                        let row = ((4 * m) as f64 * 48.0 + r as f64 * 192.0 / n_rows as f64).round() as i32;
                        for c in 0..cols {
                            match chars[r * cols + c] {
                                b'1' => xs_notes.push(Note::new(row, c as u8, NoteKind::Tap)),
                                b'2' => open[c] = Some(row),
                                b'3' => {
                                    if let Some(s) = open[c].take() {
                                        let mut h = Note::new(s, c as u8, NoteKind::Hold);
                                        h.end_row = row;
                                        xs_notes.push(h);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                let a = times(&im.notes, &ours_tt);
                let b = times(&xs_notes, &xs_tt);
                // Las cabezas deben coincidir. Las colas pueden no hacerlo: XSanity elige
                // cuántas filas tiene cada compás de su archivo según los taps y a veces corre
                // la cola de un hold a la fila siguiente (en Igaku S21, el último hold).
                assert_eq!(a.len(), b.len(), "{}", name);
                let heads = a.iter().zip(&b).map(|(x, y)| (x.0 - y.0).abs()).max().unwrap_or(0);
                let tails: Vec<_> = a.iter().zip(&b).filter(|(x, y)| (x.2 - y.2).abs() > 1).collect();
                println!("{}: {} notas, cabezas a {} ms como mucho, {} colas distintas", p.display(), a.len(), heads, tails.len());
                for (x, y) in tails.iter().take(5) {
                    println!("  cola: nuestra {} ms, XSanity {} ms", x.2, y.2);
                }
                assert!(heads <= 1, "{}", name);
                assert!(tails.len() * 100 <= a.len(), "{}", name);
                checked += 1;
            }
        }
        println!("{} UCS comparados", checked);
    }

    #[test]
    fn mismo_tempo_que_la_cancion() {
        let im = import(&parse(SAMPLE).unwrap());
        let mut song = im.timing.clone();
        song.time_sigs.push(TimeSigSeg { row: 0, num: 4, den: 4 });
        assert!(same_tempo(&song, &im.timing));
        song.offset += 0.01;
        assert!(!same_tempo(&song, &im.timing));
    }

    #[test]
    fn muestra_oficial_en_el_ssc() {
        let u = parse(":Format=1\n:Mode=Single\n:BPM=133.3333\n:Delay=-120.000\n:Beat=4\n:Split=2\nX....\n:BPM=66.5\n:Delay=0\n:Beat=4\n:Split=2\n.X...\n").unwrap();
        let im = import(&u);
        let sample = Sample::new("cs833", &u, &im.timing);
        assert_eq!(sample.code, "CS833");
        assert!((sample.offset() - 0.120).abs() < 1e-9);
        let mut song = Song { timing: im.timing.clone(), ..Default::default() };
        song.set_params(SAMPLE_TAG, sample.params());
        assert_eq!(song.get(SAMPLE_TAG).as_deref(), Some("CS833:-120:0.000000=133.333300,0.500000=66.500000"));
        // Se guarda y se vuelve a leer igual; los BPM, con la precisión del .ssc.
        let back = super::super::ssc::load_str(&super::super::ssc::write_string(&song));
        let read = Sample::from_song(&back).unwrap();
        assert_eq!((read.code.as_str(), read.delay_text().as_str(), read.bpm_text().as_str()), ("CS833", "-120", "133.333"));
        assert!(read.same_bpms(&back.timing.bpms));
        assert!(read.same_bpms(&im.timing.bpms));
        let mut other = im.timing.bpms.clone();
        other[0].bpm = 133.5;
        assert!(!read.same_bpms(&other));
        assert!(!read.same_bpms(&im.timing.bpms[..1]));
        // Sin el tag, o con el tag a medias, no es una muestra.
        assert!(Sample::from_song(&Song::default()).is_none());
        song.set_params(SAMPLE_TAG, vec!["CS833".into(), "x".into(), "0=130".into()]);
        assert!(Sample::from_song(&song).is_none());
    }
}
