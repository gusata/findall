use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn ago(ts: u64) -> String {
    let s = now().saturating_sub(ts);
    match s {
        0..=59 => "agora".into(),
        60..=3599 => format!("há {} min", s / 60),
        3600..=86399 => format!("há {} h", s / 3600),
        _ => format!("há {} dias", s / 86400),
    }
}

pub fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// "seu-nome\Documents\x" → "~\Documents\x"
pub fn pretty_path(p: &str) -> String {
    match std::env::var("USERPROFILE") {
        Ok(home) if p.to_lowercase().starts_with(&home.to_lowercase()) => format!("~{}", &p[home.len()..]),
        _ => p.to_string(),
    }
}

/// Minúsculas e sem acento: "Configurações" → "configuracoes".
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn fold() {
        assert_eq!(super::fold("Configurações"), "configuracoes");
        assert_eq!(super::fold("CÂMERA"), "camera");
    }
}
