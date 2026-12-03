//! Análisis del chart: la densidad en notas por segundo que usan el minimapa (modo densidad) y
//! las estadísticas de *Propiedades del chart* (NPS promedio y máximo, y el gráfico).
//!
//! Una pisada es una fila con notas que se evalúan: un salto cuenta como una sola, y no cuentan
//! las minas, los fakes, las notas especiales ni las notas dentro de warps o fakes.

use crate::simfile::notes::NoteKind;
use crate::simfile::timing::{TimingData, TimingTable};
use crate::simfile::Chart;

/// Medio ancho (s) de la ventana con que se mide la densidad alrededor de un momento.
const DENSITY_WINDOW_SECS: f64 = 1.0;
/// Cada cuánto (s) se mide la densidad para buscar su máximo.
const DENSITY_MAX_STEP_SECS: f64 = 0.1;

/// Momentos (s) de las pisadas del chart, en orden.
pub fn step_times(chart: &Chart, timing: &TimingData, table: &TimingTable) -> Vec<f64> {
    let mut rows: Vec<(u8, i32)> = chart
        .notes
        .iter()
        .filter(|n| !n.fake && !matches!(n.kind, NoteKind::Mine | NoteKind::Special(_) | NoteKind::AutoKeysound))
        .filter(|n| !timing.is_unjudgable(n.row))
        .map(|n| (n.player, n.row))
        .collect();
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
}
