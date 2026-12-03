//! Markdown sencillo para las notas de la versión (ventana *Actualizaciones*): títulos (`#`),
//! párrafos (las líneas cortadas se juntan), listas con viñetas (`-`, `*`, `+`, anidadas con dos
//! espacios), separadores (`---`), **negrita**, *cursiva*, `código` y enlaces `[texto](url)`
//! (se ve el texto). Es lo que usa `CHANGELOG.md`, de donde salen las notas de cada Release.

use egui::text::{LayoutJob, TextFormat};
use egui::{FontId, TextStyle};

/// Un bloque del texto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Block {
    /// Título con su nivel (1 = `#`, 3 = `###`).
    Heading(u8, String),
    /// Párrafo. `level`: 0 suelto, 1 en una lista, 2 en una lista dentro de otra… `bullet`: el
    /// primero de un elemento de la lista (los demás párrafos del elemento van sin viñeta).
    Para { level: usize, bullet: bool, text: String },
    /// Separador (`---`).
    Rule,
}

/// Formato de un tramo de texto.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
}

/// Separa el texto en bloques.
pub(super) fn blocks(md: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut cur: Option<Block> = None;
    // Nivel del último párrafo: un párrafo con sangría después de una línea en blanco sigue en
    // ese elemento de la lista (o en uno de afuera), nunca más adentro.
    let mut last_level = 0;
    for line in md.lines() {
        let rest = line.trim_start();
        if rest.is_empty() {
            out.extend(cur.take());
            continue;
        }
        let spaces: usize = line[..line.len() - rest.len()].chars().map(|c| if c == '\t' { 4 } else { 1 }).sum();
        let rest = rest.trim_end();
        if let Some(h) = heading(rest) {
            out.extend(cur.take());
            out.push(h);
            last_level = 0;
        } else if is_rule(rest) {
            out.extend(cur.take());
            out.push(Block::Rule);
            last_level = 0;
        } else if let Some(item) = bullet_item(rest) {
            out.extend(cur.take());
            last_level = spaces / 2 + 1;
            cur = Some(Block::Para { level: last_level, bullet: true, text: item.to_string() });
        } else if let Some(Block::Para { text, .. }) = &mut cur {
            text.push(' ');
            text.push_str(rest);
        } else {
            last_level = (spaces / 2).min(last_level);
            cur = Some(Block::Para { level: last_level, bullet: false, text: rest.to_string() });
        }
    }
    out.extend(cur.take());
    out
}

/// `### Título` → título de nivel 3.
fn heading(line: &str) -> Option<Block> {
    let level = line.chars().take_while(|&c| c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = &line[level..];
    if !rest.is_empty() && !rest.starts_with(' ') {
        return None;
    }
    Some(Block::Heading(level as u8, rest.trim().trim_end_matches('#').trim_end().to_string()))
}

/// `---`, `***` o `___` (tres o más, con espacios o sin ellos).
fn is_rule(line: &str) -> bool {
    let mut marks = line.chars().filter(|c| !c.is_whitespace());
    let Some(first) = marks.next() else { return false };
    matches!(first, '-' | '*' | '_') && marks.clone().all(|c| c == first) && marks.count() >= 2
}

/// `- texto` → `texto`.
fn bullet_item(line: &str) -> Option<&str> {
    let mut chars = line.chars();
    match (chars.next(), chars.next()) {
        (Some('-' | '*' | '+'), Some(' ')) => Some(line[2..].trim_start()),
        _ => None,
    }
}

/// `[texto](url)` → `texto`.
fn strip_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let link = after.find("](").and_then(|mid| after[mid + 2..].find(')').map(|close| (mid, mid + 2 + close)));
        match link {
            Some((mid, close)) if !after[..mid].contains('[') => {
                out.push_str(&rest[..open]);
                out.push_str(&after[..mid]);
                rest = &after[close + 1..];
            }
            _ => {
                out.push_str(&rest[..open + 1]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Separa un párrafo en tramos con su formato. Un `*` o `**` sólo abre si lo sigue algo que no
/// es un espacio y más adelante hay con qué cerrarlo (así `2 * 3` queda como está); `\*` es un
/// asterisco. Dentro de `código` no hay formato.
pub(super) fn inline(text: &str) -> Vec<(String, Style)> {
    let chars: Vec<char> = strip_links(text).chars().collect();
    let n = chars.len();
    let mut out: Vec<(String, Style)> = Vec::new();
    let mut buf = String::new();
    let mut style = Style::default();
    let flush = |buf: &mut String, out: &mut Vec<(String, Style)>, style: Style| {
        if !buf.is_empty() {
            out.push((std::mem::take(buf), style));
        }
    };
    let opens = |i: usize, len: usize| i + len < n && !chars[i + len].is_whitespace();
    let closes = |i: usize| i > 0 && !chars[i - 1].is_whitespace();
    let closer_after = |from: usize, len: usize| {
        // Un `*` que cierra no puede ser parte de un `**`.
        let single = |j: usize| chars.get(j + 1) != Some(&'*') && chars[j - 1] != '*';
        (from..n.saturating_sub(len - 1)).any(|j| chars[j..j + len].iter().all(|&c| c == '*') && closes(j) && (len == 2 || single(j)))
    };
    let mut i = 0;
    while i < n {
        let c = chars[i];
        if c == '\\' && i + 1 < n && chars[i + 1].is_ascii_punctuation() {
            buf.push(chars[i + 1]);
            i += 2;
        } else if c == '`' {
            // Código entre `n` comillas invertidas: cierra con otras `n` (así `` `x` `` muestra
            // las comillas de adentro), sin el espacio de cada lado si tiene los dos.
            let ticks = |at: usize| chars[at..].iter().take_while(|&&c| c == '`').count();
            let run = ticks(i);
            let mut j = i + run;
            let mut close = None;
            while j < n {
                if chars[j] == '`' {
                    let r = ticks(j);
                    if r == run {
                        close = Some(j);
                        break;
                    }
                    j += r;
                } else {
                    j += 1;
                }
            }
            match close {
                Some(close) => {
                    flush(&mut buf, &mut out, style);
                    let mut code: String = chars[i + run..close].iter().collect();
                    if code.len() > 2 && code.starts_with(' ') && code.ends_with(' ') && !code.trim().is_empty() {
                        code = code[1..code.len() - 1].to_string();
                    }
                    out.push((code, Style { code: true, ..style }));
                }
                None => buf.extend(std::iter::repeat_n('`', run)),
            }
            i = close.map_or(i + run, |close| close + run);
        } else if c == '*' && chars.get(i + 1) == Some(&'*') {
            if style.bold && closes(i) {
                flush(&mut buf, &mut out, style);
                style.bold = false;
            } else if !style.bold && opens(i, 2) && closer_after(i + 3, 2) {
                flush(&mut buf, &mut out, style);
                style.bold = true;
            } else {
                buf.push_str("**");
            }
            i += 2;
        } else if c == '*' {
            if style.italic && closes(i) {
                flush(&mut buf, &mut out, style);
                style.italic = false;
            } else if !style.italic && opens(i, 1) && closer_after(i + 2, 1) {
                flush(&mut buf, &mut out, style);
                style.italic = true;
            } else {
                buf.push('*');
            }
            i += 1;
        } else {
            buf.push(c);
            i += 1;
        }
    }
    flush(&mut buf, &mut out, style);
    out
}

/// Arma el texto de un bloque con su formato.
fn layout(ui: &egui::Ui, text: &str, font: FontId, strong: bool) -> LayoutJob {
    let style = ui.style();
    let body = TextStyle::Body.resolve(style).size;
    let mono = TextStyle::Monospace.resolve(style);
    let code_font = FontId::new(mono.size * font.size / body, mono.family);
    let v = ui.visuals();
    let mut job = LayoutJob::default();
    for (s, st) in inline(text) {
        let color = if strong || st.bold { v.strong_text_color() } else { v.text_color() };
        let mut f = TextFormat::simple(if st.code { code_font.clone() } else { font.clone() }, color);
        f.italics = st.italic;
        if st.code {
            f.background = v.code_bg_color;
        }
        job.append(&s, 0.0, f);
    }
    job
}

/// Dibuja el texto. Va dentro de un `ScrollArea` o de algo con ancho fijo: los párrafos se
/// cortan al ancho disponible.
pub(super) fn show(ui: &mut egui::Ui, md: &str) {
    let body = TextStyle::Body.resolve(ui.style());
    let indent = ui.spacing().indent;
    let row = ui.fonts(|f| f.row_height(&body));
    let mut prev: Option<Block> = None;
    for b in blocks(md) {
        // Aire antes de los títulos y entre párrafos; los elementos de una lista van juntos.
        let gap = match (&prev, &b) {
            (None, _) => 0.0,
            (_, Block::Heading(..)) => row * 0.8,
            (Some(Block::Heading(..)), _) | (_, Block::Rule) => 0.0,
            (_, Block::Para { bullet: true, .. }) if matches!(prev, Some(Block::Para { level: 1.., .. })) => 0.0,
            _ => row * 0.4,
        };
        ui.add_space(gap);
        match &b {
            Block::Heading(level, text) => {
                let scale = match level {
                    1 => 1.5,
                    2 => 1.3,
                    _ => 1.15,
                };
                ui.label(layout(ui, text, FontId::new(body.size * scale, body.family.clone()), true));
            }
            Block::Para { level: 0, text, .. } => {
                ui.label(layout(ui, text, body.clone(), false));
            }
            Block::Para { level, bullet, text } => {
                let job = layout(ui, text, body.clone(), false);
                ui.horizontal_top(|ui| {
                    ui.add_space(indent * (*level - 1) as f32);
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(indent, row), egui::Sense::hover());
                    if *bullet {
                        let mark = if *level == 1 { "•" } else { "◦" };
                        ui.painter().text(rect.center_top(), egui::Align2::CENTER_TOP, mark, body.clone(), ui.visuals().text_color());
                    }
                    ui.vertical(|ui| ui.label(job));
                });
            }
            Block::Rule => {
                ui.separator();
            }
        }
        prev = Some(b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn para(level: usize, bullet: bool, text: &str) -> Block {
        Block::Para { level, bullet, text: text.to_string() }
    }

    #[test]
    fn bloques_de_un_changelog() {
        let md = "Resumen de la versión,\ncortado en dos líneas.\n\n### Agregado\n- Uno, que sigue\n  en otra línea.\n- Co-op:\n  - *Ver*: todos\n    o uno.\n  - `--player N`.\n\n  El mensaje dice cuántas.\n\nOtro párrafo.\n\n---\n\nSHA-256 de `x.zip`: `abc`\n";
        assert_eq!(
            blocks(md),
            vec![
                para(0, false, "Resumen de la versión, cortado en dos líneas."),
                Block::Heading(3, "Agregado".into()),
                para(1, true, "Uno, que sigue en otra línea."),
                para(1, true, "Co-op:"),
                para(2, true, "*Ver*: todos o uno."),
                para(2, true, "`--player N`."),
                para(1, false, "El mensaje dice cuántas."),
                para(0, false, "Otro párrafo."),
                Block::Rule,
                para(0, false, "SHA-256 de `x.zip`: `abc`"),
            ]
        );
    }

    #[test]
    fn titulos_y_separadores() {
        assert_eq!(heading("# Cambios"), Some(Block::Heading(1, "Cambios".into())));
        assert_eq!(heading("## [0.7.0] - 2026-12-02 ##"), Some(Block::Heading(2, "[0.7.0] - 2026-12-02".into())));
        assert_eq!(heading("#hashtag"), None);
        assert_eq!(heading("####### siete"), None);
        assert!(is_rule("---") && is_rule("* * *") && is_rule("_____"));
        assert!(!is_rule("--") && !is_rule("-*-") && !is_rule("- uno"));
        // Un separador hecho de asteriscos no es una lista.
        assert_eq!(blocks("* * *"), vec![Block::Rule]);
    }

    /// Los tramos de `text`, para comparar con una lista de `(&str, Style)`.
    fn spans(text: &str) -> Vec<(String, Style)> {
        inline(text)
    }

    fn own(v: Vec<(&str, Style)>) -> Vec<(String, Style)> {
        v.into_iter().map(|(s, st)| (s.to_string(), st)).collect()
    }

    const PLAIN: Style = Style { bold: false, italic: false, code: false };
    const IT: Style = Style { bold: false, italic: true, code: false };
    const BOLD: Style = Style { bold: true, italic: false, code: false };
    const CODE: Style = Style { bold: false, italic: false, code: true };

    #[test]
    fn formato_dentro_del_parrafo() {
        assert_eq!(
            spans("*Tempo → Detectar BPM y offset…*, como el *Find BPM*"),
            own(vec![("Tempo → Detectar BPM y offset…", IT), (", como el ", PLAIN), ("Find BPM", IT)])
        );
        assert_eq!(
            spans("Aviso de **choques entre jugadores**: en co-op"),
            own(vec![("Aviso de ", PLAIN), ("choques entre jugadores", BOLD), (": en co-op", PLAIN)])
        );
        assert_eq!(
            spans("`--bucle` lo pone (`*` no es cursiva aquí)"),
            own(vec![("--bucle", CODE), (" lo pone (", PLAIN), ("*", CODE), (" no es cursiva aquí)", PLAIN)])
        );
        assert_eq!(spans("(`###`, `` `código` ``)"), own(vec![("(", PLAIN), ("###", CODE), (", ", PLAIN), ("`código`", CODE), (")", PLAIN)]));
        assert_eq!(
            spans("**negrita con *cursiva* adentro**"),
            own(vec![("negrita con ", BOLD), ("cursiva", Style { bold: true, italic: true, code: false }), (" adentro", BOLD)])
        );
    }

    #[test]
    fn asteriscos_sueltos_quedan_como_estan() {
        for s in ["2 * 3 = 6", "*sin cerrar", "**sin cerrar", "`sin cerrar", "*a **b"] {
            assert_eq!(spans(s), own(vec![(s, PLAIN)]), "{}", s);
        }
        assert_eq!(spans(r"un \*asterisco\*"), own(vec![("un *asterisco*", PLAIN)]));
    }

    #[test]
    fn enlaces_muestran_el_texto() {
        assert_eq!(strip_links("sigue [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y"), "sigue Keep a Changelog y");
        assert_eq!(strip_links("## [0.7.0] - 2026-12-02"), "## [0.7.0] - 2026-12-02");
        assert_eq!(strip_links("[a] y [b](u)"), "[a] y b");
    }

    /// Las notas de verdad (las secciones de `CHANGELOG.md`) no dejan `*`, `**`, `` ` `` ni `#`
    /// a la vista.
    #[test]
    fn el_changelog_no_deja_marcas() {
        let md = include_str!("../../CHANGELOG.md");
        let blocks = blocks(md);
        assert!(blocks.iter().filter(|b| matches!(b, Block::Heading(3, _))).count() >= 10);
        for b in &blocks {
            let (Block::Para { text, .. } | Block::Heading(_, text)) = b else { continue };
            assert!(!text.starts_with('#') && !text.starts_with("- "), "{}", text);
            for (s, st) in inline(text) {
                if !st.code {
                    assert!(!s.contains('*') && !s.contains('`'), "quedó una marca en «{}» de «{}»", s, text);
                }
            }
        }
    }
}
