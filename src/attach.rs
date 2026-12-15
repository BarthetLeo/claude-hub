//! Envoi de fichiers à Claude : références `@chemin` et sélecteurs natifs.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

const IMAGE_EXT: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

fn is_image(p: &Path) -> bool {
    p.extension().is_some_and(|e| IMAGE_EXT.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Texte à insérer pour un fichier : `@chemin` (ou le chemin seul pour une image),
/// entre guillemets s'il contient un espace.
pub fn reference(p: &Path) -> String {
    let s = p.display().to_string();
    let quoted = if s.contains(' ') { format!("\"{s}\"") } else { s };
    if is_image(p) { quoted } else { format!("@{quoted}") }
}

/// Références de plusieurs fichiers, séparées et suivies d'une espace.
pub fn references(paths: &[PathBuf]) -> String {
    paths.iter().map(|p| reference(p) + " ").collect()
}

/// Ce qu'un sélecteur natif a renvoyé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picked {
    Folder(PathBuf),
    Files(Vec<PathBuf>),
}

/// Avancement d'un sélecteur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickState {
    /// Toujours ouvert.
    Open,
    /// Fermé : choix éventuel.
    Done(Option<Picked>),
}

/// Sélecteur natif lancé dans un thread (l'interface ne se fige pas).
pub struct Picker {
    rx: Receiver<Picked>,
}

impl Picker {
    pub fn folder(start: Option<PathBuf>, waker: impl Fn() + Send + 'static) -> Picker {
        Self::spawn(waker, move || {
            let mut d = rfd::FileDialog::new().set_title("Dossier de la session");
            if let Some(s) = start.filter(|s| s.is_dir()) {
                d = d.set_directory(s);
            }
            d.pick_folder().map(Picked::Folder)
        })
    }

    pub fn files(start: Option<PathBuf>, waker: impl Fn() + Send + 'static) -> Picker {
        Self::spawn(waker, move || {
            let mut d = rfd::FileDialog::new().set_title("Joindre des fichiers");
            if let Some(s) = start.filter(|s| s.is_dir()) {
                d = d.set_directory(s);
            }
            d.pick_files().map(Picked::Files)
        })
    }

    fn spawn(waker: impl Fn() + Send + 'static, f: impl FnOnce() -> Option<Picked> + Send + 'static) -> Picker {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            if let Some(p) = f() {
                let _ = tx.send(p);
            }
            waker();
        });
        Picker { rx }
    }

    /// État du sélecteur.
    pub fn poll(&self) -> PickState {
        match self.rx.try_recv() {
            Ok(p) => PickState::Done(Some(p)),
            Err(std::sync::mpsc::TryRecvError::Empty) => PickState::Open,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => PickState::Done(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_gets_at_prefix() {
        assert_eq!(reference(Path::new(r"D:\Code\api\src\main.rs")), r"@D:\Code\api\src\main.rs");
    }

    #[test]
    fn image_is_plain_path() {
        assert_eq!(reference(Path::new(r"C:\Captures\écran.PNG")), r"C:\Captures\écran.PNG");
    }

    #[test]
    fn spaces_are_quoted() {
        assert_eq!(reference(Path::new(r"D:\Mes Projets\a.txt")), r#"@"D:\Mes Projets\a.txt""#);
        assert_eq!(reference(Path::new(r"D:\Mes Projets\b.jpg")), r#""D:\Mes Projets\b.jpg""#);
    }

    #[test]
    fn several_joined_by_space() {
        let v = [PathBuf::from(r"C:\a.rs"), PathBuf::from(r"C:\b.png")];
        assert_eq!(references(&v), r"@C:\a.rs C:\b.png ");
    }
}
