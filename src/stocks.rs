//! Stocks widget: price, change and sparkline per symbol, configured from Settings into widgets.ini
//! (`bolsa_*` keys). Data comes from Yahoo's public chart API, cached in `bolsa_cache.txt`.

use super::*;
use desk::{DFonts, Kind};
use deskw::{header, Widget};
use news::{approach, ez, fit, fmt_ago, now, page_dots};
use popup::Ui;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64};

const KEY: &str = "bolsa_simbolos";
const K_NAMES: &str = "bolsa_nombres";
const K_PERIOD: &str = "bolsa_periodo";
const K_VAR: &str = "bolsa_variacion";
const K_CHART: &str = "bolsa_grafica";
const K_REFRESH: &str = "bolsa_refresco";
const K_ALERTS: &str = "bolsa_alertas";
/// Maximum number of price alerts.
pub(crate) const MAX_ALERTS: usize = 20;
pub(crate) const DEFAULT_SYMBOLS: &str = "^IBEX|SAN.MC|AAPL|BTC-USD";
const RETRY: i64 = 60;
pub(crate) const MAX_SYMBOLS: usize = 12;
/// Refresh intervals offered, in minutes.
pub(crate) const REFRESH_OPTS: [u32; 3] = [1, 5, 15];

/// Chart period; the change is measured against the close before it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Period { #[default] Day, Week, Month, Year }

impl Period {
    pub const ALL: [Period; 4] = [Period::Day, Period::Week, Period::Month, Period::Year];
    pub fn key(self) -> &'static str { match self { Period::Day => "dia", Period::Week => "5dias", Period::Month => "mes", Period::Year => "ano" } }
    pub fn from_key(s: &str) -> Period { Period::ALL.into_iter().find(|p| p.key() == s.trim()).unwrap_or_default() }
    /// Spanish label, translated when drawn.
    pub fn label(self) -> &'static str { match self { Period::Day => "Día", Period::Week => "5 días", Period::Month => "Mes", Period::Year => "Año" } }
    /// Yahoo chart API `range` and `interval`.
    pub fn range_interval(self) -> (&'static str, &'static str) {
        match self { Period::Day => ("1d", "5m"), Period::Week => ("5d", "30m"), Period::Month => ("1mo", "1d"), Period::Year => ("1y", "1wk") }
    }
}

/// What is chosen in Settings → Stocks.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Cfg {
    pub syms: Vec<String>,
    /// Known (symbol, name, market), from search or quotes.
    pub names: Vec<(String, String, String)>,
    pub period: Period,
    /// Show the change as an amount (€/$) instead of %.
    pub amount: bool,
    pub chart: bool,
    pub refresh_min: u32,
    pub alerts: Vec<Alert>,
}

impl Default for Cfg { fn default() -> Self { cfg_from(|_| None) } }

/// Fires when `sym` rises above (`above`) or falls below `level`.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Alert { pub sym: String, pub above: bool, pub level: f64 }

impl Alert {
    /// Stored form: "SAN.MC>7.2".
    pub fn key(&self) -> String { format!("{}{}{}", self.sym, if self.above { '>' } else { '<' }, self.level) }
    pub fn from_key(s: &str) -> Option<Alert> {
        let s = s.trim();
        let (i, above) = s.char_indices().find_map(|(i, c)| match c { '>' => Some((i, true)), '<' => Some((i, false)), _ => None })?;
        let sym = s[..i].trim().to_uppercase();
        let level: f64 = s[i + 1..].trim().parse().ok()?;
        (valid_symbol(&sym) && level.is_finite() && level > 0.0).then_some(Alert { sym, above, level })
    }
}

/// Parses input like "SAN.MC > 7,20", "ibex sube 12.000" or "AAPL 250"; without a direction it's
/// inferred from the current price, and "11.900" is read as thousands or decimals, whichever is closer.
pub(crate) fn parse_alert(text: &str, syms: &[String], price: impl Fn(&str) -> Option<f64>) -> Result<Alert, &'static str> {
    let t = text.trim().to_lowercase();
    // Tokens, splitting off <, >, ↑ and ↓ even when glued ("SAN.MC>7")
    let mut toks: Vec<String> = Vec::new();
    let mut cur = String::new();
    for c in t.chars() {
        if "<>↑↓".contains(c) { if !cur.is_empty() { toks.push(std::mem::take(&mut cur)); } toks.push(c.to_string()); }
        else if c.is_whitespace() { if !cur.is_empty() { toks.push(std::mem::take(&mut cur)); } }
        else { cur.push(c); }
    }
    if !cur.is_empty() { toks.push(cur); }
    let Some(first) = toks.first() else { return Err("Escribe el valor y el precio") };
    let up = first.to_uppercase();
    let sym = syms.iter().find(|s| **s == up || display_symbol(s) == up).cloned().ok_or("Ese valor no está en tu lista")?;
    let mut op: Option<bool> = None;
    for k in &toks[1..] {
        match k.as_str() { ">" | "↑" | "sube" | "supera" | "above" | "over" => op = Some(true), "<" | "↓" | "baja" | "below" | "under" => op = Some(false), _ => {} }
    }
    let raw = toks.iter().skip(1).rev().find(|k| k.chars().any(|c| c.is_ascii_digit())).ok_or("Falta el precio")?;
    let raw: String = raw.chars().filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect();
    let now = price(&sym);
    let cands: Vec<f64> = match (raw.contains('.'), raw.contains(',')) {
        (true, true) => vec![raw.replace('.', "").replace(',', ".").parse().map_err(|_| "Falta el precio")?],
        (false, true) => vec![raw.replace(',', ".").parse().map_err(|_| "Falta el precio")?],
        (true, false) if raw.matches('.').count() > 1 => vec![raw.replace('.', "").parse().map_err(|_| "Falta el precio")?],
        (true, false) => {
            let d: f64 = raw.parse().map_err(|_| "Falta el precio")?;
            let after = raw.split('.').nth(1).map(str::len).unwrap_or(0);
            if after == 3 { vec![d, raw.replace('.', "").parse().unwrap_or(d)] } else { vec![d] }
        }
        _ => vec![raw.parse().map_err(|_| "Falta el precio")?],
    };
    let level = match now {
        Some(p) if p > 0.0 => cands.iter().copied().min_by(|a, b| (a / p).ln().abs().total_cmp(&(b / p).ln().abs())).unwrap_or(cands[0]),
        _ => cands[0],
    };
    if !(level.is_finite() && level > 0.0) { return Err("Falta el precio"); }
    let above = match (op, now) { (Some(a), _) => a, (None, Some(p)) => level > p, (None, None) => return Err("Di si sube (>) o baja (<)") };
    Ok(Alert { sym, above, level })
}

/// Re-arm margin: the price must move 0.25 % back past the level, or a price hovering on it would
/// fire repeatedly.
const HYST: f64 = 0.0025;

/// One alert step with a new price: (armed, fire). `armed` is None the first time; if already past
/// the level it waits for a crossing. Fires once per crossing and re-arms past `HYST`.
pub(crate) fn alert_step(a: &Alert, armed: Option<bool>, price: f64) -> (bool, bool) {
    let hit = if a.above { price >= a.level } else { price <= a.level };
    let back = if a.above { price < a.level * (1.0 - HYST) } else { price > a.level * (1.0 + HYST) };
    match armed {
        None => (!hit, false),
        Some(true) => if hit { (false, true) } else { (true, false) },
        Some(false) => (back, false),
    }
}

/// Last alert text and symbol (for the island and to open it on click).
pub(crate) static ALERT_NOTE: Mutex<String> = Mutex::new(String::new());
pub(crate) static ALERT_SYM: Mutex<String> = Mutex::new(String::new());
/// Per-alert state, keyed by `Alert::key`.
static ARMED: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);

/// Runs new quotes through the alerts and shows crossed ones on the island.
fn check_alerts(c: &Cfg, qs: &[Quote]) {
    let mut g = ARMED.lock().unwrap();
    let m = g.get_or_insert_with(HashMap::new);
    m.retain(|k, _| c.alerts.iter().any(|a| a.key() == *k));
    let mut fired: Option<(Alert, f64, String)> = None;
    for a in &c.alerts {
        let Some(q) = qs.iter().find(|q| q.sym == a.sym).filter(|q| q.price > 0.0) else { continue };
        let (armed, fire) = alert_step(a, m.get(&a.key()).copied(), q.price);
        m.insert(a.key(), armed);
        if fire && fired.is_none() { fired = Some((a.clone(), q.price, fmt_price(q, i18n::en()))); }
    }
    drop(g);
    if let Some((a, _, now)) = fired {
        let en = i18n::en();
        let q = qs.iter().find(|q| q.sym == a.sym);
        let level = q.map(|q| fmt_price(&Quote { price: a.level, ..q.clone() }, en)).unwrap_or_else(|| fmt_num(a.level, 2, en));
        let what = if a.above { i18n::tf("{} sube de {}", &[&display_symbol(&a.sym), &level]) } else { i18n::tf("{} baja de {}", &[&display_symbol(&a.sym), &level]) };
        *ALERT_NOTE.lock().unwrap() = format!("{what} · {now}");
        *ALERT_SYM.lock().unwrap() = a.sym.clone();
        live::show(live::Hud::Stock(a.above), 7000);
    }
}

/// Opens the last alert's quote page (clicking the island notice).
pub(crate) fn open_alert() {
    let s = ALERT_SYM.lock().unwrap().clone();
    if valid_symbol(&s) { sys::open(&quote_page(&s)); }
}

/// Builds the config from widgets.ini values (`get` returns a key's value).
pub(crate) fn cfg_from(get: impl Fn(&str) -> Option<String>) -> Cfg {
    let names = get(K_NAMES).unwrap_or_default().split('|').filter_map(|e| {
        let mut p = e.split('~');
        let s = p.next()?.trim().to_uppercase();
        (!s.is_empty()).then(|| (s, p.next().unwrap_or("").trim().to_string(), p.next().unwrap_or("").trim().to_string()))
    }).collect();
    Cfg {
        syms: symbols_from(get(KEY).as_deref()),
        names,
        period: Period::from_key(&get(K_PERIOD).unwrap_or_default()),
        amount: get(K_VAR).is_some_and(|v| v.trim() == "importe"),
        chart: get(K_CHART).is_none_or(|v| v.trim() != "0"),
        refresh_min: get(K_REFRESH).and_then(|v| v.trim().parse().ok()).filter(|m| REFRESH_OPTS.contains(m)).unwrap_or(5),
        alerts: {
            let mut v: Vec<Alert> = Vec::new();
            for a in get(K_ALERTS).unwrap_or_default().split('|').filter_map(Alert::from_key) { if !v.contains(&a) { v.push(a); } }
            v.truncate(MAX_ALERTS);
            v
        },
    }
}

/// Key/value pairs stored in widgets.ini.
pub(crate) fn cfg_pairs(c: &Cfg) -> Vec<(&'static str, String)> {
    let clean = |s: &str| s.replace(['|', '~', '\n', '\r', '\t'], " ").trim().to_string();
    // Only names of symbols still in the list
    let names: Vec<String> = c.names.iter().filter(|n| c.syms.contains(&n.0)).map(|(s, n, m)| format!("{s}~{}~{}", clean(n), clean(m))).collect();
    vec![
        (KEY, c.syms.join("|")),
        (K_NAMES, names.join("|")),
        (K_PERIOD, c.period.key().to_string()),
        (K_VAR, if c.amount { "importe" } else { "pct" }.to_string()),
        (K_CHART, if c.chart { "1" } else { "0" }.to_string()),
        (K_REFRESH, c.refresh_min.to_string()),
        // Only alerts for symbols still in the list
        (K_ALERTS, c.alerts.iter().filter(|a| c.syms.contains(&a.sym)).map(Alert::key).collect::<Vec<_>>().join("|")),
    ]
}

static CFG: Mutex<Option<Cfg>> = Mutex::new(None);
/// Bumped on every config change (watched by the widget and the thread).
static CFG_VER: AtomicU64 = AtomicU64::new(1);

/// Current config (read from widgets.ini the first time).
pub(crate) fn cfg() -> Cfg {
    let mut g = CFG.lock().unwrap();
    g.get_or_insert_with(|| cfg_from(desk::ini_value)).clone()
}
pub(crate) fn cfg_ver() -> u64 { CFG_VER.load(Ordering::Relaxed) }

/// Saves and applies the config immediately (the thread refetches if needed).
pub(crate) fn set_cfg(c: Cfg) {
    for (k, v) in cfg_pairs(&c) { desk::set_ini_value(k, &v); }
    *CFG.lock().unwrap() = Some(c);
    CFG_VER.fetch_add(1, Ordering::Relaxed);
    FORCE.store(true, Ordering::Relaxed);
    if sys::demo() { demo_fill(); }
}

/// Rereads widgets.ini in case it was edited by hand. true if anything changed.
fn reload_cfg() -> bool {
    let n = cfg_from(desk::ini_value);
    let mut g = CFG.lock().unwrap();
    if g.as_ref() == Some(&n) { return false; }
    *g = Some(n);
    CFG_VER.fetch_add(1, Ordering::Relaxed);
    true
}

/// Market guessed from the symbol's shape when search didn't provide it ("SAN.MC" → Madrid).
pub(crate) fn market_of(sym: &str) -> &'static str {
    let s = sym.to_uppercase();
    if s.starts_with('^') { return "Índice"; }
    if s.ends_with("=X") { return "Divisa"; }
    if s.ends_with("=F") { return "Futuro"; }
    if ["-USD", "-EUR", "-GBP", "-USDT", "-BTC", "-ETH", "-JPY"].iter().any(|x| s.ends_with(x)) { return "Cripto"; }
    match s.rsplit_once('.').map(|(_, x)| x) {
        Some("MC") => "Madrid", Some("PA") => "París", Some("DE") | Some("F") => "Fráncfort", Some("L") => "Londres",
        Some("MI") => "Milán", Some("AS") => "Ámsterdam", Some("LS") => "Lisboa", Some("SW") => "Suiza",
        Some("T") => "Tokio", Some("HK") => "Hong Kong", Some("TO") => "Toronto", Some("SA") => "São Paulo",
        Some("MX") => "México", Some("BA") => "Buenos Aires",
        _ => "EE. UU.",
    }
}

const PAD: f32 = 20.0;
const LIST_TOP: f32 = 52.0;
const ROW: f32 = 56.0;
const TURN_S: f32 = 12.0;
const SLIDE_S: f32 = 0.6;
/// Sparkline start and width.
const SPARK_X: f32 = 156.0;
const SPARK_W: f32 = 92.0;

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Quote {
    pub sym: String,
    pub name: String,
    pub currency: String,
    /// Index (no currency)
    pub index: bool,
    pub price: f64,
    /// Previous close (the day's change is measured against it)
    pub prev: f64,
    pub time: i64,
    /// Today's 5-minute closes
    pub closes: Vec<f32>,
    /// For the XL detail (0 = not provided by Yahoo): period open, day high/low, volume and 52-week
    /// high/low
    pub open: f64, pub high: f64, pub low: f64, pub volume: f64, pub wk_high: f64, pub wk_low: f64,
    /// UTC time of each close in `closes`
    pub times: Vec<i64>,
    /// Today's sessions (start, end, UTC): pre, regular and post (0 if none)
    pub sess: [i64; 6],
    /// Price including pre/after-hours (`fulldayPrice`; 0 if not provided)
    pub ext: f64,
    /// Crypto: always trading; its daily change covers the last 24 h
    pub crypto: bool,
}

impl Quote {
    pub fn change_pct(&self) -> f64 { if self.prev > 0.0 { (self.price / self.prev - 1.0) * 100.0 } else { 0.0 } }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Market { Open, Pre, Post, Closed, Always }

impl Market {
    /// Spanish label, translated when drawn.
    pub fn label(self) -> &'static str {
        match self { Market::Open => "Abierto", Market::Pre => "Preapertura", Market::Post => "Fuera de horario", Market::Closed => "Cerrado", Market::Always => "24 h" }
    }
}

/// Market state at `now` from today's sessions (crypto: always). Without sessions (old caches),
/// open if the last data point is under 20 min old.
pub(crate) fn market(q: &Quote, now: i64) -> Market {
    if q.crypto { return Market::Always; }
    let [ps, pe, rs, re, os, oe] = q.sess;
    if rs > 0 && re > rs {
        if (rs..re).contains(&now) { return Market::Open; }
        if pe > ps && (ps..pe).contains(&now) { return Market::Pre; }
        if oe > os && (os..oe).contains(&now) { return Market::Post; }
        return Market::Closed;
    }
    if q.time > 0 && now - q.time < 20 * 60 { Market::Open } else { Market::Closed }
}

/// Last 24 h of a crypto fetched over two days: the close 24 h ago becomes `prev`, and high, low
/// and open come from those points. The "session" is that window.
pub(crate) fn trim_24h(q: &mut Quote) {
    if q.times.len() != q.closes.len() || q.times.len() < 2 { return; }
    let last = *q.times.last().unwrap();
    let cut = last - 86400;
    let k = q.times.iter().position(|&t| t > cut).unwrap_or(0);
    if k > 0 { q.prev = q.closes[k - 1] as f64; }
    q.times.drain(..k);
    q.closes.drain(..k);
    let (lo, hi) = q.closes.iter().fold((f32::MAX, f32::MIN), |(a, b), &c| (a.min(c), b.max(c)));
    q.low = (lo as f64).min(q.price);
    q.high = (hi as f64).max(q.price);
    q.open = q.closes.first().copied().unwrap_or(0.0) as f64;
    q.sess = [0, 0, cut, last, 0, 0];
}

/// Horizontal position (0..1) of each chart point. For the day, by time within the session
/// (mid-session the line stops at the current time); otherwise evenly spaced.
pub(crate) fn chart_xs(q: &Quote, day: bool) -> Vec<f32> {
    let n = q.closes.len();
    let [_, _, rs, re, _, _] = q.sess;
    if day && n > 0 && q.times.len() == n && re > rs {
        let len = re - rs;
        let t0 = q.times[0];
        let mut s = rs;
        // Data session: today's, shifted by whole days to the first point's
        for _ in 0..14 { if s > t0 + 120 { s -= 86400; } else { break; } }
        for _ in 0..14 { if s + len < t0 { s += 86400; } else { break; } }
        return q.times.iter().map(|&t| ((t - s) as f32 / len as f32).clamp(0.0, 1.0)).collect();
    }
    let full = if day { n.max(78) } else { n } as f32 - 1.0;
    (0..n).map(|i| i as f32 / full.max(1.0)).collect()
}

// Minimal JSON reading, just enough for Yahoo's chart
fn after<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let k = format!("\"{key}\":");
    Some(s[s.find(&k)? + k.len()..].trim_start())
}

fn num_after(s: &str, key: &str) -> Option<f64> {
    let r = after(s, key)?;
    let end = r.find(|c: char| !(c.is_ascii_digit() || "+-.eE".contains(c))).unwrap_or(r.len());
    r[..end].parse().ok().filter(|v: &f64| v.is_finite())
}

/// JSON string after the key, with escapes resolved.
pub(crate) fn str_after(s: &str, key: &str) -> Option<String> {
    let r = after(s, key)?.strip_prefix('"')?;
    let mut o = String::new();
    let mut it = r.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => return Some(o),
            '\\' => match it.next()? {
                'n' => o.push(' '), 't' => o.push(' '), 'r' => {}
                'u' => {
                    let h: String = it.by_ref().take(4).collect();
                    o.push(u32::from_str_radix(&h, 16).ok().and_then(char::from_u32).unwrap_or('?'));
                }
                c => o.push(c),
            },
            c => o.push(c),
        }
    }
    None
}

/// Number array after the key (`[1.5,null,2]`); nulls stay as None in place.
fn opt_nums_after(s: &str, key: &str) -> Option<Vec<Option<f64>>> {
    let r = after(s, key)?.strip_prefix('[')?;
    let body = &r[..r.find(']')?];
    if body.trim().is_empty() { return Some(Vec::new()); }
    Some(body.split(',').map(|p| p.trim().parse::<f64>().ok().filter(|v| v.is_finite())).collect())
}

/// `v8/finance/chart` response → quote (None if Yahoo doesn't know the symbol).
pub(crate) fn parse_chart(json: &str, sym: &str) -> Option<Quote> {
    let res = after(json, "result")?;
    if res.starts_with("null") { return None; }
    let meta = after(res, "meta")?;
    let price = num_after(meta, "regularMarketPrice")?;
    let prev = num_after(meta, "chartPreviousClose").or_else(|| num_after(meta, "previousClose")).unwrap_or(0.0);
    let name = str_after(meta, "shortName").or_else(|| str_after(meta, "longName")).unwrap_or_else(|| sym.to_string());
    // Skip nulls together with their timestamps so they stay aligned
    let raw = after(res, "indicators").and_then(|i| opt_nums_after(i, "close")).unwrap_or_default();
    let ts = opt_nums_after(res, "timestamp").unwrap_or_default();
    let (mut closes, mut times) = (Vec::new(), Vec::new());
    for (i, c) in raw.iter().enumerate() {
        if let Some(c) = c { closes.push(*c as f32); if let Some(Some(t)) = ts.get(i) { times.push(*t as i64); } }
    }
    if times.len() != closes.len() { times.clear(); }
    let open = after(res, "indicators").and_then(|i| opt_nums_after(i, "open")).and_then(|o| o.into_iter().flatten().next()).unwrap_or(0.0);
    let pos = |k: &str| num_after(meta, k).filter(|v| *v > 0.0).unwrap_or(0.0);
    // Today's sessions (`currentTradingPeriod`: pre, regular and post, each with start and end)
    let mut sess = [0i64; 6];
    if let Some(tp) = after(meta, "currentTradingPeriod") {
        for (j, k) in ["pre", "regular", "post"].iter().enumerate() {
            if let Some(o) = after(tp, k) {
                let o = &o[..o.find('}').unwrap_or(o.len())];
                if let (Some(s), Some(e)) = (num_after(o, "start"), num_after(o, "end")) { sess[2 * j] = s as i64; sess[2 * j + 1] = e as i64; }
            }
        }
    }
    let kind = str_after(meta, "instrumentType").unwrap_or_default();
    Some(Quote {
        sym: sym.to_string(),
        name: pretty_name(&name),
        currency: str_after(meta, "currency").unwrap_or_default(),
        index: kind == "INDEX",
        price,
        prev,
        time: num_after(meta, "regularMarketTime").unwrap_or(0.0) as i64,
        closes,
        open, high: pos("regularMarketDayHigh"), low: pos("regularMarketDayLow"), volume: pos("regularMarketVolume"),
        wk_high: pos("fiftyTwoWeekHigh"), wk_low: pos("fiftyTwoWeekLow"),
        times, sess, ext: pos("fulldayPrice"), crypto: kind == "CRYPTOCURRENCY",
    })
}

#[cfg(test)]
pub(crate) fn chart_url(sym: &str) -> String { chart_url_for(sym, Period::Day) }
pub(crate) fn chart_url_for(sym: &str, p: Period) -> String {
    // Crypto for the day: two days every 15 min, trimmed to the last 24 h (`trim_24h`)
    let (r, i) = if p == Period::Day && market_of(sym) == "Cripto" { ("2d", "15m") } else { p.range_interval() };
    format!("https://query1.finance.yahoo.com/v8/finance/chart/{}?range={r}&interval={i}", net::encode(sym))
}

/// Fetches a quote ready to show (daily crypto quotes trimmed to 24 h).
fn fetch_quote(sym: &str, p: Period) -> Option<Quote> {
    let mut q = net::get(&chart_url_for(sym, p)).and_then(|b| parse_chart(&String::from_utf8_lossy(&b), sym))?;
    if p == Period::Day && (q.crypto || market_of(sym) == "Cripto") { q.crypto = true; trim_24h(&mut q); }
    Some(q)
}
fn quote_page(sym: &str) -> String { format!("https://finance.yahoo.com/quote/{}", net::encode(sym)) }

/// "BANCO SANTANDER, S.A." → "Banco Santander": long all-caps words become title case and the
/// legal suffix is dropped.
pub(crate) fn pretty_name(s: &str) -> String {
    let mut s = s.trim().to_string();
    for suf in [", S.A.", " S.A.", ", Inc.", " Inc.", ", Inc", " Inc", " plc", " PLC", " N.V.", " SE", " AG"] {
        if s.len() > suf.len() + 2 { if let Some(r) = s.strip_suffix(suf) { s = r.trim_end_matches([',', ' ']).to_string(); break; } }
    }
    s.split(' ').map(|w| {
        let letters = w.chars().filter(|c| c.is_alphabetic()).count();
        if letters >= 5 && !w.chars().any(|c| c.is_lowercase()) {
            let mut cs = w.chars();
            cs.next().map(|f| f.to_string() + &cs.as_str().to_lowercase()).unwrap_or_default()
        } else { w.to_string() }
    }).collect::<Vec<_>>().join(" ")
}

/// "^IBEX" → "IBEX", "EURUSD=X" → "EURUSD".
pub(crate) fn display_symbol(s: &str) -> String { s.trim_start_matches('^').trim_end_matches("=X").to_string() }

/// Locale-style grouping: "18.873,10" / "18,873.10".
pub(crate) fn fmt_num(v: f64, dec: usize, en: bool) -> String {
    let s = format!("{:.*}", dec, v.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let (th, dp) = if en { (',', '.') } else { ('.', ',') };
    let mut o = String::new();
    // Spanish leaves 4-digit numbers ungrouped (1234,50), per the RAE
    let group = en || int.len() > 4;
    for (i, c) in int.chars().enumerate() {
        if group && i > 0 && (int.len() - i) % 3 == 0 { o.push(th); }
        o.push(c);
    }
    if !frac.is_empty() { o.push(dp); o += frac; }
    if v < 0.0 && o.chars().any(|c| c != '0' && c.is_ascii_digit()) { o.insert(0, '\u{2212}'); }
    o
}

/// Currency symbol; unknown ones keep their code ("1.234,50 PLN"). `GBp` is pence (London).
pub(crate) fn cur_symbol(c: &str) -> &str {
    match c {
        "EUR" => "€", "USD" => "$", "GBP" => "£", "GBp" | "GBX" => "p", "JPY" => "¥", "CNY" => "CN¥", "CHF" => "CHF", "INR" => "₹", "KRW" => "₩",
        "BRL" => "R$", "MXN" => "MX$", "CAD" => "CA$", "AUD" => "A$", "HKD" => "HK$", "SEK" | "NOK" | "DKK" => "kr", "" => "",
        c if c.len() == 3 && c.chars().all(|x| x.is_ascii_uppercase()) => c,
        _ => "",
    }
}

/// No cents for currencies without them (yen, won), four decimals below 1, two otherwise.
fn decimals(v: f64, cur: &str) -> usize {
    if matches!(cur, "JPY" | "KRW") && v.abs() >= 100.0 { 0 } else if v.abs() < 1.0 { 4 } else { 2 }
}

/// "6,92 €" / "$228.41", "312,5 p" (pence); indices have no currency (they're points).
pub(crate) fn fmt_price(q: &Quote, en: bool) -> String {
    let n = fmt_num(q.price, decimals(q.price, &q.currency), en);
    let c = if q.index { "" } else { cur_symbol(&q.currency) };
    match (c, en) {
        ("", _) => n,
        ("$" | "£" | "€" | "¥" | "₹" | "₩" | "R$" | "MX$" | "CA$" | "A$" | "HK$" | "CN¥", true) => format!("{c}{n}"),
        _ => format!("{n} {c}"),
    }
}

/// Compact figure for small labels (range bar ends): no decimals from 1,000.
pub(crate) fn fmt_short(v: f64, en: bool) -> String { fmt_num(v, if v.abs() >= 1000.0 { 0 } else if v.abs() < 1.0 { 4 } else { 2 }, en) }

/// "+0,84 %" / "−1,12 %" (English: "+0.84%").
pub(crate) fn fmt_pct(p: f64, en: bool) -> String {
    let n = fmt_num(p.abs(), 2, en);
    let sign = if n.chars().all(|c| !c.is_ascii_digit() || c == '0') { "" } else if p < 0.0 { "\u{2212}" } else { "+" };
    if en { format!("{sign}{n}%") } else { format!("{sign}{n} %") }
}

/// "+0,98 €" / "−1.12 $"; indices in points ("+97,70 pts").
pub(crate) fn fmt_change(q: &Quote, en: bool) -> String {
    let d = q.price - q.prev;
    let n = fmt_num(d.abs(), decimals(q.price, &q.currency), en);
    let sign = if n.chars().all(|c| !c.is_ascii_digit() || c == '0') { "" } else if d < 0.0 { "\u{2212}" } else { "+" };
    if q.index { return format!("{sign}{n} {}", i18n::t("pts")); }
    let c = cur_symbol(&q.currency);
    match (c, en) {
        ("", _) => format!("{sign}{n}"),
        ("$" | "£" | "€" | "¥" | "₹" | "₩" | "R$" | "MX$" | "CA$" | "A$" | "HK$" | "CN¥", true) => format!("{sign}{c}{n}"),
        _ => format!("{sign}{n} {c}"),
    }
}

/// Local time of a data point: "17:35" today, "Fri 17:35" within the week, "12 Nov 17:35" before.
pub(crate) fn fmt_clock(ts: i64, now: i64, off: i64) -> String {
    let (lt, ln) = (ts + off, now + off);
    let hm = format!("{:02}:{:02}", lt.rem_euclid(86400) / 3600, lt.rem_euclid(3600) / 60);
    let (d, dn) = (lt.div_euclid(86400), ln.div_euclid(86400));
    if d == dn { return hm; }
    if dn - d < 7 && dn > d {
        // 1970-01-01 was a Thursday (4)
        return format!("{} {hm}", i18n::weekday_short(((d + 4).rem_euclid(7)) as usize));
    }
    let (_, m, dm) = deskw3::civil_from_days(d);
    format!("{} {hm}", i18n::day_month_short(dm, m as usize - 1))
}

/// Valid Yahoo symbol: letters, digits and `^.-=_`, up to 20.
pub(crate) fn valid_symbol(s: &str) -> bool { !s.is_empty() && s.len() <= 20 && s.chars().all(|c| c.is_ascii_alphanumeric() || "^.-=_".contains(c)) }

/// Symbols from widgets.ini (`|` or comma separated); defaults if the key is missing, none if it's
/// empty.
pub(crate) fn symbols_from(v: Option<&str>) -> Vec<String> {
    let mut l: Vec<String> = Vec::new();
    for s in v.unwrap_or(DEFAULT_SYMBOLS).split(['|', ',']) {
        let s = s.trim().to_uppercase();
        if !valid_symbol(&s) { continue; }
        if !l.contains(&s) { l.push(s); }
    }
    l.truncate(MAX_SYMBOLS);
    if l.is_empty() && v.is_some_and(|v| !v.trim().is_empty()) { return symbols_from(None); }
    l
}

/// Opens Settings at the stocks section (right-click on the widget header).
pub(crate) fn edit_symbols() { settings::open_at_stocks(); }

fn cache_path() -> String { sys::config_dir() + "\\bolsa_cache.txt" }

/// "v1\t<fetched>\t<period>" plus one line per quote. Older caches lack the period (it was the day)
/// and the detail fields.
pub(crate) fn cache_to_text(fetched: i64, period: Period, qs: &[Quote]) -> String {
    let mut s = format!("v1\t{fetched}\t{}\n", period.key());
    let list = |v: &[i64]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
    for q in qs {
        let cl: Vec<String> = q.closes.iter().map(|c| c.to_string()).collect();
        // Four more fields since the tape and market state: times, sessions, extended price and crypto
        s += &format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n", q.sym, q.name.replace(['\t', '\n', '\r'], " "), q.currency, q.index as u8, q.price, q.prev, q.time, cl.join(","),
            q.open, q.high, q.low, q.volume, q.wk_high, q.wk_low, list(&q.times), list(&q.sess), q.ext, q.crypto as u8);
    }
    s
}

pub(crate) fn cache_from_text(s: &str) -> Option<(i64, Period, Vec<Quote>)> {
    let mut lines = s.lines();
    let mut h = lines.next()?.split('\t');
    if h.next()? != "v1" { return None; }
    let fetched = h.next()?.parse().ok()?;
    let period = Period::from_key(h.next().unwrap_or(""));
    let qs = lines.filter_map(|l| {
        let p: Vec<&str> = l.split('\t').collect();
        if p.len() != 8 && p.len() != 14 && p.len() != 18 { return None; }
        let x = |i: usize| p.get(i).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite()).unwrap_or(0.0);
        let ints = |i: usize| -> Vec<i64> { p.get(i).map(|v| v.split(',').filter_map(|c| c.parse().ok()).collect()).unwrap_or_default() };
        let closes: Vec<f32> = p[7].split(',').filter_map(|c| c.parse().ok()).collect();
        let times = ints(14);
        let sess = ints(15);
        Some(Quote {
            sym: p[0].into(), name: p[1].into(), currency: p[2].into(), index: p[3] == "1",
            price: p[4].parse().ok()?, prev: p[5].parse().ok()?, time: p[6].parse().unwrap_or(0),
            times: if times.len() == closes.len() { times } else { Vec::new() },
            closes,
            open: x(8), high: x(9), low: x(10), volume: x(11), wk_high: x(12), wk_low: x(13),
            sess: if sess.len() == 6 { [sess[0], sess[1], sess[2], sess[3], sess[4], sess[5]] } else { [0; 6] },
            ext: x(16), crypto: p.get(17).is_some_and(|v| *v == "1"),
        })
    }).collect();
    Some((fetched, period, qs))
}

struct Shared { quotes: Vec<Quote>, fetched: i64, offline: bool, ver: u64 }
static SHARED: Mutex<Shared> = Mutex::new(Shared { quotes: Vec::new(), fetched: 0, offline: false, ver: 0 });
static SEEN: AtomicI64 = AtomicI64::new(0);
static FORCE: AtomicBool = AtomicBool::new(false);
static STARTED: std::sync::Once = std::sync::Once::new();

/// Name already present in the latest quote of a symbol.
pub(crate) fn known_name(sym: &str) -> Option<String> {
    SHARED.lock().unwrap().quotes.iter().find(|q| q.sym == sym).map(|q| q.name.clone()).filter(|n| !n.is_empty())
}

/// Market state of a demo quote.
#[derive(Clone, Copy, PartialEq)]
enum Demo { Open, Pre, Closed, Crypto }

/// Current price of a symbol, if known (to infer direction for alerts without > or <).
pub(crate) fn known_price(sym: &str) -> Option<f64> {
    SHARED.lock().unwrap().quotes.iter().find(|q| q.sym == sym).map(|q| q.price).filter(|p| *p > 0.0)
}

/// Demo quote with made-up data, no network. Open: mid-session; pre or closed: the whole previous
/// session; crypto: the last 24 h.
fn demo_quote(sym: &str, name: &str, cur: &str, index: bool, prev: f64, price: f64, seed: f32, now: i64, st: Demo) -> Quote {
    // Made-up volume (indices have none)
    let volume = if index { 0.0 } else { (seed as f64 * 7.3e6 + 2.1e7) * if price > 10_000.0 { 1000.0 } else { 1.0 } };
    let (n, step) = match st { Demo::Open => (62, 300), Demo::Crypto => (96, 900), _ => (78, 300) };
    let closes: Vec<f32> = (0..n).map(|i| {
        let x = i as f32 / (n - 1) as f32;
        let trend = prev as f32 + (price - prev) as f32 * x;
        let amp = (price - prev).abs().max(prev * 0.004) as f32;
        let wob = (x * 9.0 + seed).sin() * 0.45 + (x * 23.0 + seed * 2.0).sin() * 0.25 + (x * 51.0 + seed * 3.0).sin() * 0.12;
        if i == n - 1 { price as f32 } else { trend + wob * amp * (0.3 + 0.7 * (x * 3.1).sin().abs()) }
    }).collect();
    let (lo, hi) = closes.iter().fold((f32::MAX, f32::MIN), |(a, b), &c| (a.min(c), b.max(c)));
    let len = 78 * 300;
    // Today's sessions and first point time
    let (sess, t0) = match st {
        Demo::Open => { let rs = now - (n as i64 - 1) * step - 60; ([rs, rs, rs, rs + len + 3600, rs + len + 3600, rs + len + 3600], rs) }
        Demo::Pre => { let rs = now + 90 * 60; ([now - 3600, rs, rs, rs + len, rs + len, rs + len + 4 * 3600], rs - 86400) }
        Demo::Closed => { let rs = now - 3 * 3600 - len; ([rs, rs, rs, rs + len, rs + len, rs + len], rs) }
        Demo::Crypto => ([0, 0, now - 86400, now, 0, 0], now - (n as i64 - 1) * step),
    };
    let times: Vec<i64> = (0..n as i64).map(|i| t0 + i * step).collect();
    let time = *times.last().unwrap();
    Quote { sym: sym.into(), name: name.into(), currency: cur.into(), index, price, prev, time, open: closes[0] as f64, high: hi as f64, low: lo as f64, volume,
        wk_high: hi as f64 * 1.21, wk_low: lo as f64 * 0.78, closes, times, sess,
        ext: if st == Demo::Pre { price * 1.0061 } else { 0.0 }, crypto: st == Demo::Crypto }
}

fn demo_quotes(now: i64) -> Vec<Quote> {
    vec![
        demo_quote("^IBEX", "IBEX 35", "EUR", true, 11744.6, 11842.3, 0.7, now, Demo::Open),
        demo_quote("SAN.MC", "Banco Santander", "EUR", false, 6.998, 6.920, 2.1, now, Demo::Open),
        demo_quote("AAPL", "Apple", "USD", false, 227.23, 228.41, 4.0, now, Demo::Pre),
        demo_quote("BTC-USD", "Bitcoin USD", "USD", false, 59820.0, 61204.5, 5.3, now, Demo::Crypto),
        demo_quote("MSFT", "Microsoft", "USD", false, 418.9, 415.2, 6.2, now, Demo::Closed),
        demo_quote("EURUSD=X", "EUR/USD", "USD", false, 1.0832, 1.0857, 3.3, now, Demo::Open),
    ]
}

/// Demo mode: configured symbols, from the samples or generated from the symbol.
fn demo_fill() {
    let base = demo_quotes(now());
    let c = cfg();
    // Widget screenshots get two extra symbols so pages and the Band tape show
    let mut syms = c.syms.clone();
    if desk::shot() && syms == symbols_from(None) { syms.extend(["MSFT".to_string(), "EURUSD=X".to_string()]); }
    let qs = syms.iter().map(|s| base.iter().find(|q| &q.sym == s).cloned().unwrap_or_else(|| {
        let h = s.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
        let prev = 20.0 + (h % 400) as f64;
        let price = prev * (1.0 + ((h / 400) % 61) as f64 / 1000.0 - 0.03);
        let name = c.names.iter().find(|n| &n.0 == s).map(|n| n.1.clone()).unwrap_or_else(|| s.clone());
        demo_quote(s, &name, "EUR", s.starts_with('^'), prev, price, (h % 97) as f32 / 10.0, now(), Demo::Open)
    })).collect();
    let mut sh = SHARED.lock().unwrap();
    sh.quotes = qs;
    sh.fetched = now() - 120;
    sh.ver += 1;
}

/// Starts the data (cache or demo) without waiting for the widget, so Settings can show known names.
pub(crate) fn warm() { ensure_started(); }

fn ensure_started() {
    STARTED.call_once(|| {
        // Screenshot of empty states: offline
        if sys::demo() { if desk::shot_empty() { let mut sh = SHARED.lock().unwrap(); sh.offline = true; sh.ver += 1; } else { demo_fill(); } return; }
        let mut last_try = 0;
        let mut last_period = Period::Day;
        if let Some((f, p, qs)) = std::fs::read_to_string(cache_path()).ok().and_then(|s| cache_from_text(&s)) {
            let mut sh = SHARED.lock().unwrap();
            sh.quotes = qs;
            sh.fetched = f;
            sh.ver += 1;
            last_try = f;
            last_period = p;
        }
        std::thread::spawn(move || {
            let mut last_try = last_try;
            let mut last_key = (SHARED.lock().unwrap().quotes.iter().map(|q| q.sym.clone()).collect::<Vec<_>>(), last_period);
            let mut n = 0u32;
            loop {
                // Every 10 s, check whether widgets.ini was edited by hand (Settings changes arrive immediately)
                if n % 10 == 0 { reload_cfg(); }
                n = n.wrapping_add(1);
                let t = now();
                let c = cfg();
                let key = (c.syms.clone(), c.period);
                let force = FORCE.swap(false, Ordering::Relaxed);
                let alive = t - SEEN.load(Ordering::Relaxed) < 90 && deskdata::VISIBLE.load(Ordering::Relaxed);
                let offline = SHARED.lock().unwrap().offline;
                // With price alerts, fetch even when the widget isn't visible (at most every 5 min)
                let alerting = !c.alerts.is_empty();
                let wait = if offline { RETRY } else if alive { c.refresh_min as i64 * 60 } else { c.refresh_min.max(5) as i64 * 60 };
                if (alive || alerting) && (force || key != last_key || t - last_try >= wait) {
                    last_try = t;
                    // A different period invalidates stored quotes (their chart covers another range)
                    let old = if key.1 == last_key.1 { SHARED.lock().unwrap().quotes.clone() } else { Vec::new() };
                    let mut got = 0;
                    let qs: Vec<Quote> = c.syms.iter().filter_map(|s| {
                        let fresh = fetch_quote(s, c.period);
                        if fresh.is_some() { got += 1; }
                        // If this one fails, keep the last known quote
                        fresh.or_else(|| old.iter().find(|q| &q.sym == s).cloned())
                    }).collect();
                    let mut sh = SHARED.lock().unwrap();
                    if got == 0 && !c.syms.is_empty() {
                        sh.offline = true;
                        // New symbols while offline: at least drop the removed ones
                        if key != last_key { sh.quotes = qs; }
                    } else {
                        last_key = key;
                        sh.quotes = qs;
                        sh.fetched = t;
                        sh.offline = false;
                        let txt = cache_to_text(t, c.period, &sh.quotes);
                        let qs = sh.quotes.clone();
                        drop(sh);
                        // To disk after releasing the lock (the UI reads SHARED while painting)
                        let _ = sys::write_atomic(cache_path(), txt.as_bytes());
                        check_alerts(&c, &qs);
                        sh = SHARED.lock().unwrap();
                    }
                    sh.ver += 1;
                }
                deskdata::pace(Duration::from_secs(1));
            }
        });
    });
}

/// Chart points of `q` in (x0, y0, w, h) and the scale (min, max), widened to include the previous
/// close so its line shows.
fn chart_pts(q: &Quote, x0: f32, y0: f32, w: f32, h: f32, day: bool) -> (Vec<(f32, f32)>, f32, f32) {
    let v = &q.closes;
    let prev = q.prev as f32;
    let (mut lo, mut hi) = v.iter().fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    if prev > 0.0 { lo = lo.min(prev); hi = hi.max(prev); }
    if hi - lo < hi.abs() * 1e-5 { hi += 1.0; lo -= 1.0; }
    let pts = v.iter().zip(chart_xs(q, day)).map(|(&c, x)| (x0 + w * x, y0 + h - (c - lo) / (hi - lo) * h)).collect();
    (pts, lo, hi)
}

/// Sparkline in the widget ink: line, soft gradient, dotted previous close and end dot; `k` reveals
/// it left to right. `big` marks max and min (with figures outside the day period).
fn sparkline(ui: &Ui, q: &Quote, x0: f32, y0: f32, w: f32, h: f32, k: f32, day: bool, big: bool) {
    let v = &q.closes;
    if v.len() < 2 || k <= 0.01 { return; }
    let up = q.price >= q.prev;
    let prev = q.prev as f32;
    let (pts, lo, hi) = chart_pts(q, x0, y0, w, h, day);
    unsafe {
        let Ok(f) = ui.rt.GetFactory() else { return };
        ui.rt.PushAxisAlignedClip(&rect(x0 - 4.0, y0 - 4.0, x0 + (w + 8.0) * k, y0 + h + 4.0), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        let base = y0 + h + 2.0;
        // Previous close: fine dotted line
        if prev > 0.0 {
            let py = y0 + h - (prev - lo) / (hi - lo) * h;
            let mut x = x0;
            let b = ui.wa(0.22);
            while x < x0 + w { ui.rt.FillRectangle(&rect(x, py - 0.5, x + 1.6, py + 0.5), &b); x += 4.0; }
        }
        let path = |close: bool| -> Option<ID2D1PathGeometry> {
            let g = f.CreatePathGeometry().ok()?;
            let s = g.Open().ok()?;
            s.SetSegmentFlags(D2D1_PATH_SEGMENT_FORCE_ROUND_LINE_JOIN);
            let first = if close { Vector2 { X: pts[0].0, Y: base } } else { Vector2 { X: pts[0].0, Y: pts[0].1 } };
            s.BeginFigure(first, if close { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
            for (i, p) in pts.iter().enumerate() { if close || i > 0 { s.AddLine(Vector2 { X: p.0, Y: p.1 }); } }
            if close { s.AddLine(Vector2 { X: pts[pts.len() - 1].0, Y: base }); }
            s.EndFigure(if close { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            s.Close().ok()?;
            Some(g)
        };
        // Falling lines are dimmer than rising ones (intensity only, no colour)
        let line = if up { 0.92 } else { 0.62 };
        let fill = ui.p.vgrad(y0, base, ui.ic(0.18), ui.ic(0.0));
        if let Some(g) = path(true) { crate::canvas::fill_geometry(&ui.rt, &g, &fill); }
        let stroke = f.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, ..Default::default() }, None).ok();
        if let Some(g) = path(false) { ui.rt.DrawGeometry(&g, &ui.wa(line), 1.5, stroke.as_ref()); }
        let (lx, ly) = pts[pts.len() - 1];
        ui.rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: lx, Y: ly }, radiusX: 2.2, radiusY: 2.2 }, &ui.white);
        ui.rt.PopAxisAlignedClip();
        // Max and min, once fully revealed
        if big && h >= 44.0 && k > 0.98 {
            let en = i18n::en();
            let imax = (0..v.len()).max_by(|&a, &b| v[a].total_cmp(&v[b])).unwrap_or(0);
            let imin = (0..v.len()).min_by(|&a, &b| v[a].total_cmp(&v[b])).unwrap_or(0);
            let mut placed: Vec<D2D_RECT_F> = Vec::new();
            for (i, below) in [(imax, false), (imin, true)] {
                if v[imax] - v[imin] < v[imax].abs() * 1e-4 { break; }
                let (px, py) = pts[i];
                let s = fmt_short(v[i] as f64, en);
                let tw = ui.p.width(&ui.f.small, &s);
                // Beside the point, inwards, slightly above the max and below the min
                let tx = if px > x0 + w / 2.0 { px - 7.0 - tw } else { px + 7.0 };
                let ty = if below { (py - 1.0).min(y0 + h - 8.0) } else { (py - 13.0).max(y0 - 3.0) };
                let r = rect(tx - 2.0, ty, tx + tw + 2.0, ty + 14.0);
                if placed.iter().any(|p| !(r.right < p.left || p.right < r.left || r.bottom < p.top || p.bottom < r.top)) { continue; }
                placed.push(r);
                // Thin ring: a filled dot wouldn't show over the line
                ui.rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: px, Y: py }, radiusX: 3.2, radiusY: 3.2 }, &ui.wa(0.7), 1.2, None);
                if !day || q.low <= 0.0 || q.high <= q.low { ui.text(&ui.f.small, &s, tx, ty, 14.0, &ui.faint); }
            }
        }
    }
}

/// Market state dot: filled accent if open (or crypto), ring if pre/after-hours, grey if closed.
fn state_dot(ui: &Ui, m: Market, cx: f32, cy: f32) {
    let e = D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: 2.5, radiusY: 2.5 };
    unsafe {
        match m {
            Market::Open | Market::Always => ui.rt.FillEllipse(&e, &ui.brush(profiles::accent(1.0))),
            Market::Pre | Market::Post => ui.rt.DrawEllipse(&D2D1_ELLIPSE { radiusX: 2.2, radiusY: 2.2, ..e }, &ui.wa(0.7), 1.2, None),
            Market::Closed => ui.rt.FillEllipse(&D2D1_ELLIPSE { radiusX: 2.2, radiusY: 2.2, ..e }, &ui.wa(0.3)),
        }
    }
}

/// Day range bar from low to high with a dot at the current price (and both figures with `labels`).
/// false if there's no range or it doesn't fit.
fn range_bar(ui: &Ui, q: &Quote, x0: f32, x1: f32, cy: f32, labels: bool) -> bool {
    if !(q.low > 0.0 && q.high > q.low) { return false; }
    let en = i18n::en();
    let (lt, ht) = (fmt_short(q.low, en), fmt_short(q.high, en));
    let (bx0, bx1) = if labels { (x0 + ui.p.width(&ui.f.small, &lt) + 8.0, x1 - ui.p.width(&ui.f.small, &ht) - 8.0) } else { (x0, x1) };
    if bx1 - bx0 < 28.0 { return false; }
    if labels {
        ui.text(&ui.f.small, &lt, x0, cy - 7.0, 14.0, &ui.dim);
        ui.text_r(&ui.f.small, &ht, x1, cy - 7.0, 14.0, &ui.dim);
    }
    let f = ((q.price - q.low) / (q.high - q.low)).clamp(0.0, 1.0) as f32;
    let px = bx0 + f * (bx1 - bx0);
    unsafe {
        ui.rt.FillRoundedRectangle(&rrect(rect(bx0, cy - 1.5, bx1, cy + 1.5), 1.5), &ui.wa(0.16));
        ui.rt.FillRoundedRectangle(&rrect(rect(bx0, cy - 1.5, px.max(bx0 + 3.0), cy + 1.5), 1.5), &ui.wa(0.34));
        ui.rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: px, Y: cy }, radiusX: 3.6, radiusY: 3.6 }, &ui.white);
    }
    true
}

/// Layer fading the left and right edges (`soft` DIP), for the Band tape.
fn push_hfade(rt: &ID2D1RenderTarget, x0: f32, x1: f32, soft: f32) {
    use std::mem::ManuallyDrop;
    let f = (soft / (x1 - x0).max(1.0)).clamp(0.0, 0.5);
    let brush: Option<ID2D1Brush> = unsafe {
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: rgba(1.0, 1.0, 1.0, 0.0) },
            D2D1_GRADIENT_STOP { position: f, color: rgba(1.0, 1.0, 1.0, 1.0) },
            D2D1_GRADIENT_STOP { position: 1.0 - f, color: rgba(1.0, 1.0, 1.0, 1.0) },
            D2D1_GRADIENT_STOP { position: 1.0, color: rgba(1.0, 1.0, 1.0, 0.0) },
        ];
        rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok().and_then(|col| {
            rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: x0, Y: 0.0 }, endPoint: Vector2 { X: x1, Y: 0.0 } }, None, &col).ok()
        }).and_then(|b| windows::core::Interface::cast(&b).ok())
    };
    let Some(brush) = brush else { return popup::push_alpha(rt, 1.0) };
    let mut lp = D2D1_LAYER_PARAMETERS {
        contentBounds: rect(-1e6, -1e6, 1e6, 1e6),
        geometricMask: ManuallyDrop::new(None),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: popup::IDENTITY,
        opacity: 1.0,
        opacityBrush: ManuallyDrop::new(Some(brush)),
        layerOptions: D2D1_LAYER_OPTIONS_NONE,
    };
    unsafe { crate::popup::push_layer(&rt, &lp); ManuallyDrop::drop(&mut lp.opacityBrush); }
}

/// How each quote is shown per size.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Look {
    /// Symbol and change, big price and chart below (Small, Medium and Band)
    Tile,
    /// Symbol and name, sparkline, price and change (Column and XL lists)
    Row,
    /// Narrow two-line row (Tall)
    Narrow,
    /// One-line row below the big chart (Large)
    Mini,
}

/// Quotes per page and look for each size.
fn stocks_grid(s: desk::Sz) -> (usize, Look) {
    use desk::Sz::*;
    match s { Small => (1, Look::Tile), Medium => (2, Look::Tile), Wide => (4, Look::Tile), Tall => (4, Look::Narrow), Large => (5, Look::Mini), Column => (6, Look::Row), ExtraLarge => (5, Look::Row) }
}

/// Short volume: "28,4 M", "1,2 mil M" ("28.4M", "1.2B" in English).
pub(crate) fn fmt_volume(v: f64, en: bool) -> String {
    let (n, u) = match v {
        v if v >= 1e9 => (v / 1e9, if en { "B" } else { " mil M" }),
        v if v >= 1e6 => (v / 1e6, if en { "M" } else { " M" }),
        v if v >= 1e3 => (v / 1e3, if en { "K" } else { " mil" }),
        v => (v, ""),
    };
    let dec = if n >= 100.0 || u.is_empty() { 0 } else { 1 };
    format!("{}{u}", fmt_num(n, dec, en))
}

/// Band tape speed (DIP per second).
const TAPE_SPEED: f32 = 18.0;

pub struct StocksW {
    ver: u64, quotes: Vec<Quote>, fetched: i64, offline: bool,
    page: usize, prev: Option<(usize, Instant)>, turned: Instant,
    dot: f32, hovering: bool, moving: bool, minute: i64,
    cfg: Cfg, cfg_ver: u64,
    /// Quote in the big chart (Large and XL) and when it was picked (the chart redraws)
    sel: usize, sel_at: Option<Instant>,
    /// Mouse over the big chart (the crosshair follows it)
    chart_hover: std::cell::Cell<bool>,
    /// Band tape offset (DIP)
    tape: f32,
    /// Local time offset (for data timestamps)
    off: i64,
}

impl Default for StocksW {
    fn default() -> Self {
        ensure_started();
        SEEN.store(now(), Ordering::Relaxed);
        StocksW {
            ver: u64::MAX, quotes: Vec::new(), fetched: 0, offline: false, page: 0, prev: None, turned: Instant::now(), dot: 0.0, hovering: false, moving: false, minute: 0,
            cfg: cfg(), cfg_ver: cfg_ver(), sel: 0, sel_at: None, chart_hover: std::cell::Cell::new(false), tape: 0.0, off: news::local_offset(),
        }
    }
}

impl StocksW {
    fn sync(&mut self) -> bool {
        let cv = cfg_ver();
        let cfg_changed = cv != self.cfg_ver;
        if cfg_changed { self.cfg_ver = cv; self.cfg = cfg(); }
        let sh = SHARED.lock().unwrap();
        if sh.ver == self.ver { return cfg_changed; }
        self.ver = sh.ver;
        self.quotes = sh.quotes.clone();
        self.fetched = sh.fetched;
        self.offline = sh.offline;
        drop(sh);
        if self.page >= self.pages() { self.page = 0; self.prev = None; }
        if self.sel >= self.quotes.len() { self.sel = self.page * self.per(); }
        // Widget screenshots: MACBAR_WIDGETSHOT_BOLSA=AAPL puts that quote in the big chart
        if desk::shot() {
            if let Some(i) = std::env::var("MACBAR_WIDGETSHOT_BOLSA").ok().and_then(|s| self.quotes.iter().position(|q| q.sym == s)) { self.sel = i; }
        }
        true
    }
    fn per(&self) -> usize { stocks_grid(desk::sz(Kind::Stocks)).0 }
    /// Tape mode: Band with more quotes than fit, unless reduced motion is on.
    fn tape_on(&self) -> bool { desk::sz(Kind::Stocks) == desk::Sz::Wide && self.quotes.len() > self.per() && !card::reduced_motion() }
    fn pages(&self) -> usize { if self.tape_on() { 1 } else { self.quotes.len().div_ceil(self.per()).max(1) } }
    fn turn(&mut self, to: usize) {
        let to = to % self.pages();
        if to == self.page { return; }
        self.prev = Some((self.page, Instant::now()));
        self.page = to;
        self.turned = Instant::now();
        self.moving = true;
        // The big chart switches to the first quote of the new page
        self.sel = to * self.per();
        self.sel_at = Some(Instant::now());
    }
    /// Change as configured (% or amount).
    fn change(&self, q: &Quote, en: bool) -> String { if self.cfg.amount { fmt_change(q, en) } else { fmt_pct(q.change_pct(), en) } }
    /// Change right-aligned at `right` with ▲▼ in front (grey, no colour).
    fn change_r(&self, ui: &Ui, q: &Quote, right: f32, y: f32, bh: f32) {
        let en = i18n::en();
        let up = q.price >= q.prev;
        let pct = self.change(q, en);
        ui.text_r(&ui.f.sub, &pct, right, y, bh, &ui.dim);
        let px = right - ui.p.width(&ui.f.sub, &pct) - 5.0;
        ui.text_r(&ui.f.small, if up { "▲" } else { "▼" }, px, y, bh, &ui.wa(if up { 0.7 } else { 0.45 }));
    }
    /// Symbol (trimmed to `maxw`) followed by its market state dot.
    fn symbol(&self, ui: &Ui, q: &Quote, x: f32, y: f32, bh: f32, maxw: f32) -> f32 {
        let s = fit(ui, &ui.f.name, &display_symbol(&q.sym), maxw - 10.0);
        ui.text(&ui.f.name, &s, x, y, bh, &ui.white);
        let sw = ui.p.width(&ui.f.name, &s);
        state_dot(ui, market(q, now()), x + sw + 6.5, y + bh / 2.0 + 0.5);
        sw + 12.0
    }

    /// Row: symbol and name, sparkline, price and change.
    fn row(&self, ui: &mut Ui, i: usize, x0: f32, x1: f32, y: f32, a: f32, spark: f32, live: bool) {
        let Some(q) = self.quotes.get(i) else { return };
        let id = 100 + i as u32;
        let r = rect(x0 - 10.0, y - 4.0, x1 + 10.0, y + ROW - 6.0);
        // With a big chart above or beside, the row of the shown quote is highlighted
        let on = i == self.sel && matches!(desk::sz(Kind::Stocks), desk::Sz::Column | desk::Sz::ExtraLarge);
        if on { unsafe { ui.rt.FillRoundedRectangle(&rrect(r, 10.0), &ui.wa(0.07 * a)); } }
        if live { ui.hit(r, id); if !on { ui.card_k(r, ui.heat(id) * a); } }
        if a < 0.01 { return; }
        let en = i18n::en();
        popup::push_alpha(ui.rt, a);
        // Without a chart, the name extends up to the price
        let price = fmt_price(q, en);
        let spark_x = x0 + SPARK_X - PAD;
        let name_w = if self.cfg.chart { SPARK_X - PAD - 12.0 } else { x1 - x0 - ui.p.width(&ui.f.name, &price) - 16.0 };
        self.symbol(ui, q, x0, y + 3.0, 20.0, name_w);
        ui.text(&ui.f.sub, &fit(ui, &ui.f.sub, &q.name, name_w), x0, y + 24.0, 18.0, &ui.dim);
        if self.cfg.chart { sparkline(ui, q, spark_x, y + 6.0, SPARK_W.min(x1 - spark_x - 112.0), 32.0, spark, self.cfg.period == Period::Day, false); }
        ui.text_r(&ui.f.name, &price, x1, y + 3.0, 20.0, &ui.white);
        self.change_r(ui, q, x1, y + 24.0, 18.0);
        crate::popup::pop_layer(&ui.rt);
    }

    /// Tile (Small, Medium, Band): symbol and change, name if it fits, big price and chart.
    fn tile(&self, ui: &mut Ui, d: &DFonts, i: usize, r: D2D_RECT_F, a: f32, spark: f32, live: bool) {
        let Some(q) = self.quotes.get(i) else { return };
        let id = 100 + i as u32;
        let hr = rect(r.left - 10.0, r.top - 6.0, r.right + 10.0, r.bottom + 4.0);
        if live { ui.hit(hr, id); ui.card_k(hr, ui.heat(id) * a); }
        if a < 0.01 { return; }
        let en = i18n::en();
        popup::push_alpha(ui.rt, a);
        let pw = ui.p.width(&ui.f.sub, &self.change(q, en)) + 18.0;
        self.symbol(ui, q, r.left, r.top, 20.0, r.right - r.left - pw);
        self.change_r(ui, q, r.right, r.top + 1.0, 20.0);
        let mut y = r.top + 22.0;
        let with_name = r.bottom - r.top >= 112.0 || !self.cfg.chart;
        if with_name { ui.text(&ui.f.sub, &fit(ui, &ui.f.sub, &q.name, r.right - r.left), r.left, y, 18.0, &ui.dim); y += 18.0; }
        let price = fmt_price(q, en);
        let pf = if ui.p.width(&d.big, &price) <= r.right - r.left { &d.big } else { &ui.f.val };
        ui.text(pf, &price, r.left, y, 30.0, &ui.white);
        y += 34.0;
        if self.cfg.chart && r.bottom - y >= 18.0 { sparkline(ui, q, r.left, y, r.right - r.left, r.bottom - y, spark, self.cfg.period == Period::Day, false); }
        crate::popup::pop_layer(&ui.rt);
    }

    /// Narrow row (Tall): symbol and price; below, a short sparkline and the change.
    fn narrow(&self, ui: &mut Ui, i: usize, x0: f32, x1: f32, y: f32, sh: f32, a: f32, spark: f32, live: bool) {
        let Some(q) = self.quotes.get(i) else { return };
        let id = 100 + i as u32;
        let r = rect(x0 - 10.0, y - 4.0, x1 + 10.0, y + sh - 6.0);
        if live { ui.hit(r, id); ui.card_k(r, ui.heat(id) * a); }
        if a < 0.01 { return; }
        let en = i18n::en();
        popup::push_alpha(ui.rt, a);
        let price = fmt_price(q, en);
        let pw = ui.p.width(&ui.f.name, &price) + 8.0;
        self.symbol(ui, q, x0, y + 3.0, 20.0, x1 - x0 - pw);
        ui.text_r(&ui.f.name, &price, x1, y + 3.0, 20.0, &ui.white);
        let cw = ui.p.width(&ui.f.sub, &self.change(q, en)) + 22.0;
        if self.cfg.chart { sparkline(ui, q, x0, y + 28.0, (x1 - x0 - cw).min(70.0), 14.0, spark, self.cfg.period == Period::Day, false); }
        else { ui.text(&ui.f.sub, &fit(ui, &ui.f.sub, &q.name, x1 - x0 - cw), x0, y + 24.0, 18.0, &ui.dim); }
        self.change_r(ui, q, x1, y + 24.0, 18.0);
        crate::popup::pop_layer(&ui.rt);
    }

    /// One-line row (Large): symbol, sparkline, price and change; the selected one highlighted.
    fn mini(&self, ui: &mut Ui, i: usize, x0: f32, x1: f32, y: f32, sh: f32, a: f32, spark: f32, live: bool) {
        let Some(q) = self.quotes.get(i) else { return };
        let id = 200 + i as u32;
        let r = rect(x0 - 10.0, y, x1 + 10.0, y + sh - 2.0);
        let on = i == self.sel;
        if live { ui.hit(r, id); }
        if on { unsafe { ui.rt.FillRoundedRectangle(&rrect(r, 8.0), &ui.wa(0.07 * a)); } }
        else if live { ui.card_k(r, ui.heat(id) * a); }
        if a < 0.01 { return; }
        let en = i18n::en();
        popup::push_alpha(ui.rt, a);
        let my = y + (sh - 2.0) / 2.0 - 10.0;
        let cx = x1 - 66.0;
        self.symbol(ui, q, x0, my, 20.0, 84.0);
        if self.cfg.chart { sparkline(ui, q, x0 + 86.0, my + 3.0, (cx - 96.0 - (x0 + 86.0)).max(20.0) - 18.0, 14.0, spark, self.cfg.period == Period::Day, false); }
        ui.text_r(&ui.f.name, &fmt_price(q, en), cx - 8.0, my, 20.0, &ui.white);
        self.change_r(ui, q, x1, my + 1.0, 20.0);
        crate::popup::pop_layer(&ui.rt);
    }

    /// Market state on one line: "● Open · 17:35" (no time in pre/after-hours, where `ext_line` shows
    /// that price below). Right-aligned at `x1`.
    fn status_r(&self, ui: &Ui, q: &Quote, x1: f32, y: f32) -> f32 {
        let m = market(q, now());
        let label = i18n::t(m.label());
        let s = match m { Market::Pre | Market::Post => label.to_string(), _ if q.time > 0 => format!("{label} · {}", fmt_clock(q.time, now(), self.off)), _ => label.to_string() };
        let tw = ui.p.width(&ui.f.sub, &s);
        ui.text_r(&ui.f.sub, &s, x1, y, 16.0, &ui.dim);
        state_dot(ui, m, x1 - tw - 8.0, y + 8.5);
        tw + 14.0
    }
    /// Pre-market or after-hours price and change, if Yahoo provides a different one.
    fn ext_line(&self, q: &Quote) -> Option<String> {
        let m = market(q, now());
        if !matches!(m, Market::Pre | Market::Post) || q.ext <= 0.0 || (q.ext / q.price - 1.0).abs() < 1e-5 { return None; }
        let en = i18n::en();
        Some(format!("{} {}", fmt_price(&Quote { price: q.ext, ..q.clone() }, en), fmt_pct((q.ext / q.price - 1.0) * 100.0, en)))
    }

    /// Crosshair over the big chart: follows the mouse with the nearest point's price and time.
    fn crosshair(&self, ui: &mut Ui, q: &Quote, x0: f32, y0: f32, w: f32, h: f32) {
        let id = 300;
        ui.hit(rect(x0, y0 - 6.0, x0 + w, y0 + h + 6.0), id);
        let (mut hk, (mut mx, _)) = (ui.heat(id), desk::mouse_at());
        // Widget screenshots: mouse "placed" on a chart point
        if desk::shot() {
            if let Some(f) = std::env::var("MACBAR_WIDGETSHOT_CRUZ").ok().and_then(|v| v.parse::<f32>().ok()) { hk = 1.0; mx = x0 + w * f.clamp(0.0, 1.0); }
        }
        self.chart_hover.set(hk > 0.01);
        if hk <= 0.01 || mx < x0 - 2.0 || mx > x0 + w + 2.0 || q.closes.len() < 2 { return; }
        let day = self.cfg.period == Period::Day;
        let (pts, _, _) = chart_pts(q, x0, y0, w, h, day);
        let Some(j) = (0..pts.len()).min_by(|&a, &b| (pts[a].0 - mx).abs().total_cmp(&(pts[b].0 - mx).abs())) else { return };
        let (px, py) = pts[j];
        let en = i18n::en();
        let mut label = fmt_price(&Quote { price: q.closes[j] as f64, ..q.clone() }, en);
        if let Some(&t) = q.times.get(j) {
            let when = match self.cfg.period {
                // The 5-day period always shows the weekday
                Period::Day | Period::Week => fmt_clock(t, if day { now() } else { t + 86400 }, self.off),
                _ => { let (_, m, dm) = deskw3::civil_from_days((t + self.off).div_euclid(86400)); i18n::day_month_short(dm, m as usize - 1) }
            };
            label = format!("{label} · {when}");
        }
        popup::push_alpha(ui.rt, hk);
        unsafe {
            ui.rt.FillRectangle(&rect(px - 0.5, y0 - 2.0, px + 0.5, y0 + h + 2.0), &ui.wa(0.45));
            ui.rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: px, Y: py }, radiusX: 3.4, radiusY: 3.4 }, &ui.white);
        }
        // Label above or below the chart (opposite the point), kept inside
        let lw = ui.p.width(&ui.f.small, &label) + 16.0;
        let bx = (px - lw / 2.0).clamp(x0, x0 + w - lw);
        let by = if py < y0 + h / 2.0 { y0 + h - 20.0 } else { y0 };
        unsafe { ui.rt.FillRoundedRectangle(&rrect(rect(bx, by, bx + lw, by + 20.0), 10.0), &ui.chip()); }
        ui.text_c(&ui.f.small, &label, bx + lw / 2.0, by + 2.0, 16.0, &ui.white);
        crate::popup::pop_layer(&ui.rt);
    }

    /// Selected quote, large: symbol and name, price, market state, change and a `ch`-tall chart. With
    /// `detail`, open, day range, previous close and volume below (if Yahoo provides them).
    fn feature(&self, ui: &mut Ui, d: &DFonts, x0: f32, x1: f32, y: f32, ch: f32, k: f32, detail: bool) -> f32 {
        let Some(q) = self.quotes.get(self.sel).or_else(|| self.quotes.first()) else { return y };
        let q = q.clone();
        let i = self.quotes.iter().position(|x| x.sym == q.sym).unwrap_or(0);
        let en = i18n::en();
        let id = 100 + i as u32;
        let hot = ui.heat(id);
        let pw = ui.p.width(&ui.f.sub, &self.change(&q, en)) + 18.0;
        let sx = x0 + self.symbol(ui, &q, x0, y, 20.0, 140.0);
        let sym = display_symbol(&q.sym);
        if q.name != sym { ui.text(&ui.f.sub, &fit(ui, &ui.f.sub, &q.name, x1 - sx - pw), sx, y + 1.0, 20.0, &ui.dim); }
        self.change_r(ui, &q, x1, y + 1.0, 20.0);
        let price = fmt_price(&q, en);
        let pf = if detail { &d.huge } else { &d.big };
        ui.text(pf, &price, x0, y + 24.0, if detail { 44.0 } else { 30.0 }, &ui.white);
        // Right of the price: market state and, below, the extended-hours price or the day range
        let rx0 = x0 + ui.p.width(pf, &price) + 22.0;
        if x1 - rx0 >= 96.0 {
            let ty = y + if detail { 26.0 } else { 22.0 };
            self.status_r(ui, &q, x1, ty);
            if let Some(e) = self.ext_line(&q) {
                ui.text_r(&ui.f.sub, &fit(ui, &ui.f.sub, &e, x1 - rx0), x1, ty + 17.0, 16.0, &ui.white);
            } else if !detail {
                range_bar(ui, &q, rx0.max(x1 - 170.0), x1, ty + 24.0, x1 - rx0 >= 150.0);
            }
        }
        let y0 = y;
        let mut y = y + if detail { 74.0 } else { 58.0 };
        if self.cfg.chart || detail {
            sparkline(ui, &q, x0, y, x1 - x0, ch, k, self.cfg.period == Period::Day, true);
            // Clicking the big quote opens its page (the chart with its crosshair sits on top)
            ui.hit(rect(x0 - 10.0, y0 - 6.0, x1 + 10.0, y + ch + 6.0), id);
            if hot > 0.01 { ui.card_k(rect(x0 - 10.0, y0 - 6.0, x1 + 10.0, y - 6.0), hot * 0.6); }
            if k > 0.98 { self.crosshair(ui, &q, x0, y, x1 - x0, ch); }
            y += ch + 12.0;
        } else {
            ui.hit(rect(x0 - 10.0, y0 - 6.0, x1 + 10.0, y - 6.0), id);
            if hot > 0.01 { ui.card_k(rect(x0 - 10.0, y0 - 6.0, x1 + 10.0, y - 6.0), hot * 0.6); }
        }
        if detail {
            // Two data columns (grey label and value); missing fields are skipped, day range as a bar
            let num = |v: f64| if v > 0.0 { Some(fmt_num(v, decimals(v, &q.currency), en)) } else { None };
            let open_lbl = if self.cfg.period == Period::Day { if q.crypto { i18n::t("Hace 24 h") } else { i18n::t("Apertura") } } else { i18n::t("Inicio del periodo") };
            let wk = match (num(q.wk_high), num(q.wk_low)) { (Some(h), Some(l)) => Some(format!("{h} / {l}")), _ => None };
            let range = (q.low > 0.0 && q.high > q.low).then(String::new);
            let cells: Vec<(&str, String, bool)> = [
                (open_lbl, num(if q.crypto { q.prev } else { q.open }), false),
                (i18n::t("Rango del día"), range, true),
                (i18n::t("Cierre anterior"), if q.crypto { None } else { num(q.prev) }, false),
                (i18n::t("Volumen"), (q.volume > 0.0).then(|| fmt_volume(q.volume, en)), false),
                (i18n::t("52 semanas"), wk, false),
            ].into_iter().filter_map(|(l, v, bar)| v.map(|v| (l, v, bar))).take(4).collect();
            let cw = (x1 - x0 - 20.0) / 2.0;
            for (j, (lbl, val, bar)) in cells.iter().enumerate() {
                let (cx, cy) = (x0 + (j % 2) as f32 * (cw + 20.0), y + (j / 2) as f32 * 40.0);
                ui.text(&ui.f.small, &fit(ui, &ui.f.small, lbl, cw), cx, cy, 15.0, &ui.dim);
                if *bar { range_bar(ui, &q, cx, cx + cw, cy + 26.0, true); }
                else { ui.text(&ui.f.name, &fit(ui, &ui.f.name, val, cw), cx, cy + 16.0, 20.0, &ui.white); }
            }
            y += cells.len().div_ceil(2) as f32 * 40.0;
        }
        y
    }
}

impl Widget for StocksW {
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, dt: f32) {
        let l = desk::lay(Kind::Stocks);
        let (w, h) = (l.w, l.h);
        SEEN.store(now(), Ordering::Relaxed);
        self.sync();
        self.hovering = ui.hover.is_some_and(|id| id >= 100);
        self.chart_hover.set(false);
        let status = match (self.offline, self.fetched > 0) {
            (true, true) => format!("{} · {}", i18n::t("Sin conexión"), fmt_ago(now() - self.fetched)),
            (true, false) => i18n::t("Sin conexión").to_string(),
            (false, true) => fmt_ago(now() - self.fetched),
            _ => String::new(),
        };
        // For periods other than the day, say which (the change covers that range)
        let status = match (self.cfg.period, status.is_empty()) {
            (Period::Day, _) => status,
            (p, true) => i18n::t(p.label()).to_string(),
            (p, false) => format!("{} · {status}", i18n::t(p.label())),
        };
        // Small and Tall: only the data time (or offline); nothing else fits
        let status = if (l.sz == desk::Sz::Small || l.sz == desk::Sz::Tall) && ui.p.width(&ui.f.sub, &status) > w - 2.0 * PAD - 60.0 {
            if self.offline { i18n::t("Sin conexión").to_string() } else { String::new() }
        } else { status };
        header(ui, d, i18n::t("Bolsa"), &status, w);
        ui.hit(rect(0.0, 0.0, w, LIST_TOP - 8.0), 1);
        if self.quotes.is_empty() {
            let msg = if self.offline { i18n::t("Sin conexión") } else { i18n::t("Cargando cotizaciones…") };
            ui.glyph(&d.glyph_l, "\u{E9D2}", w / 2.0 - 20.0, h / 2.0 - 30.0, 40.0, 40.0, &ui.faint);
            ui.text_c(&ui.f.sub, msg, w / 2.0, h / 2.0 + 14.0, 18.0, &ui.dim);
            self.moving = false;
            return;
        }
        let n = self.quotes.len();
        let mut moving = false;
        let (per, look) = stocks_grid(l.sz);
        let pages = self.pages();
        let tape = self.tape_on();
        let dots_h = if pages > 1 { 22.0 } else { 6.0 };
        // List area (plus, in Large and XL, the selected quote's big chart)
        let sel_k = self.sel_at.map(|a| popup::ease_out((a.elapsed().as_secs_f32() / 0.7).min(1.0))).unwrap_or_else(|| ez(t, 0.3, 0.9));
        moving |= sel_k < 1.0;
        let (lx0, lx1, ltop, lbottom) = match l.sz {
            desk::Sz::Large | desk::Sz::Column => {
                // In Column with fewer quotes than rows, the chart takes the spare space
                let ch = if l.sz == desk::Sz::Column { 62.0 + per.saturating_sub(n) as f32 * ROW } else { 62.0 };
                let y = self.feature(ui, d, PAD, w - PAD, LIST_TOP - 2.0, ch, sel_k, false);
                if l.sz == desk::Sz::Column { unsafe { ui.rt.FillRectangle(&rect(PAD, y - 6.0, w - PAD, y - 6.0 + 1.0 / ui.s), &ui.wa(0.08)); } }
                (PAD, w - PAD, y + if l.sz == desk::Sz::Column { 6.0 } else { -4.0 }, h - dots_h)
            }
            desk::Sz::ExtraLarge => {
                let split = 360.0;
                self.feature(ui, d, split + 2.0 * PAD, w - PAD, LIST_TOP - 2.0, 118.0, sel_k, true);
                unsafe { ui.rt.FillRectangle(&rect(split + PAD, LIST_TOP, split + PAD + 1.0 / ui.s, h - PAD), &ui.wa(0.08)); }
                (PAD, split, LIST_TOP, h - dots_h)
            }
            _ => (PAD, w - PAD, LIST_TOP, h - dots_h),
        };
        // Slot per quote
        let tile_gap = 2.0 * PAD;
        let slot_h = match look { Look::Tile => lbottom - ltop - 8.0, Look::Row => ROW, Look::Narrow | Look::Mini => (lbottom - ltop) / per.min(n).max(1) as f32 };
        let tile_w = (lx1 - lx0 - tile_gap * (per - 1) as f32) / per as f32;
        if tape {
            // Band with more quotes than fit: auto-scrolling tape, paused on hover
            if !self.hovering { self.tape += dt * TAPE_SPEED; }
            let stride = tile_w + tile_gap;
            let total = n as f32 * stride;
            let off = self.tape.rem_euclid(total);
            unsafe { ui.rt.PushAxisAlignedClip(&rect(lx0 - 12.0, ltop - 8.0, lx1 + 12.0, lbottom), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); }
            push_hfade(ui.rt, lx0 - 12.0, lx1 + 12.0, 34.0);
            for i in 0..n {
                let mut x = lx0 + i as f32 * stride - off;
                if x < lx0 - stride { x += total; }
                if x > lx1 + 12.0 { continue; }
                let k = ez(t, 0.08 + 0.07 * (i.min(per)) as f32, 0.5);
                let spark = ez(t, 0.25 + 0.08 * (i.min(per)) as f32, 0.9);
                let live = k > 0.5 && x + tile_w > lx0 && x < lx1;
                self.tile(ui, d, i, rect(x, ltop + 16.0 * (1.0 - k), x + tile_w, ltop + 16.0 * (1.0 - k) + slot_h), k, spark, live);
            }
            unsafe { crate::popup::pop_layer(&ui.rt); ui.rt.PopAxisAlignedClip(); }
            self.moving = true;
            return;
        }
        let place = |s: usize| -> (f32, f32) {
            match look { Look::Tile => (lx0 + s as f32 * (tile_w + tile_gap), ltop), Look::Narrow => (lx0, ltop + s as f32 * slot_h + ((slot_h - 50.0) / 2.0).max(0.0)), _ => (lx0, ltop + s as f32 * slot_h) }
        };
        let draw = |me: &Self, ui: &mut Ui, i: usize, s: usize, dy: f32, a: f32, spark: f32, live: bool| {
            let (x, y) = place(s);
            match look {
                Look::Tile => me.tile(ui, d, i, rect(x, y + dy, x + tile_w, y + dy + slot_h), a, spark, live),
                Look::Row => me.row(ui, i, lx0, lx1, y + dy, a, spark, live),
                Look::Narrow => me.narrow(ui, i, lx0, lx1, y + dy, slot_h, a, spark, live),
                Look::Mini => me.mini(ui, i, lx0, lx1, y + dy, slot_h, a, spark, live),
            }
        };
        unsafe { ui.rt.PushAxisAlignedClip(&rect(0.0, ltop - 8.0, if l.sz == desk::Sz::ExtraLarge { lx1 + PAD / 2.0 } else { w }, lbottom), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); }
        let e = self.prev.map(|(_, at)| at.elapsed().as_secs_f32() / SLIDE_S);
        if e.is_some_and(|e| e >= 1.0 + 0.06 * per as f32) { self.prev = None; }
        let stag = |e: f32, r: usize| popup::ease_out((e - 0.06 * r as f32).clamp(0.0, 1.0));
        if let (Some((old, _)), Some(e)) = (self.prev, e) {
            for s in 0..per {
                let k = stag(e * 1.1, s);
                let i = old * per + s;
                if i < n { draw(self, ui, i, s, -20.0 * k, 1.0 - k, 1.0, false); }
            }
            moving = true;
        }
        for s in 0..per {
            let i = self.page * per + s;
            if i >= n { break; }
            let k = match e { Some(e) => stag(e * 0.95 - 0.12, s), None => ez(t, 0.08 + 0.07 * s as f32, 0.5) };
            // Sparkline draws left to right on entry
            let spark = match e { Some(_) => k, None => ez(t, 0.25 + 0.08 * s as f32, 0.9) };
            draw(self, ui, i, s, 16.0 * (1.0 - k), k, spark, k > 0.5);
            // Thin line between rows (tiles have none)
            if look == Look::Row && s + 1 < per && i + 1 < n {
                let ly = ltop + (s + 1) as f32 * slot_h - 5.5;
                unsafe { ui.rt.FillRectangle(&rect(lx0, ly, lx1, ly + 1.0 / ui.s), &ui.wa(0.08 * k)); }
            }
            if look == Look::Narrow && s + 1 < per && i + 1 < n {
                let ly = ltop + (s + 1) as f32 * slot_h - 5.0;
                unsafe { ui.rt.FillRectangle(&rect(lx0, ly, lx1, ly + 1.0 / ui.s), &ui.wa(0.08 * k)); }
            }
        }
        unsafe { ui.rt.PopAxisAlignedClip(); }
        moving |= approach(&mut self.dot, self.page as f32, dt, 0.09);
        page_dots(ui, pages, self.dot, (lx0 + lx1) / 2.0, h - 14.0);
        self.moving = moving || t < 1.4;
    }
    fn layouts(&self) -> bool { true }
    fn click(&mut self, id: Option<u32>, right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> {
        let id = id?;
        if right { return (id == 1).then(|| Box::new(edit_symbols) as Box<dyn FnOnce()>); }
        match id {
            // Big chart: opens the shown quote's page
            300 => {
                let url = quote_page(&self.quotes.get(self.sel).or_else(|| self.quotes.first())?.sym);
                return Some(Box::new(move || sys::open(&url)));
            }
            // Large rows: move that quote into the big chart
            i if i >= 200 => {
                let s = (i - 200) as usize;
                if s < self.quotes.len() && s != self.sel { self.sel = s; self.sel_at = Some(Instant::now()); self.turned = Instant::now(); self.moving = true; }
            }
            i if i >= 100 => {
                let s = (i - 100) as usize;
                // Column and XL: first click moves the row into the big chart; once selected, opens Yahoo
                if matches!(desk::sz(Kind::Stocks), desk::Sz::Column | desk::Sz::ExtraLarge) && s != self.sel && s < self.quotes.len() {
                    self.sel = s; self.sel_at = Some(Instant::now()); self.turned = Instant::now(); self.moving = true;
                    return None;
                }
                let url = quote_page(&self.quotes.get(s)?.sym);
                return Some(Box::new(move || sys::open(&url)));
            }
            i if i >= 10 => self.turn((i - 10) as usize),
            1 => FORCE.store(true, Ordering::Relaxed),
            _ => {}
        }
        None
    }
    fn wheel(&mut self, d: i32) -> bool {
        // On the tape, the wheel moves one quote forward or back
        if self.tape_on() {
            let l = desk::lay(Kind::Stocks);
            let per = self.per() as f32;
            let stride = (l.w - 2.0 * PAD - 2.0 * PAD * (per - 1.0)) / per + 2.0 * PAD;
            self.tape += if d > 0 { -stride } else { stride };
            return true;
        }
        let n = self.pages();
        if n < 2 { return false; }
        self.turn(if d > 0 { self.page + n - 1 } else { self.page + 1 });
        true
    }
    fn tick(&mut self) -> bool {
        SEEN.store(now(), Ordering::Relaxed);
        let mut r = self.sync();
        if self.hovering { self.turned = Instant::now(); }
        if self.pages() > 1 && self.turned.elapsed().as_secs_f32() >= TURN_S { self.turn(self.page + 1); r = true; }
        let m = now() / 60;
        if m != self.minute { self.minute = m; self.off = news::local_offset(); r = true; }
        r
    }
    fn animating(&self, t: f32) -> bool { t < 1.5 || self.moving || self.tape_on() }
    fn smooth(&self) -> bool { self.moving && !self.tape_on() }
    fn follows_mouse(&self) -> bool { self.chart_hover.get() }
    fn frame_ms(&self) -> u32 { if self.tape_on() { 33 } else { 16 } }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHART: &str = r#"{"chart":{"result":[{"meta":{"currency":"EUR","symbol":"^IBEX","exchangeName":"MCE","instrumentType":"INDEX","regularMarketTime":1795192531,"regularMarketPrice":18873.1,"regularMarketChangePercent":-1.632,"longName":"IBEX 35","shortName":"IBEX 35","chartPreviousClose":19186.2,"previousClose":19186.2,"currentTradingPeriod":{"pre":{"timezone":"CET"}}},"timestamp":[1795161600,1795161900,1795162200],"indicators":{"quote":[{"open":[19000.5,19010.0,null],"close":[19005.25,null,18990.0],"volume":[0,0,0]}]}}],"error":null}}"#;

    #[test]
    fn yahoo_chart() {
        let q = parse_chart(CHART, "^IBEX").unwrap();
        assert_eq!(q.sym, "^IBEX");
        assert_eq!(q.name, "IBEX 35");
        assert_eq!(q.currency, "EUR");
        assert!(q.index);
        assert_eq!(q.price, 18873.1);
        assert_eq!(q.prev, 19186.2);
        assert_eq!(q.time, 1795192531);
        assert_eq!(q.closes, vec![19005.25, 18990.0], "los null se saltan y no se lee «open»");
        assert!((q.change_pct() + 1.6319).abs() < 0.001);
        // Detail: open is the first "open"; missing fields stay 0 (hidden)
        assert_eq!((q.open, q.high, q.low, q.volume), (19000.5, 0.0, 0.0, 0.0));
        let j = r#"{"chart":{"result":[{"meta":{"regularMarketPrice":10,"regularMarketDayHigh":11.5,"regularMarketDayLow":9.25,"regularMarketVolume":28400000,"fiftyTwoWeekHigh":14,"fiftyTwoWeekLow":7}}]}}"#;
        let q = parse_chart(j, "X").unwrap();
        assert_eq!((q.high, q.low, q.volume, q.wk_high, q.wk_low, q.open), (11.5, 9.25, 28_400_000.0, 14.0, 7.0, 0.0));
        // Stock with an escaped name and no previous close in the chart
        let j = r#"{"chart":{"result":[{"meta":{"currency":"USD","instrumentType":"EQUITY","regularMarketPrice":228.41,"previousClose":227.23,"shortName":"Café \"Co\" INC."},"indicators":{"quote":[{"close":[1.5e2,2.0E2]}],"adjclose":[{"adjclose":[9,9]}]}}],"error":null}}"#;
        let q = parse_chart(j, "CAFE").unwrap();
        assert_eq!(q.name, "Café \"Co\" INC.");
        assert!(!q.index);
        assert_eq!(q.prev, 227.23);
        assert_eq!(q.closes, vec![150.0, 200.0]);
        // Unknown symbol
        assert!(parse_chart(r#"{"chart":{"result":null,"error":{"code":"Not Found"}}}"#, "NOPE").is_none());
        assert!(parse_chart("<html>", "X").is_none());
    }

    #[test]
    fn numbers_and_prices() {
        assert_eq!(fmt_num(18873.1, 2, false), "18.873,10");
        assert_eq!(fmt_num(18873.1, 2, true), "18,873.10");
        assert_eq!(fmt_num(1234.5, 2, false), "1234,50");
        assert_eq!(fmt_num(1234.5, 2, true), "1,234.50");
        assert_eq!(fmt_num(1234567.0, 0, false), "1.234.567");
        assert_eq!(fmt_num(0.123456, 4, false), "0,1235");
        assert_eq!(fmt_num(-5.5, 2, false), "\u{2212}5,50");
        assert_eq!(fmt_num(-0.001, 2, false), "0,00");
        let q = |p: f64, cur: &str, index: bool| Quote { sym: "X".into(), currency: cur.into(), index, price: p, prev: p, ..Default::default() };
        assert_eq!(fmt_price(&q(6.92, "EUR", false), false), "6,92 €");
        assert_eq!(fmt_price(&q(228.41, "USD", false), true), "$228.41");
        assert_eq!(fmt_price(&q(228.41, "USD", false), false), "228,41 $");
        assert_eq!(fmt_price(&q(18873.1, "EUR", true), false), "18.873,10");
        assert_eq!(fmt_price(&q(0.5, "XYZ", false), true), "0.5000 XYZ", "una moneda sin símbolo conocido, con su código");
    }

    #[test]
    fn percentages() {
        assert_eq!(fmt_pct(0.844, false), "+0,84 %");
        assert_eq!(fmt_pct(-1.116, false), "\u{2212}1,12 %");
        assert_eq!(fmt_pct(2.3, true), "+2.30%");
        assert_eq!(fmt_pct(-0.001, false), "0,00 %");
    }

    #[test]
    fn names_and_symbols() {
        assert_eq!(pretty_name("BANCO SANTANDER, S.A."), "Banco Santander");
        assert_eq!(pretty_name("IBEX 35"), "IBEX 35");
        assert_eq!(pretty_name("Apple Inc."), "Apple");
        assert_eq!(pretty_name("Bitcoin USD"), "Bitcoin USD");
        assert_eq!(pretty_name("IBERDROLA"), "Iberdrola");
        assert_eq!(pretty_name("ÑANDÚ ÁRBOLES 😀"), "Ñandú Árboles 😀");
        assert_eq!(pretty_name("😀 Inc."), "😀");
        assert!(parse_chart(r#"{"chart":{"result":[{"meta":{"regularMarketPrice":1,"shortName":"Ñ😀\u00"}}]}}"#, "X").is_some());
        assert_eq!(display_symbol("^IBEX"), "IBEX");
        assert_eq!(display_symbol("EURUSD=X"), "EURUSD");
        assert_eq!(display_symbol("SAN.MC"), "SAN.MC");
        assert_eq!(symbols_from(None), vec!["^IBEX", "SAN.MC", "AAPL", "BTC-USD"]);
        assert_eq!(symbols_from(Some(" aapl | msft,aapl, ;rm -rf, EURUSD=X ")), vec!["AAPL", "MSFT", "EURUSD=X"]);
        assert_eq!(symbols_from(Some("$$$")), symbols_from(None));
        assert_eq!(chart_url("^IBEX"), "https://query1.finance.yahoo.com/v8/finance/chart/%5EIBEX?range=1d&interval=5m");
        assert_eq!(quote_page("SAN.MC"), "https://finance.yahoo.com/quote/SAN.MC");
    }

    #[test]
    fn config() {
        // Empty widgets.ini: sample symbols, day, %, chart and every 5 min
        let c = Cfg::default();
        assert_eq!(c.syms, vec!["^IBEX", "SAN.MC", "AAPL", "BTC-USD"]);
        assert_eq!((c.period, c.amount, c.chart, c.refresh_min), (Period::Day, false, true, 5));
        let ini = |pairs: Vec<(&'static str, String)>| move |k: &str| pairs.iter().find(|p| p.0 == k).map(|p| p.1.clone());
        let c2 = Cfg {
            syms: vec!["SAN.MC".into(), "AAPL".into()],
            names: vec![("SAN.MC".into(), "Banco | Santander".into(), "Madrid~CATS".into()), ("MSFT".into(), "Microsoft".into(), "NASDAQ".into())],
            period: Period::Year, amount: true, chart: false, refresh_min: 15,
            alerts: vec![Alert { sym: "SAN.MC".into(), above: true, level: 7.25 }, Alert { sym: "MSFT".into(), above: false, level: 300.0 }],
        };
        let back = cfg_from(ini(cfg_pairs(&c2)));
        assert_eq!(back.syms, c2.syms);
        assert_eq!((back.period, back.amount, back.chart, back.refresh_min), (Period::Year, true, false, 15));
        assert_eq!(back.alerts, vec![Alert { sym: "SAN.MC".into(), above: true, level: 7.25 }], "el aviso de un valor quitado no se guarda");
        // Separators don't break saving, and names of removed symbols aren't kept
        assert_eq!(back.names, vec![("SAN.MC".to_string(), "Banco   Santander".to_string(), "Madrid CATS".to_string())]);
        // Bad values: defaults
        let c3 = cfg_from(ini(vec![("bolsa_periodo", "siglo".into()), ("bolsa_refresco", "7".into()), ("bolsa_simbolos", "".into())]));
        assert_eq!((c3.period, c3.refresh_min), (Period::Day, 5));
        assert!(c3.syms.is_empty(), "si se quitaron todos, ninguno");
        // Periods → Yahoo range/interval
        assert_eq!(chart_url_for("SAN.MC", Period::Week), "https://query1.finance.yahoo.com/v8/finance/chart/SAN.MC?range=5d&interval=30m");
        assert_eq!(chart_url_for("AAPL", Period::Month), "https://query1.finance.yahoo.com/v8/finance/chart/AAPL?range=1mo&interval=1d");
        assert_eq!(chart_url_for("AAPL", Period::Year), "https://query1.finance.yahoo.com/v8/finance/chart/AAPL?range=1y&interval=1wk");
        for p in Period::ALL { assert_eq!(Period::from_key(p.key()), p); }
        assert_eq!(market_of("SAN.MC"), "Madrid");
        assert_eq!(market_of("^IBEX"), "Índice");
        assert_eq!(market_of("BTC-USD"), "Cripto");
        assert_eq!(market_of("AAPL"), "EE. UU.");
    }

    #[test]
    fn volume_and_sizes() {
        assert_eq!(fmt_volume(28_400_000.0, false), "28,4 M");
        assert_eq!(fmt_volume(28_400_000.0, true), "28.4M");
        assert_eq!(fmt_volume(1_234_000_000.0, false), "1,2 mil M");
        assert_eq!(fmt_volume(5_600.0, true), "5.6K");
        assert_eq!(fmt_volume(950.0, false), "950");
        assert_eq!(fmt_volume(250_000_000.0, false), "250 M");
        // Every size shows at least one quote and never more than the list allows
        for s in desk::Sz::ALL { let (n, _) = stocks_grid(s); assert!((1..=MAX_SYMBOLS).contains(&n), "{s:?}"); }
        assert_eq!(stocks_grid(desk::Sz::Small), (1, Look::Tile));
        assert_eq!(stocks_grid(desk::Sz::Large), (5, Look::Mini));
    }

    #[test]
    fn change_as_amount() {
        let q = |p: f64, prev: f64, cur: &str, index: bool| Quote { sym: "X".into(), currency: cur.into(), index, price: p, prev, ..Default::default() };
        assert_eq!(fmt_change(&q(6.92, 6.998, "EUR", false), false), "\u{2212}0,08 €");
        assert_eq!(fmt_change(&q(228.41, 227.23, "USD", false), true), "+$1.18");
        assert_eq!(fmt_change(&q(11842.3, 11744.6, "EUR", true), false), "+97,70 pts", "los índices, en puntos");
        assert_eq!(fmt_change(&q(5.0, 5.0, "EUR", false), false), "0,00 €");
    }

    #[test]
    fn currencies_and_times() {
        let q = |p: f64, cur: &str| Quote { sym: "X".into(), currency: cur.into(), price: p, prev: p, ..Default::default() };
        assert_eq!(fmt_price(&q(312.5, "GBp"), false), "312,50 p", "Londres cotiza en peniques");
        assert_eq!(fmt_price(&q(38250.0, "JPY"), false), "38.250 ¥", "yenes sin céntimos");
        assert_eq!(fmt_price(&q(38250.0, "JPY"), true), "¥38,250");
        assert_eq!(fmt_price(&q(1234.5, "PLN"), false), "1234,50 PLN", "sin símbolo conocido, el código");
        assert_eq!(fmt_price(&q(56.2, "BRL"), true), "R$56.20");
        assert_eq!(fmt_price(&q(10.0, "x$"), false), "10,00", "un código raro no se enseña");
        assert_eq!(fmt_short(11874.6, false), "11.875");
        assert_eq!(fmt_short(6.92, false), "6,92");
        // Last data time in local time (UTC+1): today, within the week and before
        let off = 3600;
        let now = news_unix(2026, 11, 24, 15, 0); // Tuesday
        assert_eq!(fmt_clock(news_unix(2026, 11, 24, 16, 35) - 3600, now, off), "16:35");
        if !i18n::en() {
            assert_eq!(fmt_clock(news_unix(2026, 11, 20, 21, 0), now, off), "Vie 22:00");
            assert_eq!(fmt_clock(news_unix(2026, 11, 12, 9, 5), now, off), "12 nov 10:05");
        }
    }

    fn news_unix(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 { deskw3::days_from_civil(y, mo, d) * 86400 + (h * 3600 + mi * 60) as i64 }

    #[test]
    fn market_state() {
        // AAPL at 9:00 New York: pre-market, with today's sessions
        let j = r#"{"chart":{"result":[{"meta":{"currency":"USD","instrumentType":"EQUITY","regularMarketTime":1795467601,"regularMarketPrice":349.08,"fulldayPrice":351.19,"chartPreviousClose":342.56,"currentTradingPeriod":{"pre":{"timezone":"EST","end":1795530600,"start":1795510800,"gmtoffset":-18000},"regular":{"timezone":"EST","end":1795554000,"start":1795530600,"gmtoffset":-18000},"post":{"timezone":"EST","end":1795568400,"start":1795554000,"gmtoffset":-18000}}},"timestamp":[1795444200,1795444500,1795444800],"indicators":{"quote":[{"close":[350.42,null,350.67]}]}}]}}"#;
        let q = parse_chart(j, "AAPL").unwrap();
        assert_eq!(q.sess, [1795510800, 1795530600, 1795530600, 1795554000, 1795554000, 1795568400]);
        assert_eq!(q.times, vec![1795444200, 1795444800], "cada cierre con su hora; el null fuera con la suya");
        assert_eq!(q.ext, 351.19);
        assert_eq!(market(&q, 1795520000), Market::Pre);
        assert_eq!(market(&q, 1795540000), Market::Open);
        assert_eq!(market(&q, 1795560000), Market::Post);
        assert_eq!(market(&q, 1795570000), Market::Closed);
        assert_eq!(market(&q, 1795500000), Market::Closed);
        // Madrid: no pre-market (start = end)
        let mut m = q.clone();
        m.sess = [100, 100, 100, 200, 200, 200];
        assert_eq!((market(&m, 99), market(&m, 150), market(&m, 200)), (Market::Closed, Market::Open, Market::Closed));
        // Crypto: always; without sessions (old cache): by data recency
        assert_eq!(market(&Quote { crypto: true, ..Default::default() }, 5), Market::Always);
        assert_eq!(market(&Quote { time: 1000, ..Default::default() }, 1000 + 600), Market::Open);
        assert_eq!(market(&Quote { time: 1000, ..Default::default() }, 1000 + 3600), Market::Closed);
        // Chart before the open: the previous session, end to end (today's shifted a day)
        let xs = chart_xs(&q, true);
        assert!(xs[0] < 0.01 && (xs[1] - 600.0 / 23400.0).abs() < 1e-3, "{xs:?}");
        // Mid-session, the line reaches the current time
        let mut h = q.clone();
        h.sess = [0, 0, 1795444200, 1795444200 + 23400, 0, 0];
        h.times = vec![1795444200, 1795444200 + 11700];
        assert_eq!(chart_xs(&h, true), vec![0.0, 0.5]);
        // Without times: by order (the day spans 78 slots)
        assert_eq!(chart_xs(&Quote { closes: vec![1.0, 2.0, 3.0], ..Default::default() }, false), vec![0.0, 0.5, 1.0]);
        assert!((chart_xs(&Quote { closes: vec![1.0, 2.0], ..Default::default() }, true)[1] - 1.0 / 77.0).abs() < 1e-6);
    }

    #[test]
    fn crypto_last_24h() {
        let t0 = 1_795_392_000;
        let mut q = Quote { crypto: true, price: 64.0, prev: 50.0, closes: (0..140).map(|i| 50.0 + i as f32 * 0.1).collect(), times: (0..140).map(|i| t0 + i * 900).collect(), ..Default::default() };
        trim_24h(&mut q);
        let last = t0 + 139 * 900;
        assert_eq!(q.times.len(), 96, "24 h de 15 en 15 min");
        assert!(q.times[0] > last - 86400);
        assert!((q.prev - (50.0 + 43.0 * 0.1)).abs() < 1e-4, "el anterior es el de hace 24 h: {}", q.prev);
        assert_eq!(q.sess, [0, 0, last - 86400, last, 0, 0]);
        assert!((q.high - 64.0).abs() < 1e-4 && (q.low - (50.0 + 44.0 * 0.1)).abs() < 1e-4, "{} {}", q.high, q.low);
        assert_eq!(chart_url_for("BTC-USD", Period::Day), "https://query1.finance.yahoo.com/v8/finance/chart/BTC-USD?range=2d&interval=15m");
        assert_eq!(chart_url_for("BTC-USD", Period::Month), "https://query1.finance.yahoo.com/v8/finance/chart/BTC-USD?range=1mo&interval=1d");
        assert_eq!(market_of("ETH-EUR"), "Cripto");
    }

    #[test]
    fn price_alerts() {
        let syms: Vec<String> = ["^IBEX", "SAN.MC", "AAPL", "EURUSD=X"].iter().map(|s| s.to_string()).collect();
        let price = |s: &str| match s { "^IBEX" => Some(11842.3), "SAN.MC" => Some(6.92), "AAPL" => Some(228.41), _ => None };
        let a = |t: &str| parse_alert(t, &syms, price);
        assert_eq!(a("SAN.MC > 7,20"), Ok(Alert { sym: "SAN.MC".into(), above: true, level: 7.2 }));
        assert_eq!(a("san.mc<6.5"), Ok(Alert { sym: "SAN.MC".into(), above: false, level: 6.5 }), "pegado y en minúsculas");
        assert_eq!(a("ibex sube 12.000"), Ok(Alert { sym: "^IBEX".into(), above: true, level: 12000.0 }), "«12.000» cerca de 11.842: miles");
        assert_eq!(a("SAN.MC 7.250"), Ok(Alert { sym: "SAN.MC".into(), above: true, level: 7.25 }), "«7.250» cerca de 6,92: decimales; por encima: sube");
        assert_eq!(a("AAPL 200"), Ok(Alert { sym: "AAPL".into(), above: false, level: 200.0 }), "por debajo del precio: baja");
        assert_eq!(a("IBEX ↓ 11.500,5"), Ok(Alert { sym: "^IBEX".into(), above: false, level: 11500.5 }));
        assert_eq!(a("EURUSD 1,1"), Err("Di si sube (>) o baja (<)"), "sin precio conocido hay que decirlo");
        assert_eq!(a("EURUSD > 1,1"), Ok(Alert { sym: "EURUSD=X".into(), above: true, level: 1.1 }));
        assert_eq!(a("MSFT > 400"), Err("Ese valor no está en tu lista"));
        assert_eq!(a("SAN.MC >"), Err("Falta el precio"));
        assert_eq!(a("   "), Err("Escribe el valor y el precio"));
        // Round trip through widgets.ini
        for al in [Alert { sym: "SAN.MC".into(), above: true, level: 7.2 }, Alert { sym: "^IBEX".into(), above: false, level: 11500.5 }] {
            assert_eq!(Alert::from_key(&al.key()), Some(al));
        }
        for bad in ["SAN.MC", "SAN.MC>x", "$$>1", "A>-3", "A>NaN"] { assert_eq!(Alert::from_key(bad), None, "{bad}"); }
    }

    #[test]
    fn one_alert_per_crossing() {
        let al = Alert { sym: "X".into(), above: true, level: 7.2 };
        let run = |a: &Alert, prices: &[f64]| -> Vec<bool> {
            let mut armed = None;
            prices.iter().map(|&p| { let (s, f) = alert_step(a, armed, p); armed = Some(s); f }).collect()
        };
        // Crosses, stays above, hovers on the level (no refire), drops for real and crosses again
        assert_eq!(run(&al, &[6.9, 7.1, 7.25, 7.3, 7.19, 7.21, 7.1, 7.22]), [false, false, true, false, false, false, false, true]);
        // If already past the level when created, it waits for the next crossing
        assert_eq!(run(&al, &[7.5, 7.6, 7.0, 7.3]), [false, false, false, true]);
        let down = Alert { sym: "X".into(), above: false, level: 100.0 };
        assert_eq!(run(&down, &[105.0, 100.0, 99.0, 100.2, 101.0, 99.5]), [false, true, false, false, false, true]);
    }

    #[test]
    fn cache_round_trip() {
        let qs = demo_quotes(1_000_000);
        let (f, p, back) = cache_from_text(&cache_to_text(42, Period::Month, &qs)).unwrap();
        assert_eq!((f, p), (42, Period::Month));
        // Old caches without a period were for the day
        assert_eq!(cache_from_text("v1\t7\n").map(|c| (c.0, c.1)), Some((7, Period::Day)));
        assert_eq!(back.len(), qs.len());
        for (a, b) in back.iter().zip(&qs) {
            assert_eq!((&a.sym, &a.name, &a.currency, a.index, a.price, a.prev, a.time), (&b.sym, &b.name, &b.currency, b.index, b.price, b.prev, b.time));
            assert_eq!(a.closes, b.closes);
        }
        for (a, b) in back.iter().zip(&qs) { assert_eq!((a.open, a.high, a.low, a.volume, a.wk_high, a.wk_low), (b.open, b.high, b.low, b.volume, b.wk_high, b.wk_low)); }
        // Old 8-field caches (no detail) still load
        let old = cache_from_text("v1\t7\tdia\nAAPL\tApple\tUSD\t0\t228.41\t227.23\t5\t1,2\n").unwrap();
        assert_eq!((old.2[0].price, old.2[0].open, old.2[0].volume), (228.41, 0.0, 0.0));
        // The demo day's last point is the price
        assert!(qs.iter().all(|q| (*q.closes.last().unwrap() as f64 - q.price).abs() < 0.01 * q.price));
    }
}
