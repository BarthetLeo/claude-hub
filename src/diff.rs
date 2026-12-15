//! Diff unifié (sortie de `git diff`) découpé en lignes typées.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Add,
    Del,
    Hunk,
    Context,
    Meta,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: LineKind,
    pub text: String,
}

/// Longueur maximale affichée d'une ligne (fichiers minifiés…).
pub const LINE_MAX: usize = 1000;

fn cut(l: &str) -> String {
    if l.chars().count() <= LINE_MAX {
        l.to_owned()
    } else {
        let mut t: String = l.chars().take(LINE_MAX).collect();
        t.push('…');
        t
    }
}

fn truncated(max: usize) -> Line {
    Line { kind: LineKind::Meta, text: format!("… diff tronqué après {max} lignes") }
}

/// Découpe un diff unifié ; au-delà de `max` lignes, ajoute une ligne « tronqué ».
pub fn parse(unified: &str, max: usize) -> Vec<Line> {
    let mut out = Vec::new();
    for (i, l) in unified.lines().enumerate() {
        if i == max {
            out.push(truncated(max));
            break;
        }
        let kind = if l.starts_with("+++") || l.starts_with("---") {
            LineKind::Meta
        } else if l.starts_with("@@") {
            LineKind::Hunk
        } else if l.starts_with('+') {
            LineKind::Add
        } else if l.starts_with('-') {
            LineKind::Del
        } else if l.starts_with(' ') || l.is_empty() {
            LineKind::Context
        } else {
            LineKind::Meta
        };
        out.push(Line { kind, text: cut(l) });
    }
    out
}

/// Fichier non suivi : tout le contenu affiché comme ajouté.
pub fn untracked_as_added(text: &str, max: usize) -> Vec<Line> {
    let mut out: Vec<Line> =
        text.lines().take(max).map(|l| Line { kind: LineKind::Add, text: cut(&format!("+{l}")) }).collect();
    if text.lines().nth(max).is_some() {
        out.push(truncated(max));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "diff --git a/a.rs b/a.rs\nindex 1..2 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,2 @@\n fn main() {\n-    old();\n+    new();\n";

    #[test]
    fn parse_kinds() {
        let kinds: Vec<LineKind> = parse(SAMPLE, 100).iter().map(|l| l.kind).collect();
        use LineKind::*;
        assert_eq!(kinds, [Meta, Meta, Meta, Meta, Hunk, Context, Del, Add]);
        assert_eq!(parse(SAMPLE, 100)[7].text, "+    new();");
    }

    #[test]
    fn parse_truncates() {
        let lines = parse(SAMPLE, 3);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[3].kind, LineKind::Meta);
        assert!(lines[3].text.contains("tronqué"));
    }

    #[test]
    fn untracked_file_is_all_added() {
        let l = untracked_as_added("a\nb\n", 10);
        assert_eq!(l.iter().map(|x| (x.kind, x.text.as_str())).collect::<Vec<_>>(), [(LineKind::Add, "+a"), (LineKind::Add, "+b")]);
    }

    #[test]
    fn very_long_lines_are_cut() {
        let long = format!("+{}", "x".repeat(50_000));
        let l = &parse(&long, 10)[0];
        assert_eq!(l.text.chars().count(), LINE_MAX + 1);
        assert!(l.text.ends_with('…'));
        assert_eq!(untracked_as_added(&"y".repeat(50_000), 10)[0].text.chars().count(), LINE_MAX + 1);
    }

    #[test]
    fn binary_marker_is_meta() {
        assert_eq!(parse("Binary files a/x.png and b/x.png differ\n", 10)[0].kind, LineKind::Meta);
    }
}
