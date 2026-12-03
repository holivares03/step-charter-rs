//! Análisis del chart: la densidad en notas por segundo que usan el minimapa (modo densidad) y
//! las estadísticas de *Propiedades del chart* (NPS promedio y máximo, el gráfico y el stream
//! breakdown).
//!
//! Una pisada es una fila con notas que se evalúan: un salto cuenta como una sola, y no cuentan
//! las minas, los fakes, las notas especiales ni las notas dentro de warps o fakes. En pump
//! tampoco cuenta un hold que empieza en el mismo panel poco después de que termina otro: el panel
//! se deja apretado y el hold sale perfect sin volver a pisar.

use crate::simfile::notes::{Note, NoteKind};
use crate::simfile::style::Game;
use crate::simfile::timing::{TimingData, TimingTable, ROWS_PER_BEAT, ROWS_PER_MEASURE};
use crate::simfile::Chart;

/// La nota se evalúa: no es mina, fake ni nota especial, y no está dentro de un warp o un fake.
pub fn judged(n: &Note, timing: &TimingData) -> bool {
    !n.fake && !matches!(n.kind, NoteKind::Mine | NoteKind::Special(_) | NoteKind::AutoKeysound) && !timing.is_unjudgable(n.row)
}

/// En pump, un hold que empieza a lo más esto (filas) después de que termina otro hold en el mismo
/// panel, sin notas entre medio, no se pisa: el panel sigue apretado. Así, los holds cortos
/// repetidos en un panel (cada 1/48, o uno por beat) cuentan como una sola pisada.
const HOLD_CHAIN_MAX_GAP_ROWS: i32 = ROWS_PER_BEAT;

/// Las notas que hay que pisar, en orden: las que se evalúan, sin los holds que siguen a otro
/// hold en el mismo panel (en pump).
pub fn pressed_notes<'a>(chart: &'a Chart, timing: &TimingData) -> Vec<&'a Note> {
    let mut notes: Vec<&Note> = chart.notes.iter().filter(|n| judged(n, timing)).collect();
    notes.sort_by_key(|n| (n.row, n.player, n.col));
    if chart.style.game != Game::Pump {
        return notes;
    }
    // Por panel (jugador, columna): la fila donde termina la última nota y si era un hold.
    let mut last: std::collections::HashMap<(u8, u8), (i32, bool)> = std::collections::HashMap::new();
    notes.retain(|n| {
        let hold = n.kind == NoteKind::Hold;
        let chained = hold && last.get(&(n.player, n.col)).is_some_and(|&(end, was_hold)| was_hold && n.row - end <= HOLD_CHAIN_MAX_GAP_ROWS);
        last.insert((n.player, n.col), (n.end_row, hold));
        !chained
    });
    notes
}

/// Medio ancho (s) de la ventana con que se mide la densidad alrededor de un momento.
const DENSITY_WINDOW_SECS: f64 = 1.0;
/// Cada cuánto (s) se mide la densidad para buscar su máximo.
const DENSITY_MAX_STEP_SECS: f64 = 0.1;

/// Momentos (s) de las pisadas del chart, en orden.
pub fn step_times(chart: &Chart, timing: &TimingData, table: &TimingTable) -> Vec<f64> {
    let mut rows: Vec<(u8, i32)> = pressed_notes(chart, timing).iter().map(|n| (n.player, n.row)).collect();
    rows.sort_unstable();
    rows.dedup();
    let mut times: Vec<f64> = rows.iter().map(|&(_, r)| table.time_at_row(r)).collect();
    times.sort_by(f64::total_cmp);
    times
}

/// Notas por segundo alrededor del momento `t`: cada pisada a menos de
/// `DENSITY_WINDOW_SECS` pesa según lo cerca que esté (un triángulo), así la curva sale suave y
/// una nota por beat a 120 BPM da 2. Se mide en el tiempo: no cambia con la vista (por tiempo,
/// por filas o de juego) ni con los warps, stops o scrolls.
pub fn nps_at(times: &[f64], t: f64) -> f64 {
    let w = DENSITY_WINDOW_SECS;
    let first = times.partition_point(|&x| x <= t - w);
    times[first..].iter().take_while(|&&x| x < t + w).map(|&x| 1.0 - (x - t).abs() / w).sum::<f64>() / w
}

/// Máximo de notas por segundo y el momento (s) en que se alcanza por primera vez, medido cada
/// `DENSITY_MAX_STEP_SECS` (no depende de la vista ni del zoom del minimapa). `None` sin pisadas.
pub fn peak_nps(times: &[f64]) -> Option<(f64, f64)> {
    let (&first, &last) = (times.first()?, times.last()?);
    let n = (((last - first) / DENSITY_MAX_STEP_SECS).ceil() as usize).min(1_000_000);
    let mut best = (0.0, first);
    for i in 0..=n {
        let t = first + i as f64 * DENSITY_MAX_STEP_SECS;
        let v = nps_at(times, t);
        if v > best.0 {
            best = (v, t);
        }
    }
    Some(best)
}

/// Máximo de notas por segundo (0 sin pisadas).
pub fn max_nps(times: &[f64]) -> f64 {
    peak_nps(times).map(|(v, _)| v).unwrap_or(0.0)
}

/// Notas por segundo en promedio, de la primera a la última pisada (como ArrowVortex, un chart
/// de menos de un segundo cuenta como si durara uno).
pub fn average_nps(times: &[f64]) -> f64 {
    match (times.first(), times.last()) {
        (Some(&a), Some(&b)) => times.len() as f64 / (b - a).max(1.0),
        _ => 0.0,
    }
}

// ----------------------------------------------------------------------------------------------
// Stream breakdown, como el de ArrowVortex (la notación de ITG)
// ----------------------------------------------------------------------------------------------

/// Tipo de un compás según cuántas filas con pisadas tiene: 16 o más es stream de 1/16, 24 o más
/// de 1/24 y 32 o más de 1/32; con menos es un descanso.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum StreamKind {
    Break,
    S16,
    S24,
    S32,
}

impl StreamKind {
    fn of(rows_in_measure: usize) -> Self {
        match rows_in_measure {
            32.. => StreamKind::S32,
            24.. => StreamKind::S24,
            16.. => StreamKind::S16,
            _ => StreamKind::Break,
        }
    }
}

/// Compases seguidos del mismo tipo: de `m0` a `m1` (sin incluirlo).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    kind: StreamKind,
    m0: i32,
    m1: i32,
}

impl Run {
    fn len(&self) -> i32 {
        self.m1 - self.m0
    }
}

/// Un elemento del breakdown y las filas que abarca (de `r0` a `r1`, sin incluirla).
#[derive(Clone, Debug, PartialEq)]
pub struct BreakdownItem {
    pub text: String,
    pub r0: i32,
    pub r1: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreamBreakdown {
    pub items: Vec<BreakdownItem>,
    /// Compases de stream (de cualquier tipo).
    pub measures: i32,
    /// Compases de stream contados en 1/16: uno de 1/24 vale 1.5 y uno de 1/32, 2.
    pub measures16: i32,
    /// Qué parte (%) de lo que va del primer stream al final del último es stream.
    pub percent: f64,
}

impl StreamBreakdown {
    /// El texto para copiar, separado por espacios como en ArrowVortex (`16 (4) 8`).
    pub fn text(&self) -> String {
        let parts: Vec<&str> = self.items.iter().map(|i| i.text.as_str()).collect();
        parts.join(" ")
    }
}

/// Tramos de compases del mismo tipo, del primer stream al último (los descansos del principio
/// y del final no cuentan). Cada fila con pisadas cuenta una vez, aunque sea un salto.
fn stream_runs(chart: &Chart, timing: &TimingData) -> Vec<Run> {
    let mut rows: Vec<i32> = pressed_notes(chart, timing).iter().map(|n| n.row).collect();
    rows.sort_unstable();
    rows.dedup();
    let (Some(&first), Some(&last)) = (rows.first(), rows.last()) else { return Vec::new() };
    let (m_first, m_last) = (first.div_euclid(ROWS_PER_MEASURE), last.div_euclid(ROWS_PER_MEASURE));
    let mut counts = vec![0usize; (m_last - m_first + 1) as usize];
    for r in rows {
        counts[(r.div_euclid(ROWS_PER_MEASURE) - m_first) as usize] += 1;
    }
    let mut runs: Vec<Run> = Vec::new();
    for (i, &n) in counts.iter().enumerate() {
        let (m, kind) = (m_first + i as i32, StreamKind::of(n));
        match runs.last_mut() {
            Some(run) if run.kind == kind => run.m1 = m + 1,
            _ => runs.push(Run { kind, m0: m, m1: m + 1 }),
        }
    }
    if runs.first().is_some_and(|r| r.kind == StreamKind::Break) {
        runs.remove(0);
    }
    if runs.last().is_some_and(|r| r.kind == StreamKind::Break) {
        runs.pop();
    }
    runs
}

/// Stream breakdown del chart, con la notación de ArrowVortex: `16` = compases de 1/16, `/8/` =
/// de 1/24 y `*4*` = de 1/32. Por defecto salen sólo los streams, y como en ArrowVortex no se
/// escribe un compás de un tipo más lento que los dos de al lado (uno de 1/16 entre dos de 1/24).
/// Con `show_all` sale todo: también los descansos entre paréntesis, como `(2)`, y esos tramos de
/// un compás (ArrowVortex no escribe un descanso de un compás entre dos streams).
pub fn stream_breakdown(chart: &Chart, timing: &TimingData, show_all: bool) -> StreamBreakdown {
    let runs = stream_runs(chart, timing);
    let sum = |k: StreamKind| runs.iter().filter(|r| r.kind == k).map(Run::len).sum::<i32>();
    let (m16, m24, m32) = (sum(StreamKind::S16), sum(StreamKind::S24), sum(StreamKind::S32));
    let measures = m16 + m24 + m32;
    let span = match (runs.first(), runs.last()) {
        (Some(a), Some(b)) => b.m1 - a.m0,
        _ => 0,
    };
    StreamBreakdown {
        items: breakdown_items(&runs, show_all),
        measures,
        measures16: (m16 as f64 + m24 as f64 * 1.5 + m32 as f64 * 2.0) as i32,
        percent: if span > 0 { measures as f64 / span as f64 * 100.0 } else { 0.0 },
    }
}

fn breakdown_items(runs: &[Run], show_all: bool) -> Vec<BreakdownItem> {
    let mut out = Vec::new();
    for (i, run) in runs.iter().enumerate() {
        let n = run.len();
        let lower_than_both = i > 0 && i + 1 < runs.len() && run.kind < runs[i - 1].kind && run.kind < runs[i + 1].kind;
        if !show_all && n <= 1 && lower_than_both {
            continue;
        }
        let text = match run.kind {
            StreamKind::Break if show_all => format!("({})", n),
            StreamKind::Break => continue,
            StreamKind::S16 => n.to_string(),
            StreamKind::S24 => format!("/{}/", n),
            StreamKind::S32 => format!("*{}*", n),
        };
        out.push(BreakdownItem { text, r0: run.m0 * ROWS_PER_MEASURE, r1: run.m1 * ROWS_PER_MEASURE });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simfile::notes::Note;
    use crate::simfile::timing::{BpmSeg, WarpSeg, ROWS_PER_BEAT};

    fn chart_with(notes: Vec<Note>) -> Chart {
        let mut chart = Chart::new(*crate::simfile::style::find("pump-single").unwrap());
        chart.notes = notes;
        chart
    }

    #[test]
    fn densidad_en_notas_por_segundo_sin_picos_en_los_warps() {
        // Una nota por beat a 120 BPM = 2 notas por segundo; un warp de 4 beats en el beat 32.
        let td = TimingData {
            bpms: vec![BpmSeg { row: 0, bpm: 120.0 }],
            warps: vec![WarpSeg { row: 32 * ROWS_PER_BEAT, beats: 4.0 }],
            ..Default::default()
        };
        let table = TimingTable::new(&td);
        let chart = chart_with((0..64).map(|b| Note::new(b * ROWS_PER_BEAT, (b % 5) as u8, NoteKind::Tap)).collect());
        let times = step_times(&chart, &td, &table);
        // Las 3 notas dentro del warp (beats 33 a 35) no cuentan.
        assert_eq!(times.len(), 61);
        assert!((nps_at(&times, 5.0) - 2.0).abs() < 1e-9);
        assert!((nps_at(&times, 5.2) - 2.0).abs() < 1e-9);
        // Sin picos: el máximo es 3, donde la nota del inicio del warp y la que sigue al warp
        // caen en el mismo momento (como un salto), más las dos vecinas a medio segundo.
        let max = max_nps(&times);
        assert!((max - 3.0).abs() < 1e-9, "{}", max);
        assert_eq!(nps_at(&[], 1.0), 0.0);
        assert_eq!(max_nps(&[]), 0.0);
        assert_eq!(peak_nps(&[]), None);
    }

    #[test]
    fn un_salto_es_una_pisada_y_las_minas_y_fakes_no_cuentan() {
        let td = TimingData { bpms: vec![BpmSeg { row: 0, bpm: 120.0 }], ..Default::default() };
        let table = TimingTable::new(&td);
        let mut fake = Note::new(2 * ROWS_PER_BEAT, 0, NoteKind::Tap);
        fake.fake = true;
        let chart = chart_with(vec![
            Note::new(0, 0, NoteKind::Tap),
            Note::new(0, 4, NoteKind::Tap),
            Note::new(ROWS_PER_BEAT, 2, NoteKind::Mine),
            fake,
            Note::new(3 * ROWS_PER_BEAT, 1, NoteKind::Hold),
        ]);
        assert_eq!(step_times(&chart, &td, &table), vec![0.0, 1.5]);
    }

    #[test]
    fn en_pump_los_holds_seguidos_en_un_panel_son_una_pisada() {
        let td = TimingData { bpms: vec![BpmSeg { row: 0, bpm: 120.0 }], ..Default::default() };
        let table = TimingTable::new(&td);
        let hold = |row: i32, col: u8, len: i32| {
            let mut n = Note::new(row, col, NoteKind::Hold);
            n.end_row = row + len;
            n
        };
        let b = ROWS_PER_BEAT;
        let mut notes: Vec<Note> = (0..6).map(|i| hold(i * 4, 2, 2)).collect(); // 6 holds cortos cada 1/48
        notes.push(hold(2 * b, 2, 2)); // a más de un beat del anterior: se pisa
        notes.push(Note::new(3 * b, 2, NoteKind::Tap)); // un tap siempre se pisa
        notes.push(hold(3 * b + 12, 2, 2)); // después de un tap: se pisa
        notes.push(hold(4 * b, 2, 2)); // a menos de un beat del hold anterior: no
        notes.push(hold(4 * b, 0, 2)); // otro panel: se pisa (y es la misma fila)
        let chart = chart_with(notes.clone());
        let beats: Vec<f64> = step_times(&chart, &td, &table).iter().map(|t| t * 2.0).collect();
        assert_eq!(beats, vec![0.0, 2.0, 3.0, 3.25, 4.0]);
        // En dance (ITG) cada hold se pisa.
        let mut dance = Chart::new(*crate::simfile::style::find("dance-single").unwrap());
        dance.notes = notes.into_iter().filter(|n| n.col < 4).collect();
        assert_eq!(step_times(&dance, &td, &table).len(), 6 + 4);
        // El stream breakdown cuenta las mismas pisadas: 16 holds cortos por compás en un panel
        // no son un stream.
        let chain = chart_with((0..32).map(|i| hold(i * 12, 1, 6)).collect());
        assert!(stream_breakdown(&chain, &td, true).items.is_empty());
    }

    #[test]
    fn promedio_y_momento_del_maximo() {
        // 2 pisadas por segundo durante 10 s y luego 8 por segundo durante 2 s.
        let mut times: Vec<f64> = (0..20).map(|i| i as f64 * 0.5).collect();
        times.extend((0..16).map(|i| 10.0 + i as f64 * 0.125));
        let avg = average_nps(&times);
        assert!((avg - 36.0 / times.last().unwrap()).abs() < 1e-9, "{}", avg);
        let (peak, at) = peak_nps(&times).unwrap();
        assert!((peak - 8.0).abs() < 1e-9, "{}", peak);
        assert!((10.5..=11.5).contains(&at), "{}", at);
        // Una sola pisada: cuenta como un chart de un segundo.
        assert_eq!(average_nps(&[3.0]), 1.0);
        assert_eq!(average_nps(&[]), 0.0);
    }

    /// Chart con tantas filas parejas en cada compás como dice `measures` (divisores de 192).
    /// `jumps`: cada fila es un salto (dos notas).
    fn chart_of(measures: &[usize], jumps: bool) -> Chart {
        let mut notes = Vec::new();
        for (m, &k) in measures.iter().enumerate() {
            for j in 0..k {
                let row = m as i32 * ROWS_PER_MEASURE + j as i32 * ROWS_PER_MEASURE / k as i32;
                notes.push(Note::new(row, (j % 5) as u8, NoteKind::Tap));
                if jumps {
                    notes.push(Note::new(row, ((j + 2) % 5) as u8, NoteKind::Tap));
                }
            }
        }
        chart_with(notes)
    }

    fn breakdown(measures: &[usize], show_all: bool) -> StreamBreakdown {
        stream_breakdown(&chart_of(measures, false), &TimingData::default(), show_all)
    }

    #[test]
    fn breakdown_con_y_sin_descansos() {
        // Descanso, 4 de 1/16, descanso de 2, 2 de 1/16, 2 de 1/24, 1 de 1/32, descanso.
        let measures = [4, 16, 16, 16, 16, 4, 4, 16, 16, 24, 24, 32, 0, 4];
        let b = breakdown(&measures, false);
        assert_eq!(b.text(), "4 2 /2/ *1*");
        assert_eq!((b.items[0].r0, b.items[0].r1), (ROWS_PER_MEASURE, 5 * ROWS_PER_MEASURE));
        assert_eq!(b.measures, 9);
        // 6 de 1/16 + 2 de 1/24 (3) + 1 de 1/32 (2).
        assert_eq!(b.measures16, 11);
        // 9 compases de stream de los 11 que van del primer stream al final del último.
        assert!((b.percent - 900.0 / 11.0).abs() < 1e-9, "{}", b.percent);
        // Todo: también los descansos (sin los del principio ni los del final); los totales no
        // cambian.
        let b = breakdown(&measures, true);
        assert_eq!(b.text(), "4 (2) 2 /2/ *1*");
        assert_eq!((b.items[1].r0, b.items[1].r1), (5 * ROWS_PER_MEASURE, 7 * ROWS_PER_MEASURE));
        assert_eq!((b.measures, b.measures16), (9, 11));
    }

    #[test]
    fn breakdown_sin_tramos_de_un_compas_entre_otros_mas_rapidos() {
        // Como en ArrowVortex, sin un compás de 1/16 entre dos de 1/24; un stream suelto de un
        // compás sí sale.
        assert_eq!(breakdown(&[24, 16, 24], false).text(), "/1/ /1/");
        assert_eq!(breakdown(&[16, 4, 4, 16, 4, 16], false).text(), "1 1 1");
        // Con todo, salen también los tramos de un compás.
        assert_eq!(breakdown(&[24, 16, 24], true).text(), "/1/ 1 /1/");
        assert_eq!(breakdown(&[16, 4, 4, 16, 4, 16], true).text(), "1 (2) 1 (1) 1");
    }

    #[test]
    fn breakdown_cuenta_filas_no_notas() {
        // 16 filas de saltos = stream; 8 filas de saltos (16 notas) = descanso.
        let td = TimingData::default();
        assert_eq!(stream_breakdown(&chart_of(&[16, 16], true), &td, false).text(), "2");
        assert!(stream_breakdown(&chart_of(&[8, 8], true), &td, true).items.is_empty());
        let empty = breakdown(&[], true);
        assert_eq!((empty.items.len(), empty.measures, empty.percent), (0, 0, 0.0));
        assert!(breakdown(&[4, 8, 12], true).items.is_empty());
    }
}
