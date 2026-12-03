//! Análisis del chart: la densidad en notas por segundo que usan el minimapa (modo densidad) y
//! las estadísticas de *Propiedades del chart* (NPS promedio y máximo, el gráfico y el stream
//! breakdown).
//!
//! Una pisada es una fila con notas que se evalúan: un salto cuenta como una sola, y no cuentan
//! las minas, los fakes, las notas especiales ni las notas dentro de warps o fakes.

use crate::simfile::notes::{Note, NoteKind};
use crate::simfile::timing::{TimingData, TimingTable, ROWS_PER_MEASURE};
use crate::simfile::Chart;

/// La nota se evalúa: no es mina, fake ni nota especial, y no está dentro de un warp o un fake.
fn judged(n: &Note, timing: &TimingData) -> bool {
    !n.fake && !matches!(n.kind, NoteKind::Mine | NoteKind::Special(_) | NoteKind::AutoKeysound) && !timing.is_unjudgable(n.row)
}

/// Medio ancho (s) de la ventana con que se mide la densidad alrededor de un momento.
const DENSITY_WINDOW_SECS: f64 = 1.0;
/// Cada cuánto (s) se mide la densidad para buscar su máximo.
const DENSITY_MAX_STEP_SECS: f64 = 0.1;

/// Momentos (s) de las pisadas del chart, en orden.
pub fn step_times(chart: &Chart, timing: &TimingData, table: &TimingTable) -> Vec<f64> {
    let mut rows: Vec<(u8, i32)> = chart.notes.iter().filter(|n| judged(n, timing)).map(|n| (n.player, n.row)).collect();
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
    /// El texto para copiar: como ArrowVortex, separado por espacios (`16 (4) 8`) o, el
    /// comprimido, todo junto (`16-8/32`).
    pub fn text(&self, compressed: bool) -> String {
        let parts: Vec<&str> = self.items.iter().map(|i| i.text.as_str()).collect();
        parts.join(if compressed { "" } else { " " })
    }
}

/// Tramos de compases del mismo tipo, del primer stream al último (los descansos del principio
/// y del final no cuentan). Cada fila con pisadas cuenta una vez, aunque sea un salto.
fn stream_runs(chart: &Chart, timing: &TimingData) -> Vec<Run> {
    let mut rows: Vec<i32> = chart.notes.iter().filter(|n| judged(n, timing)).map(|n| n.row).collect();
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

/// Stream breakdown del chart, como el de ArrowVortex:
/// - Normal: `16` = compases de 1/16, `/8/` = de 1/24 y `*4*` = de 1/32. Los descansos no se
///   escriben (ArrowVortex los pone entre paréntesis, como `(2)`), y tampoco un compás de un
///   tipo más lento que los dos de al lado (uno de 1/16 entre dos de 1/24), como en ArrowVortex.
/// - Comprimido: sólo los streams del tipo principal (el de más compases, o el más rápido si
///   empatan), que suman los de tipos más rápidos y se cuentan en ese tipo (con 1/24, cada
///   compás vale 1.5; con 1/32, 2); los descansos son `-` (hasta 4 compases), `/` (menos de 32)
///   y `|` (32 o más). Con más de 25 elementos, los streams separados por `-` se suman y llevan
///   `*`.
pub fn stream_breakdown(chart: &Chart, timing: &TimingData, compressed: bool) -> StreamBreakdown {
    let runs = stream_runs(chart, timing);
    let sum = |k: StreamKind| runs.iter().filter(|r| r.kind == k).map(Run::len).sum::<i32>();
    let (m16, m24, m32) = (sum(StreamKind::S16), sum(StreamKind::S24), sum(StreamKind::S32));
    let measures = m16 + m24 + m32;
    let span = match (runs.first(), runs.last()) {
        (Some(a), Some(b)) => b.m1 - a.m0,
        _ => 0,
    };
    let items = if compressed {
        let items = compressed_items(&runs, (m16, m24, m32));
        if items.len() > 25 {
            asteriskize(&items)
        } else {
            items
        }
    } else {
        normal_items(&runs)
    };
    StreamBreakdown {
        items,
        measures,
        measures16: (m16 as f64 + m24 as f64 * 1.5 + m32 as f64 * 2.0) as i32,
        percent: if span > 0 { measures as f64 / span as f64 * 100.0 } else { 0.0 },
    }
}

fn item(text: String, m0: i32, m1: i32) -> BreakdownItem {
    BreakdownItem { text, r0: m0 * ROWS_PER_MEASURE, r1: m1 * ROWS_PER_MEASURE }
}

fn normal_items(runs: &[Run]) -> Vec<BreakdownItem> {
    let mut out = Vec::new();
    for (i, run) in runs.iter().enumerate() {
        let n = run.len();
        let lower_than_both = i > 0 && i + 1 < runs.len() && run.kind < runs[i - 1].kind && run.kind < runs[i + 1].kind;
        if n <= 1 && lower_than_both {
            continue;
        }
        let text = match run.kind {
            StreamKind::Break => continue,
            StreamKind::S16 => n.to_string(),
            StreamKind::S24 => format!("/{}/", n),
            StreamKind::S32 => format!("*{}*", n),
        };
        out.push(item(text, run.m0, run.m1));
    }
    out
}

fn compressed_items(runs: &[Run], (m16, m24, m32): (i32, i32, i32)) -> Vec<BreakdownItem> {
    // El tipo "pensado" del chart: el más rápido, salvo que otro más lento tenga más compases.
    let mut main = runs.iter().map(|r| r.kind).max().unwrap_or(StreamKind::Break);
    if main == StreamKind::Break {
        return Vec::new();
    }
    if m24 > m32 && main > StreamKind::S24 {
        main = StreamKind::S24;
    }
    if m16 > m32 && m16 > m24 && main > StreamKind::S16 {
        main = StreamKind::S16;
    }
    let mult = match main {
        StreamKind::S24 => 1.5,
        StreamKind::S32 => 2.0,
        _ => 1.0,
    };
    let mut out = Vec::new();
    let (mut run, mut rest) = (0i32, 0i32);
    let (mut start, mut end) = (runs[0].m0, runs[0].m0);
    for r in runs {
        let n = (r.len() as f64 * mult) as i32;
        let is_stream = r.kind >= main;
        if is_stream && rest == 0 {
            run += n;
            end = r.m1;
        } else if !is_stream && run == 0 {
            rest += n;
        } else if is_stream {
            // Termina un descanso: su signo va antes del stream que empieza (si hubo uno antes).
            let sign = match rest {
                ..=4 => "-",
                5..=31 => "/",
                _ => "|",
            };
            if !out.is_empty() {
                out.push(item(sign.to_string(), start, r.m0));
            }
            (run, rest, start, end) = (n, 0, r.m0, r.m1);
        } else {
            out.push(item(run.to_string(), start, end));
            (run, rest, start) = (0, n, r.m0);
        }
    }
    if run > 0 {
        out.push(item(run.to_string(), start, end));
    }
    out
}

/// Breakdown comprimido largo: los streams separados por `-` se suman en uno con `*`.
fn asteriskize(items: &[BreakdownItem]) -> Vec<BreakdownItem> {
    let mut out = Vec::new();
    let (mut total, mut star, mut r0) = (0i32, false, 0i32);
    let push_run = |out: &mut Vec<BreakdownItem>, total: i32, star: bool, r0: i32, r1: i32| {
        out.push(BreakdownItem { text: format!("{}{}", total, if star { "*" } else { "" }), r0, r1 });
    };
    for it in items {
        match it.text.as_str() {
            "/" | "|" => {
                push_run(&mut out, total, star, r0, it.r0);
                out.push(it.clone());
                (total, star) = (0, false);
            }
            "-" => star = true,
            n => {
                if total == 0 {
                    r0 = it.r0;
                } else {
                    star = true;
                }
                total += n.parse::<i32>().unwrap_or(0);
            }
        }
    }
    if let Some(last) = items.last() {
        push_run(&mut out, total, star, r0, last.r1);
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

    fn breakdown(measures: &[usize], compressed: bool) -> StreamBreakdown {
        stream_breakdown(&chart_of(measures, false), &TimingData::default(), compressed)
    }

    #[test]
    fn breakdown_normal_sin_descansos() {
        // Descanso, 4 de 1/16, descanso de 2, 2 de 1/16, 2 de 1/24, 1 de 1/32, descanso.
        let measures = [4, 16, 16, 16, 16, 4, 4, 16, 16, 24, 24, 32, 0, 4];
        let b = breakdown(&measures, false);
        assert_eq!(b.text(false), "4 2 /2/ *1*");
        assert_eq!((b.items[0].r0, b.items[0].r1), (ROWS_PER_MEASURE, 5 * ROWS_PER_MEASURE));
        assert_eq!(b.measures, 9);
        // 6 de 1/16 + 2 de 1/24 (3) + 1 de 1/32 (2).
        assert_eq!(b.measures16, 11);
        // 9 compases de stream de los 11 que van del primer stream al final del último.
        assert!((b.percent - 900.0 / 11.0).abs() < 1e-9, "{}", b.percent);
    }

    #[test]
    fn breakdown_sin_tramos_de_un_compas_entre_otros_mas_rapidos() {
        assert_eq!(breakdown(&[16, 16, 4, 16, 16], false).text(false), "2 2");
        assert_eq!(breakdown(&[24, 16, 24], false).text(false), "/1/ /1/");
        // Los descansos no se escriben, sean del largo que sean; un stream suelto de un compás sí.
        assert_eq!(breakdown(&[16, 4, 4, 16, 4, 16], false).text(false), "1 1 1");
    }

    #[test]
    fn breakdown_cuenta_filas_no_notas() {
        // 16 filas de saltos = stream; 8 filas de saltos (16 notas) = descanso.
        let td = TimingData::default();
        assert_eq!(stream_breakdown(&chart_of(&[16, 16], true), &td, false).text(false), "2");
        assert!(stream_breakdown(&chart_of(&[8, 8], true), &td, false).items.is_empty());
        let empty = breakdown(&[], false);
        assert_eq!((empty.items.len(), empty.measures, empty.percent), (0, 0, 0.0));
        assert!(breakdown(&[4, 8, 12], true).items.is_empty());
    }

    #[test]
    fn breakdown_comprimido() {
        let s = |n: usize| std::iter::repeat_n(16usize, n);
        let rest = |n: usize| std::iter::repeat_n(4usize, n);
        let measures: Vec<usize> = s(4).chain(rest(1)).chain(s(8)).chain(rest(3)).chain(s(2)).chain(rest(6)).chain(s(1)).collect();
        assert_eq!(breakdown(&measures, false).text(false), "4 8 2 1");
        let b = breakdown(&measures, true);
        assert_eq!(b.text(true), "4-8-2/1");
        // El signo abarca el descanso: del final del stream anterior al inicio del siguiente.
        assert_eq!((b.items[1].r0, b.items[1].r1), (4 * ROWS_PER_MEASURE, 5 * ROWS_PER_MEASURE));
        // Un descanso de 32 compases o más es `|`.
        let long: Vec<usize> = s(2).chain(rest(32)).chain(s(2)).collect();
        assert_eq!(breakdown(&long, true).text(true), "2|2");
    }

    #[test]
    fn breakdown_comprimido_en_el_tipo_principal() {
        // Con 1/24 como tipo principal, cada compás vale 1.5 y un compás de 1/16 es un descanso.
        let b = breakdown(&[24, 24, 24, 24, 16, 24, 24], true);
        assert_eq!(b.text(true), "6-3");
        assert_eq!(b.measures16, 10);
        // Más compases de 1/16 que de 1/32: el principal es 1/16 y el de 1/32 se suma.
        assert_eq!(breakdown(&[32, 16, 16, 16, 16], true).text(true), "5");
    }

    #[test]
    fn breakdown_comprimido_largo_con_asteriscos() {
        // 14 streams de 2 compases con descansos de 1 (y uno de 10 en el medio): 27 elementos.
        let mut measures = Vec::new();
        for i in 0..14 {
            measures.extend([16, 16]);
            if i == 6 {
                measures.extend([4; 10]);
            } else if i < 13 {
                measures.push(4);
            }
        }
        let b = breakdown(&measures, true);
        assert_eq!(b.text(true), "14*/14*");
        let last = measures.len() as i32 * ROWS_PER_MEASURE;
        assert_eq!((b.items[2].r0, b.items[2].r1), (30 * ROWS_PER_MEASURE, last));
    }
}
