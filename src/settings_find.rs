//! Settings search box and the per-section index of subsections.

use super::*;

/// Where a search hit leads within its section.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Jump { Top, Group(usize), Row(usize) }

#[derive(Clone, Debug)]
pub(super) struct Hit { pub title: String, pub path: String, pub sec: Sec, pub to: Jump, score: i32 }

/// Every query word must appear in `title` or `extra` (both folded); prefixes of the title rank first.
pub(super) fn score(words: &[String], title: &str, extra: &str) -> Option<i32> {
    let t = search::fold(title);
    let e = search::fold(extra);
    let mut s = 0;
    for w in words {
        let w = w.as_str();
        s += if t.starts_with(w) { 30 }
            else if t.split(|c: char| !c.is_alphanumeric()).any(|x| x.starts_with(w)) { 20 }
            else if t.contains(w) { 10 }
            else if e.contains(w) { 2 }
            else { return None };
    }
    Some(s)
}

/// Sections, subsection captions and rows matching `q`, best first (ties keep window order).
pub(super) fn find(q: &str, st: &State, wp: (usize, bool)) -> Vec<Hit> {
    let words: Vec<String> = search::fold(q).split_whitespace().map(String::from).collect();
    if words.is_empty() { return Vec::new(); }
    let mut v: Vec<Hit> = Vec::new();
    for sec in SECS {
        let sl = sec.label();
        if let Some(s) = score(&words, sl, "") { v.push(Hit { title: sl.into(), path: String::new(), sec, to: Jump::Top, score: s + 5 }); }
        let mut ri = 0;
        for (gi, (cap, rows)) in groups(sec, st.each.len(), wp).into_iter().enumerate() {
            let cap = cap.map(i18n::t);
            if let Some(c) = cap {
                if let Some(s) = score(&words, c, "") { v.push(Hit { title: c.into(), path: sl.into(), sec, to: Jump::Group(gi), score: s + 3 }); }
            }
            for r in rows {
                let (label, desc, _, _) = spec(r, st);
                if let Some(s) = (!label.is_empty()).then(|| score(&words, &label, &desc)).flatten() {
                    if !v.iter().any(|h| h.sec == sec && h.title == label) {
                        let path = cap.map(|c| format!("{sl} · {c}")).unwrap_or_else(|| sl.into());
                        v.push(Hit { title: label, path, sec, to: Jump::Row(ri), score: s });
                    }
                }
                ri += 1;
            }
        }
    }
    v.sort_by(|a, b| b.score.cmp(&a.score));
    v.truncate(80);
    v
}

pub(super) const CHIP_H: f32 = 22.0;
const CHIP_GAP: f32 = 6.0;
const CHIPS_Y: f32 = 48.0;

/// Index chips under the section title, wrapped to the pane: (rect, group index, caption). Empty with
/// fewer than two captions. The second value is where the scrolling content starts.
pub(super) fn toc(ui: &Ui, sec: Sec, n_widgets: usize, wp: (usize, bool)) -> (Vec<(D2D_RECT_F, usize, &'static str)>, f32) {
    let caps: Vec<(usize, &'static str)> = groups(sec, n_widgets, wp).into_iter().enumerate().filter_map(|(i, g)| g.0.map(|c| (i, i18n::t(c)))).collect();
    if caps.len() < 2 { return (Vec::new(), TOP); }
    let (mut x, mut y) = (X0, CHIPS_Y);
    let mut out = Vec::new();
    for (gi, c) in caps {
        let w = ui.p.width(&ui.f.small, c) + 20.0;
        if x + w > X1 && x > X0 { x = X0; y += CHIP_H + CHIP_GAP; }
        out.push((rect(x, y, x + w, y + CHIP_H), gi, c));
        x += w + CHIP_GAP;
    }
    (out, y + CHIP_H + 12.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(q: &str) -> Vec<String> { search::fold(q).split_whitespace().map(String::from).collect() }

    #[test]
    fn scoring() {
        assert!(score(&w("dock"), "Dock", "").unwrap() > score(&w("dock"), "Mostrar el Dock", "").unwrap());
        assert!(score(&w("dock"), "Mostrar el Dock", "").unwrap() > score(&w("dock"), "Algo", "en el dock").unwrap());
        // Accents and case do not matter; every word must appear
        assert!(score(&w("RELOJ segundos"), "Segundos en el reloj", "").is_some());
        assert!(score(&w("pantalla"), "Pantallas", "").is_some());
        assert!(score(&w("reloj nada"), "Segundos en el reloj", "").is_none());
    }

    #[test]
    fn finds_rows_groups_and_sections() {
        let st = State::default();
        // The caption is in the interface language (English on the GitHub runner)
        let h = find(i18n::t("Esquinas activas"), &st, (0, false));
        assert!(h.iter().any(|x| x.sec == Sec::General && matches!(x.to, Jump::Group(_))));
        let h = find("dock", &st, (0, false));
        assert_eq!(h[0].sec, Sec::Dock);
        assert_eq!(h[0].to, Jump::Top);
        assert!(find("   ", &st, (0, false)).is_empty());
        assert!(find("zzzzqqq", &st, (0, false)).is_empty());
        // Row jumps point at real rows
        for x in find("a", &st, (0, false)) {
            if let Jump::Row(r) = x.to { assert!(r < rows_of(x.sec, st.each.len(), (0, false)).len()); }
        }
    }
}
