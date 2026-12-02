//! Detección automática de BPM y offset, como el *Find BPM* de *Adjust sync* en ArrowVortex
//! (`Editor/FindTempo.cpp`, `Editor/FindOnsets.cpp`).
//!
//! 1. Busca los golpes (onsets) con el método *complex domain* de aubio (el que usa ArrowVortex):
//!    cuánto se aparta cada frame del espectro de lo que predicen los dos anteriores, con el
//!    mismo selector de picos (umbral adaptativo con mediana y media).
//! 2. Prueba cada intervalo de beat entre 89 y 205 BPM: dobla las posiciones de los golpes
//!    dentro de un beat y mide cuántos caen juntos (ventana de Hamming; el contratiempo suma la
//!    mitad). Primero cada 10 muestras, normaliza con una cúbica (los intervalos largos juntan
//!    más golpes) y afina alrededor de los mejores.
//! 3. Redondea los BPM casi enteros, quita los repetidos, dobles y mitades, y deja los 3 mejores.
//! 4. Para cada BPM, el offset: la posición del beat con más golpes, o su contratiempo si ahí
//!    sube más el volumen.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

const MIN_BPM: f64 = 89.0;
const MAX_BPM: f64 = 205.0;
const INTERVAL_DELTA: usize = 10;
const INTERVAL_DOWNSAMPLE: u32 = 3;

/// Un candidato: BPM, segundo del primer beat dentro del audio analizado (de 0 a un beat) y
/// qué tan bien encaja (relativo a los demás).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoResult {
    pub bpm: f64,
    pub offset: f64,
    pub fitness: f64,
}

/// Avance y cancelación de una detección en segundo plano.
#[derive(Default)]
pub struct Progress {
    pub step: AtomicU8,
    pub cancel: AtomicBool,
}

/// Lo que se muestra de cada paso (`Progress::step`).
pub const STEPS: [&str; 6] = [
    "[1/5] Buscando los golpes",
    "[2/5] Recorriendo los intervalos",
    "[3/5] Afinando los intervalos",
    "[4/5] Eligiendo los BPM",
    "[5/5] Calculando el offset",
    "Listo",
];

/// Detecta BPM y offset de un audio mono. `None` si se canceló. Los candidatos van del mejor
/// al peor, con `fitness` sumando 1.
pub fn detect(samples: &[f32], rate: u32, progress: &Progress) -> Option<Vec<TempoResult>> {
    let set = |s: u8| progress.step.store(s, Ordering::Relaxed);
    let cancelled = || progress.cancel.load(Ordering::Relaxed);
    set(0);
    let onsets = find_onsets(samples, rate, &progress.cancel)?;
    set(1);
    let mut result = calculate_bpm(&onsets, rate, progress)?;
    if cancelled() {
        return None;
    }
    set(4);
    calculate_offsets(&mut result, &onsets, samples, rate);
    let total: f64 = result.iter().map(|t| t.fitness.max(0.0)).sum();
    if total > 0.0 {
        for t in &mut result {
            t.fitness = t.fitness.max(0.0) / total;
        }
    }
    set(5);
    Some(result)
}

// ------------------------------------------------------------------ FFT

/// FFT compleja de tamaño fijo (potencia de 2), con la tabla de giros calculada una vez.
struct Fft {
    n: usize,
    cos: Vec<f64>,
    sin: Vec<f64>,
    rev: Vec<usize>,
}

impl Fft {
    fn new(n: usize) -> Self {
        let bits = n.trailing_zeros();
        let rev = (0..n).map(|i| i.reverse_bits() >> (usize::BITS - bits)).collect();
        let (cos, sin) = (0..n / 2)
            .map(|k| {
                let a = -std::f64::consts::TAU * k as f64 / n as f64;
                (a.cos(), a.sin())
            })
            .unzip();
        Fft { n, cos, sin, rev }
    }

    fn run(&self, re: &mut [f64], im: &mut [f64]) {
        let n = self.n;
        for i in 0..n {
            let j = self.rev[i];
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let half = len / 2;
            let step = n / len;
            for start in (0..n).step_by(len) {
                for k in 0..half {
                    let (c, s) = (self.cos[k * step], self.sin[k * step]);
                    let (a, b) = (start + k, start + k + half);
                    let tr = re[b] * c - im[b] * s;
                    let ti = re[b] * s + im[b] * c;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            len <<= 1;
        }
    }
}

// ------------------------------------------------------------------ onsets

/// Un golpe: muestra donde empieza y su peso en los histogramas.
#[derive(Clone, Copy, Debug)]
struct Onset {
    pos: usize,
    strength: f64,
    /// Cuánto sube el volumen en el golpe (los fuertes, el bombo y la caja, marcan el beat).
    rise: f64,
}

const WINDOW: usize = 1024;
const HOP: usize = 256;
/// Del frame del pico de la función de golpes a la muestra del golpe: calibrado con golpes
/// sintéticos (ver las pruebas), como el `delay` de aubio.
const ONSET_LAG: f64 = 1.6 * HOP as f64;

/// Selector de picos de aubio (`aubio_peakpicker`): 1 frame antes y 5 después, filtro
/// pasa bajos de ida y vuelta, umbral = mediana + media · 0,15 (el de *complex*).
struct PeakPicker {
    keep: [f64; 7],
    peek: [f64; 3],
}

impl PeakPicker {
    const THRESHOLD: f64 = 0.15;
    const B: [f64; 3] = [0.1600, 0.3200, 0.1600];
    const A: [f64; 2] = [-0.5949, 0.2348];

    fn biquad(x: &mut [f64; 7]) {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        for v in x.iter_mut() {
            let y = Self::B[0] * *v + Self::B[1] * x1 + Self::B[2] * x2 - Self::A[0] * y1 - Self::A[1] * y2;
            x2 = x1;
            x1 = *v;
            y2 = y1;
            y1 = y;
            *v = y;
        }
    }

    /// Agrega un valor de la función de golpes; `true` si hubo un pico dos frames antes.
    fn push(&mut self, odf: f64) -> bool {
        self.keep.rotate_left(1);
        self.keep[6] = odf;
        let mut f = self.keep;
        Self::biquad(&mut f);
        f.reverse();
        Self::biquad(&mut f);
        f.reverse();
        let mean = f.iter().sum::<f64>() / 7.0;
        let mut sorted = f;
        sorted.sort_by(f64::total_cmp);
        let median = sorted[3];
        self.peek.rotate_left(1);
        self.peek[2] = f[5] - median - mean * Self::THRESHOLD;
        self.peek[1] > 0.0 && self.peek[1] > self.peek[0] && self.peek[1] > self.peek[2]
    }
}

/// Los golpes del audio (`FindOnsets` de ArrowVortex con aubio *complex*). `None` si se canceló.
fn find_onsets(samples: &[f32], rate: u32, cancel: &AtomicBool) -> Option<Vec<Onset>> {
    let fft = Fft::new(WINDOW);
    let hann: Vec<f64> = (0..WINDOW).map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / WINDOW as f64).cos()).collect();
    let bins = WINDOW / 2 + 1;
    let (mut re, mut im) = (vec![0.0f64; WINDOW], vec![0.0f64; WINDOW]);
    // Los dos espectros anteriores (para predecir la fase) y sus módulos.
    let (mut x1, mut x2) = (vec![(0.0f64, 0.0f64); bins], vec![(0.0f64, 0.0f64); bins]);
    let (mut m1, mut m2) = (vec![0.0f64; bins], vec![0.0f64; bins]);
    let mut picker = PeakPicker { keep: [0.0; 7], peek: [0.0; 3] };
    let min_gap = (0.030 * rate as f64) as usize;
    let mut out: Vec<Onset> = Vec::new();
    let mut levels: Vec<bool> = Vec::new();
    let frames = samples.len() / HOP;
    for f in 0..frames {
        if f % 2048 == 0 && cancel.load(Ordering::Relaxed) {
            return None;
        }
        let start = f * HOP;
        for i in 0..WINDOW {
            re[i] = samples.get(start + i).copied().unwrap_or(0.0) as f64 * hann[i];
            im[i] = 0.0;
        }
        // Silencio (< −70 dB en el bloque nuevo, el del final de la ventana, como en aubio):
        // ahí no hay golpes.
        let b0 = (start + WINDOW - HOP).min(samples.len());
        let block = &samples[b0..(b0 + HOP).min(samples.len())];
        let level = block.iter().map(|&s| (s as f64) * (s as f64)).sum::<f64>() / block.len().max(1) as f64;
        levels.push(10.0 * level.max(1e-30).log10() > -70.0);
        fft.run(&mut re, &mut im);
        // Desvío de cada bin respecto de la predicción: módulo anterior con la fase que sigue
        // la tendencia de las dos anteriores (2·φ₁ − φ₂), sin trigonometría: X₁²·X̄₂ / (|X₁||X₂|).
        let mut odf = 0.0;
        for k in 0..bins {
            let (a, b) = (re[k], im[k]);
            let mag = (a * a + b * b).sqrt();
            let (p, q) = x1[k];
            let (r, s) = x2[k];
            let den = m1[k] * m2[k];
            let (tr, ti) = if den > 1e-20 {
                let (sr, si) = (p * p - q * q, 2.0 * p * q);
                ((sr * r + si * s) / den, (si * r - sr * s) / den)
            } else {
                (0.0, 0.0)
            };
            odf += ((a - tr) * (a - tr) + (b - ti) * (b - ti)).sqrt();
            x2[k] = x1[k];
            m2[k] = m1[k];
            x1[k] = (a, b);
            m1[k] = mag;
        }
        if picker.push(odf) && f >= 2 && levels[f - 2] {
            let approx = (((f - 2) * HOP) as f64 + ONSET_LAG).round() as usize;
            let (pos, rise) = refine_onset(samples, approx, rate);
            if pos < samples.len() && out.last().is_none_or(|o| pos >= o.pos + min_gap) {
                out.push(Onset { pos, strength: 1.0, rise });
            }
        }
    }
    Some(out)
}

/// Afina un golpe que la función de golpes ubica a un frame (5,8 ms) de precisión: dentro de
/// ±2 frames, la muestra donde más sube el volumen (media de |x| en los 5 ms siguientes contra
/// los 5 anteriores).
fn refine_onset(samples: &[f32], approx: usize, rate: u32) -> (usize, f64) {
    let w = (0.005 * rate as f64) as usize;
    let reach = 2 * HOP;
    let lo = approx.saturating_sub(reach + w);
    let hi = (approx + reach + w).min(samples.len());
    if hi <= lo + 2 * w + 1 {
        return (approx, 0.0);
    }
    // Sumas acumuladas del tramo.
    let mut acc = Vec::with_capacity(hi - lo + 1);
    acc.push(0.0f64);
    for &s in &samples[lo..hi] {
        acc.push(acc.last().unwrap() + s.abs() as f64);
    }
    let (mut best, mut at) = (f64::MIN, approx);
    for i in (lo + w)..=(hi - w) {
        let k = i - lo;
        let rise = (acc[k + w] - acc[k]) - (acc[k] - acc[k - w]);
        if rise > best {
            best = rise;
            at = i;
        }
    }
    (at, (best / w as f64).max(0.0))
}

// ------------------------------------------------------------------ BPM

fn hamming(n: usize) -> Vec<f64> {
    let t = std::f64::consts::TAU / (n - 1) as f64;
    (0..n).map(|i| 0.54 - 0.46 * (i as f64 * t).cos()).collect()
}

/// Suma del histograma (circular, de largo `len`) bajo una ventana centrada en `pos`.
fn gap_confidence(hist: &[f64], window: &[f64], pos: usize, len: usize) -> f64 {
    let w = window.len();
    let begin = pos as isize - (w / 2) as isize;
    let mut area = 0.0;
    let mut k = 0;
    while k < w {
        let i = (begin + k as isize).rem_euclid(len as isize) as usize;
        // Tramo contiguo hasta el final del histograma o de la ventana.
        let run = (len - i).min(w - k);
        area += hist[i..i + run].iter().zip(&window[k..k + run]).map(|(h, v)| h * v).sum::<f64>();
        k += run;
    }
    area
}

/// Cómo pesa cada golpe en el histograma.
#[derive(Clone, Copy)]
enum Weight {
    Count,
    Strength,
    Rise,
}

/// Histogramas y ventana para medir intervalos (`GapData` de ArrowVortex).
struct Gaps<'a> {
    onsets: &'a [Onset],
    window: Vec<f64>,
    downsample: u32,
    hist: Vec<f64>,
    seen: Vec<bool>,
    pos: Vec<usize>,
}

impl<'a> Gaps<'a> {
    fn new(max_len: usize, downsample: u32, onsets: &'a [Onset]) -> Self {
        Gaps { onsets, window: hamming(2048 >> downsample), downsample, hist: vec![0.0; max_len + 2], seen: vec![false; max_len + 2], pos: Vec::with_capacity(onsets.len()) }
    }

    /// La mejor posición de beat (y cuánto la apoyan los golpes) para un largo de beat de
    /// `interval` muestras (fraccionario), con las posiciones reducidas `downsample` bits.
    /// `count`: cada golpe pesa 1 (para el offset).
    fn best(&mut self, interval: f64, count: bool) -> (f64, usize) {
        self.best_by(interval, if count { Weight::Count } else { Weight::Strength })
    }

    fn best_by(&mut self, interval: f64, weight: Weight) -> (f64, usize) {
        let ds = self.downsample;
        let len = ((interval.round() as usize) >> ds).max(1);
        self.hist[..len].fill(0.0);
        self.pos.clear();
        for o in self.onsets {
            let p = (((o.pos as f64) % interval) as usize >> ds).min(len - 1);
            self.hist[p] += match weight {
                Weight::Count => 1.0,
                Weight::Strength => o.strength,
                Weight::Rise => o.rise,
            };
            self.pos.push(p);
        }
        // Cada posición distinta una vez (da lo mismo que repetirla).
        let (mut best, mut at) = (0.0, 0);
        for i in 0..self.pos.len() {
            let p = self.pos[i];
            if self.seen[p] {
                continue;
            }
            self.seen[p] = true;
            let c = gap_confidence(&self.hist, &self.window, p, len) + 0.5 * gap_confidence(&self.hist, &self.window, (p + len / 2) % len, len);
            if c > best {
                best = c;
                at = p;
            }
        }
        for &p in &self.pos {
            self.seen[p] = false;
        }
        (best, at)
    }
}

/// Ajuste cúbico por mínimos cuadrados de `y` en `x` (con `x` centrado y escalado para que
/// las cuentas no pierdan precisión). Devuelve una función que lo evalúa.
fn cubic_fit(x: &[f64], y: &[f64]) -> impl Fn(f64) -> f64 {
    let n = x.len().max(1) as f64;
    let mean = x.iter().sum::<f64>() / n;
    let scale = x.iter().map(|v| (v - mean).abs()).fold(1e-9, f64::max);
    // Ecuaciones normales 4×4.
    let mut m = [[0.0f64; 5]; 4];
    for (&xv, &yv) in x.iter().zip(y) {
        let t = (xv - mean) / scale;
        let pw = [1.0, t, t * t, t * t * t];
        for r in 0..4 {
            for c in 0..4 {
                m[r][c] += pw[r] * pw[c];
            }
            m[r][4] += pw[r] * yv;
        }
    }
    // Gauss con pivote.
    for c in 0..4 {
        let p = (c..4).max_by(|&a, &b| m[a][c].abs().total_cmp(&m[b][c].abs())).unwrap_or(c);
        m.swap(c, p);
        if m[c][c].abs() < 1e-12 {
            continue;
        }
        for r in 0..4 {
            if r != c {
                let f = m[r][c] / m[c][c];
                for k in c..5 {
                    m[r][k] -= f * m[c][k];
                }
            }
        }
    }
    let coef: Vec<f64> = (0..4).map(|i| if m[i][i].abs() < 1e-12 { 0.0 } else { m[i][4] / m[i][i] }).collect();
    move |xv: f64| {
        let t = (xv - mean) / scale;
        coef[0] + coef[1] * t + coef[2] * t * t + coef[3] * t * t * t
    }
}

/// Los BPM candidatos (`CalculateBPM` de ArrowVortex).
fn calculate_bpm(onsets: &[Onset], rate: u32, progress: &Progress) -> Option<Vec<TempoResult>> {
    if onsets.len() < 2 {
        return Some(Vec::new());
    }
    let rate_f = rate as f64;
    let min_iv = (rate_f * 60.0 / MAX_BPM + 0.5) as usize;
    let max_iv = (rate_f * 60.0 / MIN_BPM + 0.5) as usize;
    let n = max_iv - min_iv;
    let to_bpm = |i: usize| rate_f * 60.0 / (i + min_iv) as f64;
    let mut fit = vec![0.0f64; n];
    let mut gaps = Gaps::new(max_iv, INTERVAL_DOWNSAMPLE, onsets);

    // Cada 10 intervalos.
    for i in (0..n).step_by(INTERVAL_DELTA) {
        if progress.cancel.load(Ordering::Relaxed) {
            return None;
        }
        fit[i] = gaps.best((min_iv + i) as f64, false).0.max(0.001);
    }
    progress.step.store(2, Ordering::Relaxed);

    // Normaliza con la cúbica que sigue la tendencia.
    let coarse: Vec<usize> = (0..n).step_by(INTERVAL_DELTA).collect();
    let xs: Vec<f64> = coarse.iter().map(|&i| (min_iv + i) as f64).collect();
    let ys: Vec<f64> = coarse.iter().map(|&i| fit[i]).collect();
    let trend = cubic_fit(&xs, &ys);
    let mut max_fit = 0.001f64;
    for &i in &coarse {
        fit[i] -= trend((min_iv + i) as f64);
        max_fit = max_fit.max(fit[i]);
    }
    let mut filled = vec![false; n];
    for &i in &coarse {
        filled[i] = true;
    }

    // Afina alrededor de los mejores.
    let mut tempo: Vec<TempoResult> = Vec::new();
    for &i in &coarse {
        if fit[i] <= max_fit * 0.4 {
            continue;
        }
        if progress.cancel.load(Ordering::Relaxed) {
            return None;
        }
        let (b, e) = (i.saturating_sub(INTERVAL_DELTA), (i + INTERVAL_DELTA).min(n));
        for j in b..e {
            if !filled[j] {
                let iv = (min_iv + j) as f64;
                fit[j] = (gaps.best(iv, false).0 - trend(iv)).max(0.1);
                filled[j] = true;
            }
        }
        let best = (b..e).max_by(|&a, &c| fit[a].total_cmp(&fit[c])).unwrap_or(i);
        tempo.push(TempoResult { bpm: to_bpm(best), offset: 0.0, fitness: fit[best] });
    }
    progress.step.store(3, Ordering::Relaxed);

    // Con la ventana fina: redondea, quita repetidos y, si los dos primeros están parejos,
    // los vuelve a medir.
    let mut fine = Gaps::new(max_iv, 0, onsets);
    let mut confidence = |bpm: f64| fine.best(rate_f * 60.0 / bpm, false).0 - trend(rate_f * 60.0 / bpm);
    tempo.sort_by(|a, b| b.fitness.total_cmp(&a.fitness));
    remove_duplicates(&mut tempo);
    for t in &mut tempo {
        let round = t.bpm.round();
        let diff = (t.bpm - round).abs();
        if diff < 0.01 {
            t.bpm = round;
        } else if diff < 0.05 && confidence(round) > confidence(t.bpm) * 0.99 {
            t.bpm = round;
        }
    }
    if tempo.len() >= 2 && tempo[0].fitness / tempo[1].fitness < 1.05 {
        for t in &mut tempo {
            t.fitness = confidence(t.bpm);
        }
        tempo.sort_by(|a, b| b.fitness.total_cmp(&a.fitness));
    }
    tempo.truncate(3);
    // Cada BPM, afinado con una ventana angosta (6 ms) sobre los golpes ya afinados: el de los
    // intervalos enteros con la ventana de 46 ms puede quedar a décimas del bueno.
    let mut sharp = Gaps::new(max_iv + 2, 0, onsets);
    sharp.window = hamming(256);
    for t in &mut tempo {
        let mut best = (sharp.best(rate_f * 60.0 / t.bpm, true).0, t.bpm);
        let mut step = 0.04;
        let mut center = t.bpm;
        // Primero de a 0,04 BPM en ±0,8 y después de a 0,005 alrededor del mejor.
        for span in [20, 8] {
            for k in -span..=span {
                let bpm = center + k as f64 * step;
                if !(MIN_BPM * 0.9..=MAX_BPM * 1.1).contains(&bpm) {
                    continue;
                }
                let c = sharp.best(rate_f * 60.0 / bpm, true).0;
                if c > best.0 {
                    best = (c, bpm);
                }
            }
            center = best.1;
            step = 0.005;
        }
        t.bpm = best.1;
        // Casi entero: entero, si encaja casi igual.
        let round = t.bpm.round();
        if (t.bpm - round).abs() < 0.05 && sharp.best(rate_f * 60.0 / round, true).0 >= best.0 * 0.97 {
            t.bpm = round;
        }
    }
    remove_duplicates(&mut tempo);
    Some(tempo)
}

/// Quita los BPM casi iguales a uno mejor, o a su doble o su mitad.
fn remove_duplicates(tempo: &mut Vec<TempoResult>) {
    let mut i = 0;
    while i < tempo.len() {
        let bpm = tempo[i].bpm;
        let mut j = tempo.len();
        while j > i + 1 {
            j -= 1;
            let v = tempo[j].bpm;
            if (v - bpm).abs().min((v - bpm * 2.0).abs()).min((v - bpm * 0.5).abs()) < 0.1 {
                tempo.remove(j);
            }
        }
        i += 1;
    }
}

// ------------------------------------------------------------------ offset

/// Cuánto sube el volumen en cada muestra (`secs` después contra `secs` antes; ArrowVortex usa
/// 50 ms).
fn slopes(samples: &[f32], rate: u32, secs: f64) -> Vec<f64> {
    let n = samples.len();
    let mut out = vec![0.0f64; n];
    let wh = ((rate as f64 * secs) as usize).max(1);
    if n < wh * 2 + 1 {
        return out;
    }
    let (mut l, mut r) = (0.0f64, 0.0f64);
    for i in 0..wh {
        l += samples[i].abs() as f64;
        r += samples[i + wh].abs() as f64;
    }
    for i in wh..n - wh {
        out[i] = ((r - l) / wh as f64).max(0.0);
        let cur = samples[i].abs() as f64;
        l += cur - samples[i - wh].abs() as f64;
        r += samples[i + wh].abs() as f64 - cur;
    }
    out
}

/// El offset de cada candidato (`CalculateOffset` y `AdjustForOffbeats` de ArrowVortex).
fn calculate_offsets(tempo: &mut [TempoResult], onsets: &[Onset], samples: &[f32], rate: u32) {
    let rate_f = rate as f64;
    let max_iv = tempo.iter().map(|t| rate_f * 60.0 / t.bpm).fold(0.0, f64::max) as usize + 1;
    let mut gaps = Gaps::new(max_iv, 0, onsets);
    gaps.window = hamming(1024);
    let sw: f64 = std::env::var("TD_SW").ok().and_then(|v| v.parse().ok()).unwrap_or(0.050);
    let slope = slopes(samples, rate, sw);
    let low = low_pass(samples, rate, 150.0);
    let slope_low = slopes(&low, rate, 0.020);
    for t in tempo.iter_mut() {
        let interval = rate_f * 60.0 / t.bpm;
        let w = if std::env::var("TD_RISE").is_ok() { Weight::Rise } else { Weight::Count };
        let offset = gaps.best_by(interval, w).1 as f64 / rate_f;
        // El beat entre las cuatro semicorcheas: donde más sube el volumen, de todo y de los
        // graves (el bombo y el bajo van en el beat; ArrowVortex sólo mira el contratiempo).
        let spb = 60.0 / t.bpm;
        let support = |slope: &[f64], o: f64| {
            let mut sum = 0.0;
            let mut p = o * rate_f;
            while (p as usize) < slope.len() {
                // El máximo cerca (±3 ms), por si el BPM no es exacto.
                let c = p as usize;
                let r = (0.003 * rate_f) as usize;
                sum += slope[c.saturating_sub(r)..(c + r + 1).min(slope.len())].iter().copied().fold(0.0, f64::max);
                p += interval;
            }
            sum
        };
        if let Ok(band) = std::env::var("TD_FOLD") {
            // Plegado de la subida de volumen sobre el beat (bins de 1 ms).
            let src: &[f64] = if band == "low" { &slope_low } else { &slope };
            let bins = (spb * 1000.0) as usize;
            let mut acc = vec![0.0f64; bins];
            for (i, v) in src.iter().enumerate().step_by(4) {
                let ph = ((i as f64 / rate_f) % spb) / spb;
                acc[((ph * bins as f64) as usize).min(bins - 1)] += v;
            }
            // Suavizado circular de ±3 ms.
            let sm: Vec<f64> = (0..bins).map(|i| (0..7).map(|k| acc[(i + bins + k - 3) % bins]).sum()).collect();
            let k = (0..bins).max_by(|&a, &b| sm[a].total_cmp(&sm[b])).unwrap_or(0);
            let fold = k as f64 / 1000.0;
            if std::env::var("TD_FOLDPICK").is_ok() {
                // Entre el offset del histograma y su contratiempo, el más cerca del plegado.
                let ob = (offset + spb / 2.0) % spb;
                let dist = |a: f64| { let d = (a - fold).rem_euclid(spb); d.min(spb - d) };
                t.offset = if dist(offset) <= dist(ob) { offset } else { ob };
            } else {
                t.offset = fold;
            }
            continue;
        }
        let mode = std::env::var("TD_PHASE").unwrap_or_default();
        let nph = if mode == "4" { 4 } else { 2 };
        let phases: Vec<f64> = (0..nph).map(|k| (offset + k as f64 * spb / nph as f64) % spb).collect();
        if mode == "none" {
            t.offset = offset;
            continue;
        }
        let all: Vec<f64> = phases.iter().map(|&o| support(&slope, o)).collect();
        let bass: Vec<f64> = phases.iter().map(|&o| support(&slope_low, o)).collect();
        let norm = |v: &[f64]| {
            let m = v.iter().copied().fold(1e-12, f64::max);
            v.iter().map(|x| x / m).collect::<Vec<f64>>()
        };
        let (all, bass) = (norm(&all), norm(&bass));
        let wb = if std::env::var("TD_BASS").is_ok() { 1.0 } else { 0.0 };
        let k = (0..nph).max_by(|&a, &b| (all[a] + wb * bass[a]).total_cmp(&(all[b] + wb * bass[b]))).unwrap_or(0);
        t.offset = phases[k];
    }
}

/// Pasa bajos de segundo orden (Butterworth) para quedarse con el bombo y el bajo.
fn low_pass(samples: &[f32], rate: u32, fc: f64) -> Vec<f32> {
    let w0 = std::f64::consts::TAU * fc / rate as f64;
    let (cs, alpha) = (w0.cos(), w0.sin() / std::f64::consts::SQRT_2);
    let a0 = 1.0 + alpha;
    let (b0, b1, b2) = ((1.0 - cs) / 2.0 / a0, (1.0 - cs) / a0, (1.0 - cs) / 2.0 / a0);
    let (a1, a2) = (-2.0 * cs / a0, (1.0 - alpha) / a0);
    let (mut x1, mut x2, mut y1, mut y2) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    samples
        .iter()
        .map(|&x| {
            let x = x as f64;
            let y = b0 * x + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
            x2 = x1;
            x1 = x;
            y2 = y1;
            y1 = y;
            y as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44100;

    /// Un bombo sintético (60 Hz que se apaga, con un clic al principio) en cada beat desde
    /// `first` segundos, y un hi-hat más suave en cada contratiempo.
    fn kick_track(bpm: f64, first: f64, secs: f64) -> Vec<f32> {
        let n = (secs * RATE as f64) as usize;
        let mut out = vec![0.0f32; n];
        let spb = 60.0 / bpm;
        let mut seed = 12345u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
        };
        let mut t = first;
        while t < secs {
            let s0 = (t * RATE as f64) as usize;
            for i in 0..(0.15 * RATE as f64) as usize {
                if s0 + i >= n {
                    break;
                }
                let x = i as f64 / RATE as f64;
                let env = (-x / 0.05).exp() as f32;
                let click = if i < 200 { noise() * 0.5 } else { 0.0 };
                out[s0 + i] += env * ((std::f64::consts::TAU * 60.0 * x).sin() as f32 * 0.8 + click);
            }
            let h0 = ((t + spb / 2.0) * RATE as f64) as usize;
            for i in 0..(0.03 * RATE as f64) as usize {
                if h0 + i >= n {
                    break;
                }
                let env = (-(i as f64) / (0.008 * RATE as f64)).exp() as f32;
                out[h0 + i] += noise() * env * 0.25;
            }
            t += spb;
        }
        out
    }

    #[test]
    fn fft_de_un_seno() {
        let fft = Fft::new(64);
        let mut re: Vec<f64> = (0..64).map(|i| (std::f64::consts::TAU * 4.0 * i as f64 / 64.0).cos()).collect();
        let mut im = vec![0.0; 64];
        fft.run(&mut re, &mut im);
        let mags: Vec<f64> = re.iter().zip(&im).map(|(a, b)| (a * a + b * b).sqrt()).collect();
        assert!((mags[4] - 32.0).abs() < 1e-9 && (mags[60] - 32.0).abs() < 1e-9);
        assert!(mags.iter().enumerate().filter(|(k, _)| *k != 4 && *k != 60).all(|(_, m)| *m < 1e-9));
    }

    #[test]
    fn golpes_donde_estan() {
        let first = 0.5;
        let track = kick_track(120.0, first, 10.0);
        let onsets = find_onsets(&track, RATE, &AtomicBool::new(false)).unwrap();
        // Los golpes de los bombos (cada 0,5 s desde 0,5) a pocos ms de donde están.
        let mut errs: Vec<f64> = Vec::new();
        for k in 0..19 {
            let t = first + k as f64 * 0.5;
            let near = onsets.iter().map(|o| o.pos as f64 / RATE as f64 - t).min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap();
            errs.push(near);
        }
        errs.sort_by(f64::total_cmp);
        let median = errs[errs.len() / 2];
        assert!(median.abs() < 0.006, "error mediano {:.4} s ({:?})", median, errs);
    }

    #[test]
    fn bpm_y_offset_de_una_pista_sintetica() {
        for (bpm, first) in [(150.0, 0.37), (128.0, 0.12), (174.0, 0.81)] {
            let track = kick_track(bpm, first, 40.0);
            let r = detect(&track, RATE, &Progress::default()).unwrap();
            assert!(!r.is_empty());
            let best = r[0];
            assert!((best.bpm - bpm).abs() < 0.05, "{bpm}: {:?}", r);
            let spb = 60.0 / bpm;
            let want = first % spb;
            let mut d = (best.offset - want).abs();
            d = d.min(spb - d);
            assert!(d < 0.010, "{bpm}: offset {:.4} en vez de {:.4}", best.offset, want);
            assert!((r.iter().map(|t| t.fitness).sum::<f64>() - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn sin_repetidos_ni_dobles() {
        let mut t = vec![
            TempoResult { bpm: 150.0, offset: 0.0, fitness: 3.0 },
            TempoResult { bpm: 150.05, offset: 0.0, fitness: 2.0 },
            TempoResult { bpm: 100.03, offset: 0.0, fitness: 1.5 },
            TempoResult { bpm: 75.0, offset: 0.0, fitness: 1.0 },
        ];
        remove_duplicates(&mut t);
        assert_eq!(t.iter().map(|t| t.bpm).collect::<Vec<_>>(), vec![150.0, 100.03]);
    }

    #[test]
    fn cubica() {
        let xs: Vec<f64> = (0..50).map(|i| 13000.0 + i as f64 * 300.0).collect();
        let ys: Vec<f64> = xs.iter().map(|x| 2.0 + 3e-4 * x - 1e-9 * x * x).collect();
        let f = cubic_fit(&xs, &ys);
        for &x in &xs {
            assert!((f(x) - (2.0 + 3e-4 * x - 1e-9 * x * x)).abs() < 1e-6);
        }
    }
}
#[cfg(test)]
mod dbg {
    use super::*;
    #[test]
    fn dbg_odf() {
        let track = tests_track();
        let fft = Fft::new(WINDOW);
        let _ = fft;
        let onsets = find_onsets(&track, 44100, &AtomicBool::new(false)).unwrap();
        eprintln!("onsets {}", onsets.len());
        // ODF values around first kick
        let mut pp = PeakPicker { keep: [0.0; 7], peek: [0.0; 3] };
        for v in [0.0, 0.0, 1.0, 5.0, 2.0, 1.0, 0.5, 0.3, 0.2, 0.1, 0.0, 0.0] { eprintln!("push {} -> {} peek {:?}", v, pp.push(v), pp.peek); }
    }
    fn tests_track() -> Vec<f32> {
        let n = 44100 * 3; let mut out = vec![0.0f32; n];
        for k in 0..6 { let s0 = 22050 * k + 10000; for i in 0..3000 { let x = i as f64 / 44100.0; out[s0 + i] += ((-x / 0.05).exp() * (std::f64::consts::TAU * 60.0 * x).sin()) as f32 * 0.8; } }
        out
    }
}
#[cfg(test)]
mod real {
    use super::*;

    /// Canciones de un solo BPM de la biblioteca: (audio, bpm, offset).
    fn library(limit: usize) -> Vec<(std::path::PathBuf, f64, f64)> {
        let mut out = Vec::new();
        for pack in ["13.XX", "16 - PHOENIX", "14 - XX", "22-PHOENIX 2", "12 - PRIME", "10 - FIESTA 2"] {
            let Ok(dirs) = std::fs::read_dir(format!("D:/XSanity/Songs/{pack}")) else { continue };
            let mut dirs: Vec<_> = dirs.flatten().map(|d| d.path()).collect();
            dirs.sort();
            let mut n = 0;
            for d in dirs {
                if n >= limit { break; }
                let Some(ssc) = std::fs::read_dir(&d).ok().and_then(|r| r.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "ssc"))) else { continue };
                let Ok(text) = std::fs::read_to_string(&ssc) else { continue };
                let tag = |k: &str| text.lines().find(|l| l.starts_with(&format!("#{k}:"))).map(|l| l[k.len() + 2..].trim_end_matches(';').trim().to_string());
                let (Some(b), Some(o), Some(m)) = (tag("BPMS"), tag("OFFSET"), tag("MUSIC")) else { continue };
                if b.contains(',') || b.is_empty() { continue; }
                let Some(bpm) = b.split('=').nth(1).and_then(|v| v.parse::<f64>().ok()) else { continue };
                let Ok(ofs) = o.parse::<f64>() else { continue };
                if !(MIN_BPM..=MAX_BPM).contains(&bpm) { continue; }
                let audio = d.join(&m);
                if !audio.exists() { continue; }
                // Los charts no pueden tener su propio timing distinto (gimmicks).
                if text.matches("#BPMS:").count() > 1 && text.split("#BPMS:").skip(2).any(|t| t.split(';').next().unwrap_or("").contains(',')) { continue; }
                out.push((audio, bpm, ofs));
                n += 1;
            }
        }
        out
    }

    #[test]
    #[ignore]
    fn real_songs() {
        let songs = library(6);
        let (mut bpm_ok, mut bpm_top3, mut ofs_ok, mut ofs_half, mut n) = (0, 0, 0, 0, 0);
        for (f, bpm, ofs) in &songs {
            let Ok(a) = crate::audio::decode_file(f) else { continue };
            let mono: Vec<f32> = a.samples.chunks(2).map(|c| (c[0] + c[1]) * 0.5).collect();
            let r = detect(&mono, a.rate, &Progress::default()).unwrap();
            n += 1;
            let Some(b) = r.first().copied() else { continue };
            let good = (b.bpm - bpm).abs() < 0.02;
            bpm_ok += good as i32;
            bpm_top3 += r.iter().any(|t| (t.bpm - bpm).abs() < 0.05) as i32;
            let spb = 60.0 / bpm;
            let want = (-ofs).rem_euclid(spb);
            let mut d = (b.offset - want).rem_euclid(spb);
            if d > spb / 2.0 { d -= spb; }
            if good {
                if d.abs() < 0.010 { ofs_ok += 1; }
                if (d.abs() - spb / 2.0).abs() < 0.010 { ofs_half += 1; }
            }
            let name = f.parent().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            eprintln!("{:<40} {:>6} → {:>7.2} {:+7.1} ms {}", name.chars().take(40).collect::<String>(), bpm, b.bpm, d * 1000.0, if good && d.abs() < 0.010 { "OK" } else { "" });
        }
        eprintln!("SUMMARY n={n} bpm_ok={bpm_ok} top3={bpm_top3} ofs_ok={ofs_ok} (de bpm_ok) half={ofs_half}");
    }
}
