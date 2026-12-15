//! Usage et limites d'abonnement par compte (dernières valeurs connues).

use serde::{Deserialize, Serialize};

use crate::insights::{Limit, StatusInfo};
use crate::ui::context_panel::format_reset;

/// Écart minimal (en points de %) qui justifie une nouvelle écriture de la config.
const MIN_DELTA: f32 = 1.0;

/// Une fenêtre de limite mémorisée.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct StoredLimit {
    pub used_pct: f32,
    pub resets_at: i64,
}

impl From<Limit> for StoredLimit {
    fn from(l: Limit) -> Self {
        Self { used_pct: l.used_pct, resets_at: l.resets_at }
    }
}

/// Usage connu d'un compte.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub struct StoredUsage {
    pub five_hour: Option<StoredLimit>,
    pub seven_day: Option<StoredLimit>,
    /// Moment de la dernière observation (secondes Unix).
    pub observed_at: i64,
}

/// La fenêtre si elle est encore en cours.
pub fn live(l: &StoredLimit, now: i64) -> Option<StoredLimit> {
    (l.resets_at > now).then_some(*l)
}

fn differs(old: Option<StoredLimit>, new: Option<StoredLimit>) -> bool {
    match (old, new) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(a), Some(b)) => a.resets_at != b.resets_at || (a.used_pct - b.used_pct).abs() >= MIN_DELTA,
    }
}

/// Fusionne une observation de statusline faite à `observed_at` ; `Some` seulement si
/// elle est plus récente que la valeur gardée et que l'affichage change.
/// Les fenêtres déjà expirées sont ignorées.
pub fn merge(stored: Option<&StoredUsage>, observed: &StatusInfo, observed_at: i64, now: i64) -> Option<StoredUsage> {
    if stored.is_some_and(|s| s.observed_at >= observed_at) {
        return None;
    }
    let base = stored.copied().unwrap_or_default();
    let fresh = |l: Option<Limit>| l.map(StoredLimit::from).and_then(|l| live(&l, now));
    let (five, week) = (fresh(observed.five_hour), fresh(observed.seven_day));
    if five.is_none() && week.is_none() {
        return None;
    }
    let old_five = base.five_hour.and_then(|l| live(&l, now));
    let old_week = base.seven_day.and_then(|l| live(&l, now));
    if stored.is_some() && !differs(old_five, five) && !differs(old_week, week) {
        return None;
    }
    Some(StoredUsage { five_hour: five.or(old_five), seven_day: week.or(old_week), observed_at })
}

/// Infobulle : `5 h : 42 % (reset dans 2 h 00) · 7 j : 13 % (…)`.
pub fn tooltip(u: &StoredUsage, now: i64) -> String {
    let part = |label: &str, l: Option<StoredLimit>| {
        l.and_then(|l| live(&l, now))
            .map(|l| format!("{label} : {:.0} % ({})", l.used_pct, format_reset(l.resets_at, now)))
    };
    let parts: Vec<String> = [part("5 h", u.five_hour), part("7 j", u.seven_day)].into_iter().flatten().collect();
    if parts.is_empty() { "Aucune limite connue".to_owned() } else { parts.join(" · ") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::insights::{Limit, StatusInfo};

    fn status(five: Option<(f32, i64)>, week: Option<(f32, i64)>) -> StatusInfo {
        StatusInfo {
            five_hour: five.map(|(u, r)| Limit { used_pct: u, resets_at: r }),
            seven_day: week.map(|(u, r)| Limit { used_pct: u, resets_at: r }),
            ..Default::default()
        }
    }

    #[test]
    fn merge_keeps_newest_and_ignores_absent_windows() {
        let first = merge(None, &status(Some((10.0, 5_000)), Some((40.0, 90_000))), 1_000, 1_000).unwrap();
        assert_eq!(first.five_hour, Some(StoredLimit { used_pct: 10.0, resets_at: 5_000 }));
        // Une autre session n'a que la fenêtre 5 h : la fenêtre 7 j connue est conservée.
        let second = merge(Some(&first), &status(Some((25.0, 5_000)), None), 1_100, 1_100).unwrap();
        assert_eq!(second.five_hour.unwrap().used_pct, 25.0);
        assert_eq!(second.seven_day, first.seven_day);
        assert_eq!(second.observed_at, 1_100);
    }

    #[test]
    fn older_observation_never_overwrites_newer_one() {
        let newer = merge(None, &status(Some((60.0, 9_000)), None), 2_000, 2_000).unwrap();
        // Session inactive dont la statusline date d'avant : ignorée.
        assert!(merge(Some(&newer), &status(Some((10.0, 9_000)), None), 1_500, 2_100).is_none());
    }

    #[test]
    fn expired_observed_window_causes_no_write() {
        let stored = merge(None, &status(Some((50.0, 1_000)), None), 900, 900).unwrap();
        // Bien après le reset, la même statusline (inchangée) ne doit rien réécrire.
        assert!(merge(Some(&stored), &status(Some((50.0, 1_000)), None), 900, 5_000).is_none());
        assert!(merge(None, &status(Some((50.0, 1_000)), None), 4_000, 5_000).is_none());
    }

    #[test]
    fn expired_window_is_dropped() {
        let l = StoredLimit { used_pct: 80.0, resets_at: 1_000 };
        assert_eq!(live(&l, 999), Some(l));
        assert_eq!(live(&l, 1_000), None);
        let u = StoredUsage { five_hour: Some(l), seven_day: None, observed_at: 0 };
        assert_eq!(tooltip(&u, 2_000), "Aucune limite connue");
    }

    #[test]
    fn unchanged_values_do_not_trigger_save() {
        let first = merge(None, &status(Some((10.2, 5_000)), None), 1_000, 1_000).unwrap();
        assert!(merge(Some(&first), &status(Some((10.4, 5_000)), None), 1_050, 1_050).is_none(), "moins de 1 point : pas d'écriture");
        assert!(merge(Some(&first), &status(None, None), 1_050, 1_050).is_none());
        assert!(merge(Some(&first), &status(Some((11.5, 5_000)), None), 1_050, 1_050).is_some());
    }

    #[test]
    fn tooltip_text() {
        let u = StoredUsage {
            five_hour: Some(StoredLimit { used_pct: 42.0, resets_at: 1_000 + 2 * 3600 }),
            seven_day: Some(StoredLimit { used_pct: 12.6, resets_at: 1_000 + 3 * 86_400 }),
            observed_at: 1_000,
        };
        assert_eq!(tooltip(&u, 1_000), "5 h : 42 % (reset dans 2 h 00) · 7 j : 13 % (reset dans 72 h 00)");
    }
}
