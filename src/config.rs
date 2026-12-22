//! Réglages (HKLM\SOFTWARE\HorloSync) et état publié par le service.
use crate::moteur::Mode;
use crate::win::*;

pub const INTERVALLES: [(u32, &str); 6] =
    [(30, "30 minutes"), (60, "1 heure"), (180, "3 heures"), (360, "6 heures"), (720, "12 heures"), (1440, "24 heures")];
pub const SEUILS: [(u32, &str); 4] = [(60, "1 minute"), (300, "5 minutes"), (3600, "1 heure"), (0, "jamais demander")];
pub const DUREES: [(u32, &str); 4] = [(30, "30 jours"), (90, "90 jours"), (180, "180 jours"), (365, "365 jours")];
pub const SERVEURS: [&str; 4] = ["fr.pool.ntp.org", "ntp.obspm.fr", "time.windows.com", "time.cloudflare.com"];

#[derive(Clone, PartialEq, Debug)]
pub struct Config {
    pub mode: Mode,
    pub serveurs: Vec<String>,
    pub intervalle_min: u32,
    pub au_demarrage: bool,
    pub au_reveil: bool,
    pub seuil_s: u32,
    pub alerter_echecs: bool,
    pub notifier_succes: bool,
    pub anti_quitter: bool,
    pub avec_windows: bool,
    pub journal_jours: u32,
}

impl Config {
    pub fn defaut() -> Config {
        Config {
            mode: Mode::Auto,
            serveurs: SERVEURS.iter().map(|s| s.to_string()).collect(),
            intervalle_min: 180,
            au_demarrage: true,
            au_reveil: true,
            seuil_s: 300,
            alerter_echecs: true,
            notifier_succes: false,
            anti_quitter: true,
            avec_windows: true,
            journal_jours: 90,
        }
    }

    /// Lit les réglages ; toute valeur absente ou aberrante reprend sa valeur par défaut.
    pub fn lire() -> Config {
        let d = Config::defaut();
        let oui = |n: &str, v: bool| lire_dword(CLE, n).map_or(v, |x| x != 0);
        let mut serveurs: Vec<String> = lire_liste(CLE, "Serveurs").unwrap_or_else(|| d.serveurs.clone());
        serveurs.retain(|s| crate::ntp::nom_valide(s));
        serveurs.truncate(MAX_SERVEURS);
        Config {
            mode: match lire_dword(CLE, "Mode") {
                Some(1) => Mode::Domaine,
                Some(2) => Mode::Internet,
                _ => Mode::Auto,
            },
            serveurs,
            intervalle_min: lire_dword(CLE, "IntervalleMinutes").filter(|v| (5..=10080).contains(v)).unwrap_or(d.intervalle_min),
            au_demarrage: oui("SynchroAuDemarrage", d.au_demarrage),
            au_reveil: oui("SynchroAuReveil", d.au_reveil),
            seuil_s: lire_dword(CLE, "ConfirmerAuDelaSecondes").filter(|v| *v == 0 || (10..=86400).contains(v)).unwrap_or(d.seuil_s),
            alerter_echecs: oui("AlerterEchecs", d.alerter_echecs),
            notifier_succes: oui("NotifierSucces", d.notifier_succes),
            anti_quitter: oui("ProtectionAntiQuitter", d.anti_quitter),
            avec_windows: oui("DemarrerAvecWindows", d.avec_windows),
            journal_jours: lire_dword(CLE, "JournalJours").filter(|v| (7..=3650).contains(v)).unwrap_or(d.journal_jours),
        }
    }

    pub fn enregistrer(&self) -> Result<(), u32> {
        let m = match self.mode {
            Mode::Auto => 0,
            Mode::Domaine => 1,
            Mode::Internet => 2,
        };
        ecrire_dword(CLE, "Mode", m)?;
        ecrire_liste(CLE, "Serveurs", &self.serveurs)?;
        ecrire_dword(CLE, "IntervalleMinutes", self.intervalle_min)?;
        ecrire_dword(CLE, "SynchroAuDemarrage", self.au_demarrage as u32)?;
        ecrire_dword(CLE, "SynchroAuReveil", self.au_reveil as u32)?;
        ecrire_dword(CLE, "ConfirmerAuDelaSecondes", self.seuil_s)?;
        ecrire_dword(CLE, "JournalJours", self.journal_jours)?;
        ecrire_dword(CLE, "AlerterEchecs", self.alerter_echecs as u32)?;
        ecrire_dword(CLE, "NotifierSucces", self.notifier_succes as u32)?;
        ecrire_dword(CLE, "ProtectionAntiQuitter", self.anti_quitter as u32)?;
        ecrire_dword(CLE, "DemarrerAvecWindows", self.avec_windows as u32)
    }

    /// Applique le démarrage automatique : icône (clé Run) et service.
    pub fn appliquer_demarrage(&self) -> Result<(), u32> {
        regler_demarrage(self.avec_windows)?;
        crate::service::regler_type_demarrage(self.avec_windows)
    }
}

pub const MAX_SERVEURS: usize = 6;

/// Serveurs publics proposés dans la liste à cocher : nom, gestionnaire, remarque.
pub const EXEMPLES: [(&str, &str, &str); 8] = [
    ("fr.pool.ntp.org", "Projet NTP Pool, serveurs en France", ""),
    ("europe.pool.ntp.org", "Projet NTP Pool, serveurs en Europe", ""),
    ("ntp.obspm.fr", "Observatoire de Paris", ""),
    ("ptbtime1.ptb.de", "PTB, institut de métrologie allemand", ""),
    ("ntp.metas.ch", "METAS, institut fédéral de métrologie suisse", ""),
    ("time.cloudflare.com", "Cloudflare", ""),
    ("time.windows.com", "Microsoft", ""),
    ("time.google.com", "Google", "Utilisé seul : le cocher décoche les autres"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Statut {
    Inconnu,
    EnCours,
    Ok,
    Douceur,
    /// Windows a reçu la demande et rattrape l'écart progressivement.
    ParWindows,
    Attente,
    Echec,
}

const CODES: [(Statut, &str); 7] = [
    (Statut::Inconnu, "inconnu"),
    (Statut::EnCours, "encours"),
    (Statut::Ok, "ok"),
    (Statut::Douceur, "douceur"),
    (Statut::ParWindows, "windows"),
    (Statut::Attente, "attente"),
    (Statut::Echec, "echec"),
];

#[derive(Clone, PartialEq, Debug)]
pub struct Etat {
    pub statut: Statut,
    pub detail: String,
    pub source: String,
    pub via_domaine: bool,
    pub ecart_ms: Option<i64>,
    pub derniere: i64,
    pub prochaine: i64,
    pub echecs: u32,
    pub numero: u32,
    pub controleurs: Vec<String>,
}

impl Etat {
    pub fn vide() -> Etat {
        Etat {
            statut: Statut::Inconnu,
            detail: String::new(),
            source: String::new(),
            via_domaine: false,
            ecart_ms: None,
            derniere: 0,
            prochaine: 0,
            echecs: 0,
            numero: 0,
            controleurs: Vec::new(),
        }
    }

    pub fn lire() -> Etat {
        let t = |n: &str| lire_texte(CLE_ETAT, n).unwrap_or_default();
        let code = t("Statut");
        Etat {
            statut: CODES.iter().find(|c| c.1 == code).map_or(Statut::Inconnu, |c| c.0),
            detail: t("Detail"),
            source: t("Source"),
            via_domaine: lire_dword(CLE_ETAT, "ViaDomaine") == Some(1),
            ecart_ms: t("EcartMs").parse().ok(),
            derniere: t("Derniere").parse().unwrap_or(0),
            prochaine: t("Prochaine").parse().unwrap_or(0),
            echecs: lire_dword(CLE_ETAT, "Echecs").unwrap_or(0),
            numero: lire_dword(CLE_ETAT, "Numero").unwrap_or(0),
            controleurs: lire_liste(CLE_ETAT, "Controleurs").unwrap_or_default(),
        }
    }

    pub fn publier(&mut self) {
        self.numero = self.numero.wrapping_add(1);
        let code = CODES.iter().find(|c| c.0 == self.statut).map_or("inconnu", |c| c.1);
        let _ = ecrire_texte(CLE_ETAT, "Statut", code);
        let _ = ecrire_texte(CLE_ETAT, "Detail", &self.detail);
        let _ = ecrire_texte(CLE_ETAT, "Source", &self.source);
        let _ = ecrire_dword(CLE_ETAT, "ViaDomaine", self.via_domaine as u32);
        let _ = ecrire_texte(CLE_ETAT, "EcartMs", &self.ecart_ms.map(|v| v.to_string()).unwrap_or_default());
        let _ = ecrire_texte(CLE_ETAT, "Derniere", &self.derniere.to_string());
        let _ = ecrire_texte(CLE_ETAT, "Prochaine", &self.prochaine.to_string());
        let _ = ecrire_dword(CLE_ETAT, "Echecs", self.echecs);
        let _ = ecrire_liste(CLE_ETAT, "Controleurs", &self.controleurs);
        // Écrit en dernier : signale à l'interface que tout le reste est à jour.
        let _ = ecrire_dword(CLE_ETAT, "Numero", self.numero);
    }
}
