//! Minimal translations (English, French). The language comes from the
//! `RSOLAR_LANG` environment variable (`en` / `fr`), else the system locale.

use std::sync::OnceLock;

pub struct Strings {
    pub tab_battery: &'static str,
    pub tab_history: &'static str,
    pub status: &'static str,
    pub status_unknown: &'static str,
    pub status_critical: &'static str,
    pub status_low: &'static str,
    pub status_good: &'static str,
    pub status_excellent: &'static str,
    pub collecting: &'static str,
    pub history_charge: &'static str,
    pub history_light: &'static str,
    pub date_format: &'static str,
    pub last_measurement: &'static str,
    pub no_measurement: &'static str,
    pub disconnected: &'static str,
    pub about: &'static str,
    pub version: &'static str,
    pub author: &'static str,
    pub protocol_credits: &'static str,
    pub project_page: &'static str,
    pub not_affiliated: &'static str,
    pub close: &'static str,
    pub tray_show_hide: &'static str,
    pub tray_autostart: &'static str,
    pub tray_quit: &'static str,
}

const EN: Strings = Strings {
    tab_battery: "Battery",
    tab_history: "History",
    status: "Status",
    status_unknown: "Unknown",
    status_critical: "Critical",
    status_low: "Low",
    status_good: "Good",
    status_excellent: "Excellent",
    collecting: "Collecting data…",
    history_charge: "Charge (%)",
    history_light: "Light (lux)",
    date_format: "%m/%d",
    last_measurement: "Last measurement",
    no_measurement: "No measurement yet",
    disconnected: "Receiver not connected",
    about: "About",
    version: "Version",
    author: "Author:",
    protocol_credits: "Protocol knowledge from",
    project_page: "Project on GitHub",
    not_affiliated: "Not affiliated with Logitech",
    close: "Close",
    tray_show_hide: "Show / Hide",
    tray_autostart: "Start at login",
    tray_quit: "Quit",
};

const FR: Strings = Strings {
    tab_battery: "Batterie",
    tab_history: "Historique",
    status: "État",
    status_unknown: "Inconnu",
    status_critical: "Critique",
    status_low: "Faible",
    status_good: "Bon",
    status_excellent: "Excellent",
    collecting: "Collecte des données…",
    history_charge: "Charge (%)",
    history_light: "Lumière (lux)",
    date_format: "%d/%m",
    last_measurement: "Dernière mesure",
    no_measurement: "Aucune mesure reçue",
    disconnected: "Récepteur non connecté",
    about: "À propos",
    version: "Version",
    author: "Auteur :",
    protocol_credits: "Protocole documenté grâce à",
    project_page: "Projet sur GitHub",
    not_affiliated: "Sans lien avec Logitech",
    close: "Fermer",
    tray_show_hide: "Afficher / Masquer",
    tray_autostart: "Lancer à l'ouverture de session",
    tray_quit: "Quitter",
};

/// Pick the translation for a language tag such as `fr`, `fr-FR` or `fr_CA.UTF-8`.
fn for_tag(tag: &str) -> &'static Strings {
    if tag.trim().to_ascii_lowercase().starts_with("fr") {
        &FR
    } else {
        &EN
    }
}

#[must_use]
pub fn tr() -> &'static Strings {
    static LANG: OnceLock<&'static Strings> = OnceLock::new();
    LANG.get_or_init(|| {
        let tag = std::env::var("RSOLAR_LANG")
            .ok()
            .or_else(sys_locale::get_locale)
            .unwrap_or_default();
        for_tag(&tag)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_language_from_tag() {
        assert_eq!(for_tag("fr-FR").tab_history, "Historique");
        assert_eq!(for_tag("fr_CA.UTF-8").tab_history, "Historique");
        assert_eq!(for_tag("en-US").tab_history, "History");
        assert_eq!(for_tag("").tab_history, "History");
        assert_eq!(for_tag("de").tab_history, "History");
    }
}
