//! Comptes Claude : chacun isolé dans son propre dossier `CLAUDE_CONFIG_DIR`.
//!
//! L'app ne lit, ne copie ni ne stocke aucun identifiant : elle crée seulement le
//! dossier et y lance `claude`, où l'utilisateur fait `/login` lui-même.

use std::path::{Path, PathBuf};

use egui::Color32;
use serde::{Deserialize, Serialize};

use crate::theme::ThemeMode;

/// Couleur d'un compte (maquette §4), avec variante foncée pour le thème clair.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum AccountColor {
    Orange,
    Blue,
    Green,
    Violet,
    Yellow,
    Pink,
}

impl AccountColor {
    pub const ALL: [AccountColor; 6] =
        [Self::Orange, Self::Blue, Self::Green, Self::Violet, Self::Yellow, Self::Pink];

    pub fn color(self, mode: ThemeMode) -> Color32 {
        let (dark, light) = match self {
            Self::Orange => (0xD97757, 0xB8582F),
            Self::Blue => (0x5B9BD5, 0x2F6FA8),
            Self::Green => (0x6BBF7A, 0x3C8A4A),
            Self::Violet => (0xB48EDB, 0x7A4FB0),
            Self::Yellow => (0xE0B44C, 0x9A7414),
            Self::Pink => (0xE06C8A, 0xB03A5B),
        };
        let v: u32 = if mode == ThemeMode::Dark { dark } else { light };
        Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Orange => "Orange",
            Self::Blue => "Bleu",
            Self::Green => "Vert",
            Self::Violet => "Violet",
            Self::Yellow => "Jaune",
            Self::Pink => "Rose",
        }
    }
}

/// Un compte Claude (abonnement Pro/Max).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub color: AccountColor,
}

impl Account {
    /// Dossier `CLAUDE_CONFIG_DIR` du compte : `<root>/accounts/<id>`.
    pub fn config_dir(&self, root: &Path) -> PathBuf {
        root.join("accounts").join(&self.id)
    }
}

/// Nom de compte refusé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    Empty,
    Taken,
}

impl std::fmt::Display for NameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Empty => "Le nom est obligatoire",
            Self::Taken => "Ce nom est déjà utilisé",
        })
    }
}

pub(crate) fn fold_accent(c: char) -> char {
    match c {
        'à' | 'â' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' => 'i',
        'ô' | 'ö' => 'o',
        'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        other => other,
    }
}

/// Identifiant de dossier : minuscules ASCII, chiffres et tirets.
pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase).map(fold_accent) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-');
    if out.is_empty() { "compte".to_owned() } else { out.to_owned() }
}

/// Slug du nom, suffixé (`-2`, `-3`…) s'il est déjà pris.
pub fn unique_id(name: &str, existing: &[Account]) -> String {
    let base = slugify(name);
    let taken = |id: &str| existing.iter().any(|a| a.id == id);
    if !taken(&base) {
        return base;
    }
    (2..).map(|n| format!("{base}-{n}")).find(|id| !taken(id)).unwrap_or(base)
}

/// Nom rogné, non vide et pas déjà utilisé (sans tenir compte de la casse).
pub fn validate_name(name: &str, existing: &[Account]) -> Result<String, NameError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if existing.iter().any(|a| a.name.to_lowercase() == name.to_lowercase()) {
        return Err(NameError::Taken);
    }
    Ok(name.to_owned())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn acc(id: &str, name: &str) -> Account {
        Account { id: id.into(), name: name.into(), color: AccountColor::Orange }
    }

    #[test]
    fn slug_basic() {
        assert_eq!(slugify("Perso Été"), "perso-ete");
        assert_eq!(slugify("  Pro!! "), "pro");
        assert_eq!(slugify("!!!"), "compte");
    }

    #[test]
    fn unique_id_suffix() {
        let a = vec![acc("perso", "Perso")];
        assert_eq!(unique_id("Perso", &a), "perso-2");
        assert_eq!(unique_id("Pro", &a), "pro");
    }

    #[test]
    fn validate() {
        let a = vec![acc("perso", "Perso")];
        assert_eq!(validate_name("  ", &a), Err(NameError::Empty));
        assert_eq!(validate_name("perso", &a), Err(NameError::Taken));
        assert_eq!(validate_name(" Pro ", &a), Ok("Pro".into()));
    }

    #[test]
    fn config_dir_is_under_accounts() {
        let a = acc("perso-ete", "Perso Été");
        let root = std::path::Path::new(r"C:\data\claude-hub");
        assert_eq!(a.config_dir(root), root.join("accounts").join("perso-ete"));
    }

    #[test]
    fn colors_match_mockup() {
        use crate::theme::ThemeMode;
        assert_eq!(AccountColor::Blue.color(ThemeMode::Dark), egui::Color32::from_rgb(0x5B, 0x9B, 0xD5));
        assert_eq!(AccountColor::Yellow.color(ThemeMode::Light), egui::Color32::from_rgb(0x9A, 0x74, 0x14));
        assert_eq!(AccountColor::ALL.len(), 6);
    }
}
