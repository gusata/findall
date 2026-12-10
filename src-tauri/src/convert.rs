//! Conversões: unidades (local) e moedas (cotação de open.er-api.com, cacheada).

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::item::{Action, Item};
use crate::util::{ago, now};

#[derive(Serialize, Deserialize, Clone)]
pub struct Rates {
    /// Valor de 1 USD em cada moeda.
    pub rates: HashMap<String, f64>,
    pub fetched_at: u64,
}

impl Rates {
    pub fn load(path: &Path) -> Option<Self> {
        serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
    }

    pub fn fetch(path: &Path) -> Option<Self> {
        #[derive(Deserialize)]
        struct Resp {
            result: String,
            rates: HashMap<String, f64>,
        }
        let r: Resp = ureq::get("https://open.er-api.com/v6/latest/USD")
            .timeout(Duration::from_secs(8))
            .call()
            .ok()?
            .into_json()
            .ok()?;
        if r.result != "success" {
            return None;
        }
        let rates = Self { rates: r.rates, fetched_at: now() };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, serde_json::to_string(&rates).unwrap());
        Some(rates)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Dim {
    Len,
    Mass,
    Vol,
    Data,
    Time,
    Speed,
    Area,
}

enum Unit {
    Lin(Dim, f64, &'static str),
    Temp(char),
    Cur(String),
}

fn linear(s: &str) -> Option<(Dim, f64, &'static str)> {
    use Dim::*;
    Some(match s {
        "mm" => (Len, 0.001, "mm"),
        "cm" => (Len, 0.01, "cm"),
        "m" | "metro" | "metros" => (Len, 1.0, "m"),
        "km" | "quilometro" | "quilometros" | "quilômetro" | "quilômetros" => (Len, 1000.0, "km"),
        "in" | "pol" | "polegada" | "polegadas" | "inch" | "inches" => (Len, 0.0254, "in"),
        "ft" | "pe" | "pes" | "pés" | "feet" | "foot" => (Len, 0.3048, "ft"),
        "yd" | "jarda" | "jardas" => (Len, 0.9144, "yd"),
        "mi" | "milha" | "milhas" | "mile" | "miles" => (Len, 1609.344, "mi"),
        "nmi" => (Len, 1852.0, "nmi"),
        "mg" => (Mass, 1e-6, "mg"),
        "g" | "grama" | "gramas" => (Mass, 1e-3, "g"),
        "kg" | "quilo" | "quilos" => (Mass, 1.0, "kg"),
        "t" | "ton" | "tonelada" | "toneladas" => (Mass, 1000.0, "t"),
        "lb" | "lbs" | "libra" | "libras" => (Mass, 0.45359237, "lb"),
        "oz" | "onça" | "onças" => (Mass, 0.028349523125, "oz"),
        "ml" => (Vol, 1e-3, "ml"),
        "l" | "litro" | "litros" => (Vol, 1.0, "L"),
        "gal" | "galao" | "galão" | "galoes" | "galões" => (Vol, 3.785411784, "gal"),
        "floz" => (Vol, 0.0295735295625, "fl oz"),
        "xicara" | "xícara" | "xicaras" | "xícaras" | "cup" | "cups" => (Vol, 0.24, "xícaras"),
        "m3" => (Vol, 1000.0, "m³"),
        "bit" | "bits" => (Data, 0.125, "bit"),
        "b" | "byte" | "bytes" => (Data, 1.0, "B"),
        "kb" => (Data, 1e3, "KB"),
        "mb" => (Data, 1e6, "MB"),
        "gb" => (Data, 1e9, "GB"),
        "tb" => (Data, 1e12, "TB"),
        "kib" => (Data, 1024.0, "KiB"),
        "mib" => (Data, 1048576.0, "MiB"),
        "gib" => (Data, 1073741824.0, "GiB"),
        "tib" => (Data, 1099511627776.0, "TiB"),
        "ms" => (Time, 1e-3, "ms"),
        "s" | "seg" | "sec" | "segundo" | "segundos" => (Time, 1.0, "s"),
        "min" | "minuto" | "minutos" => (Time, 60.0, "min"),
        "h" | "hr" | "hora" | "horas" => (Time, 3600.0, "h"),
        "d" | "dia" | "dias" | "day" | "days" => (Time, 86400.0, "dias"),
        "sem" | "semana" | "semanas" | "week" | "weeks" => (Time, 604800.0, "semanas"),
        "mes" | "mês" | "meses" | "month" | "months" => (Time, 2629800.0, "meses"),
        "ano" | "anos" | "year" | "years" => (Time, 31557600.0, "anos"),
        "m/s" => (Speed, 1.0, "m/s"),
        "km/h" | "kmh" => (Speed, 1.0 / 3.6, "km/h"),
        "mph" => (Speed, 0.44704, "mph"),
        "kn" | "nó" | "nós" => (Speed, 0.514444, "nós"),
        "m2" => (Area, 1.0, "m²"),
        "km2" => (Area, 1e6, "km²"),
        "ha" | "hectare" | "hectares" => (Area, 1e4, "ha"),
        "acre" | "acres" => (Area, 4046.8564224, "acres"),
        "ft2" => (Area, 0.09290304, "ft²"),
        _ => return None,
    })
}

fn currency(s: &str, rates: Option<&Rates>) -> Option<String> {
    let code = match s {
        "usd" | "dolar" | "dolares" | "dólar" | "dólares" => "USD",
        "brl" | "real" | "reais" => "BRL",
        "eur" | "euro" | "euros" => "EUR",
        "gbp" => "GBP",
        "jpy" | "iene" | "ienes" => "JPY",
        _ => "",
    };
    if !code.is_empty() {
        return Some(code.into());
    }
    let up = s.to_uppercase();
    (s.len() == 3 && rates?.rates.contains_key(&up)).then_some(up)
}

fn unit(s: &str, rates: Option<&Rates>) -> Option<Unit> {
    if let Some((d, f, l)) = linear(s) {
        return Some(Unit::Lin(d, f, l));
    }
    match s {
        "c" | "celsius" => return Some(Unit::Temp('C')),
        "f" | "fahrenheit" => return Some(Unit::Temp('F')),
        "k" | "kelvin" => return Some(Unit::Temp('K')),
        _ => {}
    }
    currency(s, rates).map(Unit::Cur)
}

fn parse_num(s: &str) -> Option<f64> {
    let s = if s.contains('.') && s.contains(',') {
        s.replace('.', "").replace(',', ".")
    } else {
        s.replace(',', ".")
    };
    s.parse().ok()
}

const SEPARATORS: &[&str] = &["em", "in", "to", "para", "pra", "->", "="];

/// "10 usd em brl" → (10, "usd", Some("brl"))
fn parse(q: &str) -> Option<(f64, String, Option<String>)> {
    let s = q
        .to_lowercase()
        .replace("us$", " usd ")
        .replace("r$", " brl ")
        .replace('$', " usd ")
        .replace('€', " eur ")
        .replace('£', " gbp ")
        .replace('°', "")
        .replace("->", " -> ");
    let start = s.find(|c: char| c.is_ascii_digit())?;
    let prefix = s[..start].trim();
    let len = s[start..]
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(s.len() - start);
    let n = parse_num(&s[start..start + len])?;
    let mut words: Vec<&str> = s[start + len..]
        .split_whitespace()
        .filter(|w| !SEPARATORS.contains(w))
        .collect();
    if !prefix.is_empty() {
        if prefix.contains(' ') {
            return None;
        }
        words.insert(0, prefix);
    }
    match words.as_slice() {
        [from] => Some((n, from.to_string(), None)),
        [from, to] => Some((n, from.to_string(), Some(to.to_string()))),
        _ => None,
    }
}

fn to_kelvin(v: f64, u: char) -> f64 {
    match u {
        'C' => v + 273.15,
        'F' => (v - 32.0) * 5.0 / 9.0 + 273.15,
        _ => v,
    }
}

fn from_kelvin(v: f64, u: char) -> f64 {
    match u {
        'C' => v - 273.15,
        'F' => (v - 273.15) * 9.0 / 5.0 + 32.0,
        _ => v,
    }
}

fn fmt(v: f64, decimals: usize, trim: bool) -> String {
    let s = format!("{v:.decimals$}");
    if trim && s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

pub fn convert(q: &str, rates: Option<&Rates>, default_currency: &str) -> Option<Item> {
    let (n, from, to) = parse(q)?;
    let from = unit(&from, rates)?;
    let to = match to {
        Some(t) => unit(&t, rates)?,
        None => match &from {
            Unit::Cur(c) if c == default_currency => Unit::Cur("USD".into()),
            Unit::Cur(_) => Unit::Cur(default_currency.into()),
            _ => return None,
        },
    };
    let temp_label = |u: char| if u == 'K' { "K".to_string() } else { format!("°{u}") };
    let (value, from_l, to_l, note, money) = match (&from, &to) {
        (Unit::Lin(d1, f1, l1), Unit::Lin(d2, f2, l2)) if d1 == d2 => (n * f1 / f2, l1.to_string(), l2.to_string(), None, false),
        (Unit::Temp(a), Unit::Temp(b)) => (from_kelvin(to_kelvin(n, *a), *b), temp_label(*a), temp_label(*b), None, false),
        (Unit::Cur(a), Unit::Cur(b)) => {
            let r = rates?;
            let v = n / r.rates.get(a)? * r.rates.get(b)?;
            (v, a.clone(), b.clone(), Some(format!("cotação {}", ago(r.fetched_at))), true)
        }
        _ => return None,
    };
    let v = if money { fmt(value, 2, false) } else { fmt(value, if value.abs() >= 100.0 { 2 } else { 4 }, true) };
    let note = note.map(|n| format!(" · {n}")).unwrap_or_default();
    Some(
        Item::new("convert", "convert", format!("{v} {to_l}"), Action::Copy(v.clone()))
            .sub(format!("{} {from_l} → {to_l}{note}", fmt(n, 4, true)))
            .glyph("⇄"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title(q: &str, rates: Option<&Rates>) -> Option<String> {
        convert(q, rates, "BRL").map(|i| i.title)
    }

    #[test]
    fn units() {
        assert_eq!(title("5 km em mi", None).as_deref(), Some("3.1069 mi"));
        assert_eq!(title("30 c em f", None).as_deref(), Some("86 °F"));
        assert_eq!(title("1 gb to mb", None).as_deref(), Some("1000 MB"));
        assert_eq!(title("2 h em min", None).as_deref(), Some("120 min"));
        assert_eq!(title("10 km em kg", None), None);
        assert_eq!(title("2+2", None), None);
        assert_eq!(title("10 km", None), None);
    }

    #[test]
    fn money() {
        let r = Rates { rates: [("USD".into(), 1.0), ("BRL".into(), 5.0), ("EUR".into(), 0.9)].into(), fetched_at: now() };
        assert_eq!(title("10 usd", Some(&r)).as_deref(), Some("50.00 BRL"));
        assert_eq!(title("$10", Some(&r)).as_deref(), Some("50.00 BRL"));
        assert_eq!(title("50 reais em dolar", Some(&r)).as_deref(), Some("10.00 USD"));
        assert_eq!(title("9 eur to usd", Some(&r)).as_deref(), Some("10.00 USD"));
        assert_eq!(title("1.000,50 brl em usd", Some(&r)).as_deref(), Some("200.10 USD"));
    }
}
