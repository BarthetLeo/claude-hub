//! Traduction des touches egui en octets pour le PTY.

use egui::{Key, Modifiers};

/// Paramètre de modificateur xterm (1 = aucun).
fn modifier_param(m: Modifiers) -> u8 {
    1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.ctrl)
}

/// Séquence CSI pour flèches / Home / End : `ESC [ X`, `ESC O X` (mode curseur
/// application) ou `ESC [ 1 ; m X` avec modificateurs.
fn cursor_seq(letter: u8, m: Modifiers, app_cursor: bool) -> Vec<u8> {
    let param = modifier_param(m);
    if param > 1 {
        format!("\x1b[1;{param}{}", letter as char).into_bytes()
    } else if app_cursor {
        vec![0x1b, b'O', letter]
    } else {
        vec![0x1b, b'[', letter]
    }
}

/// Séquence `ESC [ n ~` (avec modificateurs : `ESC [ n ; m ~`).
fn tilde_seq(n: u8, m: Modifiers) -> Vec<u8> {
    let param = modifier_param(m);
    if param > 1 {
        format!("\x1b[{n};{param}~").into_bytes()
    } else {
        format!("\x1b[{n}~").into_bytes()
    }
}

fn ctrl_letter(key: Key) -> Option<u8> {
    let name = key.name();
    let b = name.as_bytes();
    (b.len() == 1 && b[0].is_ascii_uppercase()).then(|| b[0] - b'A' + 1)
}

/// Octets à envoyer pour une touche non textuelle. `None` si la touche produit
/// du texte (reçu via `Event::Text`) ou n'a pas de traduction.
pub fn key_to_bytes(key: Key, mods: Modifiers, app_cursor: bool) -> Option<Vec<u8>> {
    let bytes = match key {
        Key::Enter if mods.shift => b"\x1b\r".to_vec(),
        Key::Enter => b"\r".to_vec(),
        Key::Backspace if mods.ctrl => vec![0x08],
        Key::Backspace => vec![0x7f],
        Key::Escape => vec![0x1b],
        Key::Tab if mods.shift => b"\x1b[Z".to_vec(),
        Key::Tab => b"\t".to_vec(),
        Key::ArrowUp => cursor_seq(b'A', mods, app_cursor),
        Key::ArrowDown => cursor_seq(b'B', mods, app_cursor),
        Key::ArrowRight => cursor_seq(b'C', mods, app_cursor),
        Key::ArrowLeft => cursor_seq(b'D', mods, app_cursor),
        Key::Home => cursor_seq(b'H', mods, app_cursor),
        Key::End => cursor_seq(b'F', mods, app_cursor),
        Key::Insert => tilde_seq(2, mods),
        Key::Delete => tilde_seq(3, mods),
        Key::PageUp => tilde_seq(5, mods),
        Key::PageDown => tilde_seq(6, mods),
        Key::F1 => b"\x1bOP".to_vec(),
        Key::F2 => b"\x1bOQ".to_vec(),
        Key::F3 => b"\x1bOR".to_vec(),
        Key::F4 => b"\x1bOS".to_vec(),
        Key::F5 => tilde_seq(15, mods),
        Key::F6 => tilde_seq(17, mods),
        Key::F7 => tilde_seq(18, mods),
        Key::F8 => tilde_seq(19, mods),
        Key::F9 => tilde_seq(20, mods),
        Key::F10 => tilde_seq(21, mods),
        Key::F11 => tilde_seq(23, mods),
        Key::F12 => tilde_seq(24, mods),
        Key::Space if mods.ctrl => vec![0x00],
        _ if mods.alt && !mods.ctrl => {
            // Alt+lettre / Alt+chiffre → ESC + caractère (raccourcis Alt de Claude Code).
            let name = key.name();
            let b = name.as_bytes();
            if b.len() != 1 || !b[0].is_ascii_alphanumeric() {
                return None;
            }
            let c = if mods.shift { b[0].to_ascii_uppercase() } else { b[0].to_ascii_lowercase() };
            vec![0x1b, c]
        }
        _ if mods.ctrl && !mods.shift => {
            let c = ctrl_letter(key)?;
            if mods.alt { vec![0x1b, c] } else { vec![c] }
        }
        _ => return None,
    };
    Some(bytes)
}

/// Octets à envoyer au PTY pour un événement egui (hors raccourcis gérés par la vue).
pub fn event_to_bytes(event: &egui::Event, app_cursor: bool, bracketed: bool) -> Option<Vec<u8>> {
    use egui::Event;
    match event {
        Event::Text(t) => Some(t.as_bytes().to_vec()),
        Event::Copy => Some(vec![0x03]),
        Event::Cut => Some(vec![0x18]),
        Event::Paste(t) => Some(paste_bytes(t, bracketed)),
        // Image : Alt+V, raccourci de Claude Code (Windows) qui lit le presse-papiers.
        Event::PasteImage(_) => Some(b"\x1bv".to_vec()),
        Event::Key { key, pressed: true, modifiers, .. } => key_to_bytes(*key, *modifiers, app_cursor),
        _ => None,
    }
}

/// Octets d'un collage : fins de ligne normalisées en `\r`, encadrées par les
/// marqueurs de collage si le mode « bracketed paste » est actif.
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let body = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed {
        // Comme alacritty/xterm : aucun ESC ni contrôle C1 dans un collage encadré,
        // sinon le texte collé pourrait fermer le cadre et injecter des commandes.
        let body: String = body
            .chars()
            .filter(|c| *c != '\x1b' && !('\u{80}'..='\u{9f}').contains(c))
            .collect();
        let mut out = b"\x1b[200~".to_vec();
        out.extend_from_slice(body.as_bytes());
        out.extend_from_slice(b"\x1b[201~");
        out
    } else {
        body.into_bytes()
    }
}

/// Bouton de souris tel que codé dans les rapports xterm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
}

/// Ce qui arrive au bouton.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    Press,
    Release,
    /// Déplacement, bouton enfoncé (`None` : aucun bouton, mode « motion » seul).
    Motion,
}

/// Rapport de souris xterm pour la cellule (`col`, `line`), comptées depuis 0.
/// `sgr` : format `ESC [ < b ; x ; y M/m` ; sinon format X10 (`ESC [ M` + 3 octets),
/// étendu en UTF-8 si `utf8`. `None` si la position ne peut pas être codée.
pub fn mouse_report(
    button: Option<MouseButton>,
    action: MouseAction,
    col: usize,
    line: usize,
    mods: Modifiers,
    sgr: bool,
    utf8: bool,
) -> Option<Vec<u8>> {
    let base: u32 = match button {
        Some(MouseButton::Left) => 0,
        Some(MouseButton::Middle) => 1,
        Some(MouseButton::Right) => 2,
        Some(MouseButton::WheelUp) => 64,
        Some(MouseButton::WheelDown) => 65,
        None => 3,
    };
    let mut code = base;
    if action == MouseAction::Motion {
        code += 32;
    }
    code += 4 * u32::from(mods.shift) + 8 * u32::from(mods.alt) + 16 * u32::from(mods.ctrl);
    let (x, y) = (col + 1, line + 1);
    if sgr {
        let end = if action == MouseAction::Release { 'm' } else { 'M' };
        return Some(format!("\x1b[<{code};{x};{y}{end}").into_bytes());
    }
    // X10 : le relâchement n'indique pas le bouton.
    if action == MouseAction::Release {
        code = 3 + (code & !3);
    }
    let mut out = b"\x1b[M".to_vec();
    let mut push = |v: usize| -> Option<()> {
        let v = u32::try_from(v).ok()? + 32;
        if utf8 {
            let c = char::from_u32(v).filter(|_| v < 2048)?;
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        } else {
            out.push(u8::try_from(v).ok()?);
        }
        Some(())
    };
    push(code as usize)?;
    push(x)?;
    push(y)?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Key, Modifiers as M};

    #[test]
    fn mouse_reports_sgr() {
        let r = mouse_report(Some(MouseButton::WheelUp), MouseAction::Press, 4, 9, M::NONE, true, false);
        assert_eq!(r, Some(b"\x1b[<64;5;10M".to_vec()));
        let r = mouse_report(Some(MouseButton::Left), MouseAction::Release, 0, 0, M::NONE, true, false);
        assert_eq!(r, Some(b"\x1b[<0;1;1m".to_vec()));
        let r = mouse_report(Some(MouseButton::Left), MouseAction::Motion, 1, 1, M::CTRL, true, false);
        assert_eq!(r, Some(b"\x1b[<48;2;2M".to_vec()));
    }
    #[test]
    fn mouse_reports_x10() {
        let r = mouse_report(Some(MouseButton::WheelDown), MouseAction::Press, 0, 0, M::NONE, false, false);
        assert_eq!(r, Some(vec![0x1b, b'[', b'M', 32 + 65, 33, 33]));
        let r = mouse_report(Some(MouseButton::Right), MouseAction::Release, 2, 3, M::NONE, false, false);
        assert_eq!(r, Some(vec![0x1b, b'[', b'M', 32 + 3, 35, 36]));
        // Hors de portée du format X10 sans UTF-8.
        assert_eq!(mouse_report(Some(MouseButton::Left), MouseAction::Press, 300, 0, M::NONE, false, false), None);
        assert!(mouse_report(Some(MouseButton::Left), MouseAction::Press, 300, 0, M::NONE, false, true).is_some());
    }
    #[test]
    fn enter_is_cr() {
        assert_eq!(key_to_bytes(Key::Enter, M::NONE, false), Some(b"\r".to_vec()));
    }
    #[test]
    fn backspace_is_del() {
        assert_eq!(key_to_bytes(Key::Backspace, M::NONE, false), Some(vec![0x7f]));
    }
    #[test]
    fn escape() {
        assert_eq!(key_to_bytes(Key::Escape, M::NONE, false), Some(vec![0x1b]));
    }
    #[test]
    fn tab_and_shift_tab() {
        assert_eq!(key_to_bytes(Key::Tab, M::NONE, false), Some(b"\t".to_vec()));
        assert_eq!(key_to_bytes(Key::Tab, M::SHIFT, false), Some(b"\x1b[Z".to_vec()));
    }
    #[test]
    fn arrows_normal_and_app_cursor() {
        assert_eq!(key_to_bytes(Key::ArrowUp, M::NONE, false), Some(b"\x1b[A".to_vec()));
        assert_eq!(key_to_bytes(Key::ArrowUp, M::NONE, true), Some(b"\x1bOA".to_vec()));
    }
    #[test]
    fn ctrl_letters() {
        assert_eq!(key_to_bytes(Key::A, M::CTRL, false), Some(vec![0x01]));
        assert_eq!(key_to_bytes(Key::D, M::CTRL, false), Some(vec![0x04]));
    }
    #[test]
    fn home_end_delete_pages() {
        assert_eq!(key_to_bytes(Key::Home, M::NONE, false), Some(b"\x1b[H".to_vec()));
        assert_eq!(key_to_bytes(Key::Delete, M::NONE, false), Some(b"\x1b[3~".to_vec()));
        assert_eq!(key_to_bytes(Key::PageUp, M::NONE, false), Some(b"\x1b[5~".to_vec()));
    }
    #[test]
    fn alt_letters_and_digits_are_esc_prefixed() {
        assert_eq!(key_to_bytes(Key::V, M::ALT, false), Some(b"\x1bv".to_vec()));
        assert_eq!(key_to_bytes(Key::P, M::ALT | M::SHIFT, false), Some(b"\x1bP".to_vec()));
        assert_eq!(key_to_bytes(Key::Num3, M::ALT, false), Some(b"\x1b3".to_vec()));
    }
    #[test]
    fn events_translate_to_pty_bytes() {
        use egui::Event;
        assert_eq!(event_to_bytes(&Event::Copy, false, false), Some(vec![0x03]));
        assert_eq!(event_to_bytes(&Event::Text("é".into()), false, false), Some("é".as_bytes().to_vec()));
        let img = std::sync::Arc::new(egui::ColorImage::filled([1, 1], egui::Color32::BLACK));
        // Image dans le presse-papiers : Alt+V, Claude Code lit lui-même le presse-papiers.
        assert_eq!(event_to_bytes(&Event::PasteImage(img), false, false), Some(b"\x1bv".to_vec()));
    }
    #[test]
    fn plain_letter_is_none() {
        assert_eq!(key_to_bytes(Key::A, M::NONE, false), None);
    }
    #[test]
    fn bracketed_paste() {
        assert_eq!(paste_bytes("a\nb", true), b"\x1b[200~a\rb\x1b[201~".to_vec());
        assert_eq!(paste_bytes("a\r\nb", false), b"a\rb".to_vec());
    }
    #[test]
    fn bracketed_paste_cannot_be_escaped() {
        let evil = "x\x1b[20\x1b[201~1~\u{9b}201~y";
        assert_eq!(paste_bytes(evil, true), b"\x1b[200~x[20[201~1~201~y\x1b[201~".to_vec());
    }
}
