//! Icône de l'app dessinée par code (fenêtre et exe) : carré arrondi accent + invite « >_ ».

const ACCENT: [u8; 3] = [0xD9, 0x77, 0x57];
const INK: [u8; 3] = [0xFA, 0xFA, 0xF7];
/// Sur-échantillonnage pour l'anticrénelage.
const SS: u32 = 4;

fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    let (cx, cy) = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt()
}

/// Couleur d'un point en coordonnées normalisées (0..1) : `None` hors de l'icône.
fn sample(x: f32, y: f32) -> Option<[u8; 3]> {
    // Carré arrondi (rayon 22 %).
    let r = 0.22;
    let (cx, cy) = (x.clamp(r, 1.0 - r), y.clamp(r, 1.0 - r));
    if (x - cx).powi(2) + (y - cy).powi(2) > r * r {
        return None;
    }
    let stroke = 0.055;
    let strokes = [
        ((0.28, 0.30), (0.50, 0.50)),
        ((0.50, 0.50), (0.28, 0.70)),
        ((0.56, 0.70), (0.76, 0.70)),
    ];
    let on_ink = strokes.iter().any(|(a, b)| dist_to_segment((x, y), *a, *b) <= stroke);
    Some(if on_ink { INK } else { ACCENT })
}

/// Pixels RGBA (alpha non prémultiplié) d'une icône `size × size`.
pub fn rgba(size: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    let n = (SS * SS) as f32;
    for py in 0..size {
        for px in 0..size {
            let (mut acc, mut cov) = ([0f32; 3], 0f32);
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = (px as f32 + (sx as f32 + 0.5) / SS as f32) / size as f32;
                    let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) / size as f32;
                    if let Some(c) = sample(x, y) {
                        for k in 0..3 {
                            acc[k] += f32::from(c[k]);
                        }
                        cov += 1.0;
                    }
                }
            }
            if cov == 0.0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                out.extend(acc.iter().map(|v| (v / cov).round() as u8));
                out.push((cov / n * 255.0).round() as u8);
            }
        }
    }
    out
}

/// Icône de fenêtre egui (64 px).
pub fn window_icon() -> egui::IconData {
    egui::IconData { rgba: rgba(64), width: 64, height: 64 }
}

/// Fichier `.ico` (images BMP 32 bits) contenant les tailles demandées.
pub fn ico_bytes(sizes: &[u32]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes
        .iter()
        .map(|&size| {
            let px = rgba(size);
            let mask_row = size.div_ceil(32) * 4;
            let mut bmp = Vec::new();
            // BITMAPINFOHEADER : hauteur doublée (image + masque).
            for v in [40u32, size, size * 2] {
                bmp.extend_from_slice(&v.to_le_bytes());
            }
            bmp.extend_from_slice(&1u16.to_le_bytes());
            bmp.extend_from_slice(&32u16.to_le_bytes());
            for v in [0u32, size * size * 4 + mask_row * size, 0, 0, 0, 0] {
                bmp.extend_from_slice(&v.to_le_bytes());
            }
            // Pixels BGRA, de bas en haut.
            for y in (0..size).rev() {
                for x in 0..size {
                    let i = ((y * size + x) * 4) as usize;
                    bmp.extend_from_slice(&[px[i + 2], px[i + 1], px[i], px[i + 3]]);
                }
            }
            // Masque AND : tout à zéro (l'alpha suffit).
            bmp.extend(std::iter::repeat_n(0u8, (mask_row * size) as usize));
            bmp
        })
        .collect();
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (size, img) in sizes.iter().zip(&images) {
        let dim = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[dim, dim, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(img.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in images {
        out.extend(img);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(img: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        [img[i], img[i + 1], img[i + 2], img[i + 3]]
    }

    #[test]
    fn rgba_has_rounded_transparent_corners_and_opaque_body() {
        let img = rgba(64);
        assert_eq!(img.len(), 64 * 64 * 4);
        assert_eq!(px(&img, 64, 0, 0)[3], 0, "coin transparent");
        assert_eq!(px(&img, 64, 8, 32)[3], 255, "corps opaque");
        assert_eq!(&px(&img, 64, 8, 32)[..3], &[0xD9, 0x77, 0x57], "couleur accent");
    }

    #[test]
    fn ico_header_and_entries() {
        let ico = ico_bytes(&[16, 32, 256]);
        assert_eq!(&ico[0..6], &[0, 0, 1, 0, 3, 0]);
        // Première entrée : 16×16 ; la taille 256 s'écrit 0.
        assert_eq!((ico[6], ico[7]), (16, 16));
        assert_eq!((ico[6 + 32], ico[7 + 32]), (0, 0));
    }

    /// `cargo test write_icon_file -- --ignored` régénère `assets/icon.ico`.
    #[test]
    #[ignore = "écrit assets/icon.ico"]
    fn write_icon_file() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join("icon.ico");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, ico_bytes(&[16, 24, 32, 48, 64, 256])).unwrap();
    }
}
