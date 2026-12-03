//! Detección automática de BPM y offset, como el *Find BPM* de *Adjust sync* en ArrowVortex
//! (`Editor/FindTempo.cpp`, `Editor/FindOnsets.cpp`).
//!
//! 1. Busca los golpes (onsets) con el método *complex domain* de aubio (el que usa ArrowVortex):
//!    cuánto se aparta cada frame del espectro (blanqueado y comprimido) de lo que predicen los
//!    dos anteriores, con el mismo selector de picos (umbral adaptativo con mediana y media).
//! 2. Prueba cada intervalo de beat entre 89 y 205 BPM: junta las posiciones de los golpes en
//!    un solo beat (el resto de dividirlas por el intervalo) y mide cuántos caen juntos (ventana de Hamming; el contratiempo suma la
//!    mitad). Primero cada 10 muestras, normaliza con una cúbica (los intervalos largos juntan
//!    más golpes) y afina alrededor de los mejores.
//! 3. Quita los repetidos, dobles y mitades, deja los 3 mejores y afina cada uno con una
//!    ventana angosta. Si el entero (o el medio) más cercano encaja casi igual, queda ese.
//! 4. Para cada BPM, el offset: la posición del beat con más golpes, o su contratiempo si ahí
//!    sube más el volumen.
//!
//! Probado con 120 canciones de un solo BPM de 8 packs oficiales (prueba `real_songs`): el BPM
//! exacto (o su doble o su mitad) en 113, y en 97 de ellas el offset en el beat, no en el
//! contratiempo. En tramos de 10 a 40 segundos acierta casi siempre.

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
}

const WINDOW: usize = 1024;
const HOP: usize = 256;
/// Del frame del pico de la función de golpes a la muestra del golpe: calibrado con golpes
/// sintéticos (ver las pruebas), como el `delay` de aubio.
const ONSET_LAG: f64 = 1.6 * HOP as f64;

/// Selector de picos de aubio (`aubio_peakpicker`): 1 frame antes y 5 después, filtro
/// pasa bajos de ida y vuelta, umbral = mediana + media · 0,15 (el de *complex*). El filtro es
/// el que usa aubio 0.4 (y con él ArrowVortex): el Butterworth `butter(2, 0.34)` quedó con un
/// solo coeficiente de retroalimentación («FIXME: broken since c9e20ca, revert for now»). Con
/// el Butterworth completo el borde de la ventana queda tan atenuado que un golpe tiene que
/// doblar lo que lo rodea para contar, y en música densa casi no se encuentran golpes.
struct PeakPicker {
    keep: [f64; 7],
    peek: [f64; 3],
}

impl PeakPicker {
    const THRESHOLD: f64 = 0.15;
    const B: [f64; 3] = [0.15998789, 0.31997577, 0.15998789];
    const A: [f64; 2] = [0.23484048, 0.0];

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
    // Blanqueo adaptativo y compresión, que aubio activa con *complex*
    // (`aubio_spectral_whitening`, `cvec_logmag`): cada bin se divide por su máximo reciente
    // (que baja −60 dB en 250 s, con piso 1e-4) y queda log(1 + x). Sin esto, en música densa
    // y comprimida casi ningún golpe sobresale del umbral.
    let decay = 0.001f64.powf(HOP as f64 / rate as f64 / 250.0);
    let mut peak = vec![0.0f64; bins];
    // Fase (como vector unitario) de los dos frames anteriores y módulo procesado del anterior.
    let (mut u1, mut u2) = (vec![(1.0f64, 0.0f64); bins], vec![(1.0f64, 0.0f64); bins]);
    let mut m1 = vec![0.0f64; bins];
    let mut picker = PeakPicker { keep: [0.0; 7], peek: [0.0; 3] };
    // Separación mínima entre golpes (el *minioi* de aubio).
    let min_gap = (0.050 * rate as f64) as usize;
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
        // Desvío de cada bin respecto de la predicción: el módulo anterior con la fase que
        // sigue la tendencia de las dos anteriores (2·φ₁ − φ₂). Sin trigonometría: con las
        // fases como vectores unitarios, la predicha es u₁²·ū₂ y cos(φ₀ − predicha) es la
        // parte real de u₀ por su conjugado.
        let mut odf = 0.0;
        for k in 0..bins {
            let (a, b) = (re[k], im[k]);
            let raw = (a * a + b * b).sqrt();
            let u0 = if raw > 1e-20 { (a / raw, b / raw) } else { (1.0, 0.0) };
            peak[k] = raw.max((decay * peak[k]).max(1e-4));
            let m0 = (raw / peak[k]).ln_1p();
            let ((p, q), (r, s)) = (u1[k], u2[k]);
            let (sr, si) = (p * p - q * q, 2.0 * p * q);
            let (pr, pi) = (sr * r + si * s, si * r - sr * s);
            let cos = u0.0 * pr + u0.1 * pi;
            odf += (m1[k] * m1[k] + m0 * m0 - 2.0 * m1[k] * m0 * cos).abs().sqrt();
            u2[k] = u1[k];
            u1[k] = u0;
            m1[k] = m0;
        }
        if picker.push(odf) && f >= 2 && levels[f - 2] {
            let approx = (((f - 2) * HOP) as f64 + ONSET_LAG).round() as usize;
            let pos = refine_onset(samples, approx, rate);
            if pos < samples.len() && out.last().is_none_or(|o| pos >= o.pos + min_gap) {
                out.push(Onset { pos, strength: 1.0 });
            }
        }
    }
    Some(out)
}

/// Afina un golpe que la función de golpes ubica a un frame (5,8 ms) de precisión: dentro de
/// ±2 frames, la muestra donde más sube el volumen (media de |x| en los 5 ms siguientes contra
/// los 5 anteriores).
fn refine_onset(samples: &[f32], approx: usize, rate: u32) -> usize {
    let w = (0.005 * rate as f64) as usize;
    let reach = 2 * HOP;
    let lo = approx.saturating_sub(reach + w);
    let hi = (approx + reach + w).min(samples.len());
    if hi <= lo + 2 * w + 1 {
        return approx;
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
    at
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
        let ds = self.downsample;
        let len = ((interval.round() as usize) >> ds).max(1);
        if len > self.hist.len() {
            self.hist.resize(len, 0.0);
            self.seen.resize(len, false);
        }
        self.hist[..len].fill(0.0);
        self.pos.clear();
        for o in self.onsets {
            let p = (((o.pos as f64) % interval) as usize >> ds).min(len - 1);
            self.hist[p] += if count { 1.0 } else { o.strength };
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
                let pivot = m[c];
                for (x, p) in m[r][c..].iter_mut().zip(&pivot[c..]) {
                    *x -= f * p;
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
        // Casi entero, o cerca y el entero encaja casi igual (`confidence` sólo se calcula si
        // hace falta).
        if diff < 0.01 || (diff < 0.05 && confidence(round) > confidence(t.bpm) * 0.99) {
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
    let mut sharp = Gaps::new(max_iv, 0, onsets);
    sharp.window = hamming(256);
    let mut mid = Gaps::new(max_iv, 0, onsets);
    mid.window = hamming(1024);
    for t in &mut tempo {
        let raw = refine_bpm(&mut sharp, rate_f, t.bpm);
        t.bpm = snap_bpm(&mut mid, rate_f, raw);
    }
    remove_duplicates(&mut tempo);
    Some(tempo)
}

/// El BPM que mejor encaja cerca de `bpm` con la ventana angosta: primero de a 0,04 en ±0,8 y
/// después de a 0,005 alrededor del mejor.
fn refine_bpm(sharp: &mut Gaps, rate_f: f64, bpm: f64) -> f64 {
    let mut best = (sharp.best(rate_f * 60.0 / bpm, true).0, bpm);
    let mut step = 0.04;
    let mut center = bpm;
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
    best.1
}

/// `bpm` llevado al entero (a ±0,2) o al medio (a ±0,1) más cercano si ahí encaja al menos un
/// 70 % de bien con una ventana de 23 ms: una deriva de centésimas no se nota en el chart y se
/// espera el BPM redondo. Con la ventana de 6 ms, 178,02 le gana a 178 aunque el chart sea de
/// 178; los BPM que de verdad no son redondos (135,5; 101,81) encajan mucho peor en el entero.
fn snap_bpm(mid: &mut Gaps, rate_f: f64, bpm: f64) -> f64 {
    let mut fit = |b: f64| mid.best(rate_f * 60.0 / b, true).0;
    let enough = fit(bpm) * 0.7;
    let int = bpm.round();
    if (bpm - int).abs() < 0.2 && fit(int) >= enough {
        return int;
    }
    let half = (bpm * 2.0).round() / 2.0;
    if (bpm - half).abs() < 0.1 && fit(half) >= enough {
        return half;
    }
    (bpm * 1000.0).round() / 1000.0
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

/// El offset de cada candidato (`CalculateOffset` y `AdjustForOffbeats` de ArrowVortex): la
/// posición del beat con más golpes, o su contratiempo si ahí sube más el volumen.
fn calculate_offsets(tempo: &mut [TempoResult], onsets: &[Onset], samples: &[f32], rate: u32) {
    let rate_f = rate as f64;
    let max_iv = tempo.iter().map(|t| rate_f * 60.0 / t.bpm).fold(0.0, f64::max) as usize + 1;
    let mut gaps = Gaps::new(max_iv, 0, onsets);
    gaps.window = hamming(1024);
    for t in tempo.iter_mut() {
        let interval = rate_f * 60.0 / t.bpm;
        let on = gaps.best(interval, true).1 as f64;
        let off = (on + interval / 2.0) % interval;
        let pick = if beat_rise(samples, off, interval, rate_f) > beat_rise(samples, on, interval, rate_f) { off } else { on };
        t.offset = pick / rate_f;
    }
}

/// Cuánto sube el volumen en los beats desde la muestra `start`, cada `interval` muestras: en
/// cada uno, la media de |x| en los 10 ms siguientes menos la de los 10 anteriores, lo más
/// alto a ±3 ms por si el BPM no es exacto. (ArrowVortex mira 50 ms; con 10 ms se acierta un
/// poco más en la biblioteca, porque cuenta el ataque de cada golpe y no lo que suena después.)
fn beat_rise(samples: &[f32], start: f64, interval: f64, rate_f: f64) -> f64 {
    let w = ((0.010 * rate_f) as usize).max(1);
    let r = (0.003 * rate_f) as usize;
    let abs = |i: usize| samples[i].abs() as f64;
    let mut total = 0.0;
    let mut p = start;
    while (p as usize) + r + w < samples.len() {
        let c = p as usize;
        p += interval;
        let lo = c.saturating_sub(r);
        if lo < w {
            continue;
        }
        let mut before: f64 = (lo - w..lo).map(abs).sum();
        let mut after: f64 = (lo..lo + w).map(abs).sum();
        let mut best = after - before;
        for i in lo..c + r {
            before += abs(i) - abs(i - w);
            after += abs(i + w) - abs(i);
            best = best.max(after - before);
        }
        total += (best / w as f64).max(0.0);
    }
    total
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

    /// Un pico de tres frames, de un 30 a un 60 % sobre una base pareja (lo normal en música
    /// densa), cuenta como golpe. Con el Butterworth completo en el selector de picos no
    /// contaba ninguno, y en las canciones muy comprimidas casi no se encontraban golpes.
    #[test]
    fn picos_moderados() {
        let shape = [130.0, 160.0, 130.0, 100.0, 100.0, 100.0, 100.0, 100.0];
        let mut picker = PeakPicker { keep: [0.0; 7], peek: [0.0; 3] };
        let found = (0..200).filter(|i| picker.push(shape[i % 8])).count();
        assert_eq!(found, 25);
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
/// Mide la detección con canciones de un solo BPM de la biblioteca de XSanity (no corre en el
/// CI): `cargo test real_songs -- --ignored --nocapture`, con `TD_PACKS` (separados por `;`) y
/// `TD_LIMIT` (canciones por pack) opcionales.
#[cfg(test)]
mod real {
    use super::*;

    /// (audio, bpm, offset) de las canciones de un solo BPM de cada pack.
    fn library(packs: &str, limit: usize) -> Vec<(std::path::PathBuf, f64, f64)> {
        let mut out = Vec::new();
        for pack in packs.split(';') {
            let Ok(dirs) = std::fs::read_dir(format!("D:/XSanity/Songs/{pack}")) else { continue };
            let mut dirs: Vec<_> = dirs.flatten().map(|d| d.path()).filter(|p| p.is_dir()).collect();
            dirs.sort();
            let mut n = 0;
            for d in dirs {
                if n >= limit {
                    break;
                }
                let Some(ssc) = std::fs::read_dir(&d).ok().and_then(|r| r.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ssc")))) else { continue };
                let Ok(bytes) = std::fs::read(&ssc) else { continue };
                let text = String::from_utf8_lossy(&bytes);
                let tag = |k: &str| text.lines().find(|l| l.starts_with(&format!("#{k}:"))).map(|l| l[k.len() + 2..].trim_end_matches(';').trim().to_string());
                let (Some(b), Some(o), Some(m)) = (tag("BPMS"), tag("OFFSET"), tag("MUSIC")) else { continue };
                let (Some(bpm), Ok(ofs)) = (b.split('=').nth(1).and_then(|v| v.parse::<f64>().ok()), o.parse::<f64>()) else { continue };
                let audio = d.join(&m);
                if b.contains(',') || !audio.exists() {
                    continue;
                }
                out.push((audio, bpm, ofs));
                n += 1;
            }
        }
        out
    }

    #[test]
    #[ignore]
    fn real_songs() {
        let packs = std::env::var("TD_PACKS").unwrap_or_else(|_| "13.XX;14.PHOENIX;22-PHOENIX 2;08.FIESTA;07.NX~NXA;06.EXCEED~ZERO;05.EXTRA~PREX 3;04.1ST~PERFECT".into());
        let limit = std::env::var("TD_LIMIT").ok().and_then(|v| v.parse().ok()).unwrap_or(15);
        let (mut n, mut exact, mut top3, mut on_beat) = (0, 0, 0, 0);
        for (f, bpm, ofs) in library(&packs, limit) {
            let Ok(a) = crate::audio::decode_file(&f) else { continue };
            let mono: Vec<f32> = a.samples.chunks(2).map(|c| (c[0] + c.get(1).copied().unwrap_or(c[0])) * 0.5).collect();
            let r = detect(&mono, a.rate, &Progress::default()).unwrap();
            n += 1;
            // Vale el mismo BPM, el doble o la mitad (el rango buscado es de 89 a 205).
            let same = |x: f64| [1.0, 2.0, 0.5].iter().any(|m| (x - bpm * m).abs() < 0.006);
            let ok = r.first().is_some_and(|t| same(t.bpm));
            exact += ok as i32;
            top3 += r.iter().any(|t| same(t.bpm)) as i32;
            // El offset, a menos de 35 ms (cada pack tiene su sesgo de unos ±25 ms).
            let mut ms = f64::NAN;
            if let Some(t) = r.first().filter(|_| ok) {
                let spb = 60.0 / t.bpm;
                ms = ((t.offset + ofs).rem_euclid(spb) + spb / 2.0).rem_euclid(spb) - spb / 2.0;
                ms *= 1000.0;
                on_beat += (ms.abs() < 35.0) as i32;
            }
            let name: String = f.parent().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().chars().take(30).collect()).unwrap_or_default();
            let found = r.iter().map(|t| format!("{:.2}", t.bpm)).collect::<Vec<_>>().join(" / ");
            eprintln!("{name:<30} {bpm:>7.2} → {found:<26} {ms:+5.0} ms");
        }
        eprintln!("{n} canciones: BPM exacto {exact}, entre los 3 {top3}, offset en el beat {on_beat} (de {exact})");
    }
}
