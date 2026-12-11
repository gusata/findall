//! Organizar janelas: metades, quartos, terços, maximizar, centralizar, próximo monitor.
//! Age na janela que estava em foco antes de abrir o launcher (ou numa janela escolhida
//! pelo menu de ações).

use std::sync::atomic::Ordering;

use fuzzy_matcher::skim::SkimMatcherV2;
use tauri::{AppHandle, Manager};

use crate::item::{fuzzy, Action, Item};
use crate::state::AppState;
use crate::util::fold;
use crate::win;

pub struct Layout {
    pub id: &'static str,
    pub title: &'static str,
    keywords: &'static str,
    pub glyph: &'static str,
}

const fn l(id: &'static str, title: &'static str, keywords: &'static str, glyph: &'static str) -> Layout {
    Layout { id, title, keywords, glyph }
}

pub const LAYOUTS: &[Layout] = &[
    l("left", "Metade esquerda", "esquerda left metade half", "◧"),
    l("right", "Metade direita", "direita right metade half", "◨"),
    l("top", "Metade de cima", "cima topo top metade half", "⬒"),
    l("bottom", "Metade de baixo", "baixo bottom metade half", "⬓"),
    l("maximize", "Maximizar", "maximizar maximize tela cheia fullscreen", "⬜"),
    l("almost", "Quase tela cheia", "quase almost maximizar grande", "▣"),
    l("center", "Centralizar", "centralizar center meio", "◫"),
    l("next-monitor", "Mover para o próximo monitor", "monitor tela proximo next display mover", "⇥"),
    l("top-left", "Quarto superior esquerdo", "quarto canto superior esquerdo top left", "◰"),
    l("top-right", "Quarto superior direito", "quarto canto superior direito top right", "◳"),
    l("bottom-left", "Quarto inferior esquerdo", "quarto canto inferior esquerdo bottom left", "◱"),
    l("bottom-right", "Quarto inferior direito", "quarto canto inferior direito bottom right", "◲"),
    l("left-third", "Terço esquerdo", "terco esquerdo third left", "▌"),
    l("center-third", "Terço do meio", "terco meio centro center third", "█"),
    l("right-third", "Terço direito", "terco direito third right", "▐"),
    l("left-two-thirds", "Dois terços à esquerda", "dois tercos esquerda two thirds left", "◧"),
    l("right-two-thirds", "Dois terços à direita", "dois tercos direita two thirds right", "◨"),
    l("minimize", "Minimizar", "minimizar minimize esconder", "▁"),
    l("restore", "Restaurar tamanho", "restaurar restore", "↺"),
];

fn subtitle(app: &AppHandle) -> String {
    let prev = app.state::<AppState>().previous_focus.load(Ordering::SeqCst);
    match win::window_title(prev) {
        Some(t) => format!("Organizar janela · {t}"),
        None => "Organizar a janela em foco".into(),
    }
}

fn item(x: &Layout, sub: &str, score: i64) -> Item {
    Item::new("layout", format!("layout:{}", x.id), x.title, Action::Arrange { hwnd: 0, how: x.id.into() })
        .sub(sub)
        .glyph(x.glyph)
        .score(score)
}

/// Busca normal: casa pelo nome ou por palavra-chave (só a partir de 2 letras).
pub fn search(app: &AppHandle, qf: &str, m: &SkimMatcherV2) -> Vec<Item> {
    if qf.chars().count() < 2 {
        return Vec::new();
    }
    let found: Vec<(&Layout, i64)> = LAYOUTS
        .iter()
        .filter_map(|x| {
            let by_name = fuzzy(m, &fold(x.title), qf);
            let by_kw = x.keywords.split(' ').any(|k| k.starts_with(qf)).then_some(140 + qf.len() as i64 * 10);
            Some((x, by_name.max(by_kw)? - 30))
        })
        .collect();
    if found.is_empty() {
        return Vec::new();
    }
    let sub = subtitle(app);
    found.into_iter().map(|(x, s)| item(x, &sub, s)).collect()
}

/// Modo "janela ...": lista todos os layouts (ou filtra).
pub fn list(app: &AppHandle, qf: &str) -> Vec<Item> {
    let sub = subtitle(app);
    LAYOUTS
        .iter()
        .filter(|x| qf.is_empty() || fold(x.title).contains(qf) || x.keywords.split(' ').any(|k| k.starts_with(qf)))
        .map(|x| item(x, &sub, 0))
        .collect()
}

