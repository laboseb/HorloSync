//! Décisions de synchronisation, séparées de Windows pour pouvoir être testées.

/// En dessous, on considère que le PC est à l'heure.
pub const TOLERANCE_MS: i64 = 50;
/// Jusqu'à cet écart, la correction se fait en douceur, sans saut.
pub const DOUCEUR_MAX_MS: i64 = 1000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Role {
    /// PC ou serveur hors domaine.
    Autonome,
    /// PC ou serveur membre d'un domaine.
    Membre,
    /// Contrôleur de domaine secondaire.
    Controleur,
    /// Contrôleur « émulateur PDC » : la référence de tout le domaine.
    ControleurPrincipal,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Auto,
    Domaine,
    Internet,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Rien,
    DemanderAccord,
    ParWindows,
    Douceur,
    Saut,
}

/// La référence à utiliser est-elle un contrôleur de domaine ?
pub fn source_domaine(mode: Mode, role: Role) -> bool {
    match mode {
        Mode::Domaine => true,
        Mode::Internet => false,
        Mode::Auto => matches!(role, Role::Membre | Role::Controleur),
    }
}

pub fn decider(ecart_ms: i64, seuil_s: u32, accord: bool, role: Role, via_domaine: bool) -> Action {
    let e = ecart_ms.saturating_abs();
    if e < TOLERANCE_MS {
        return Action::Rien;
    }
    if seuil_s > 0 && e > seuil_s as i64 * 1000 && !accord {
        return Action::DemanderAccord;
    }
    // Un contrôleur de domaine n'est jamais corrigé directement : son heure
    // engage tout le domaine, on passe toujours par le service de temps Windows.
    if via_domaine || matches!(role, Role::Controleur | Role::ControleurPrincipal) {
        return Action::ParWindows;
    }
    if e <= DOUCEUR_MAX_MS {
        Action::Douceur
    } else {
        Action::Saut
    }
}

/// Ce qui est montré et enregistré à la place du vrai nom d'un contrôleur.
pub const CONTROLEUR: &str = "Contrôleur de domaine";

/// Étiquette publique d'un contrôleur : primaire (émulateur PDC), sinon secondaire.
/// Le service et l'interface la calculent chacun de leur côté, d'où l'ordre alphabétique.
pub fn etiquette(nom: &str, tous: &[String], pdc: &str) -> String {
    if !pdc.is_empty() && nom.eq_ignore_ascii_case(pdc) {
        return format!("{CONTROLEUR} primaire");
    }
    let mut v: Vec<String> = tous.iter().filter(|s| !s.eq_ignore_ascii_case(pdc)).map(|s| s.to_lowercase()).collect();
    v.sort();
    match v.iter().position(|s| *s == nom.to_lowercase()) {
        Some(0) => format!("{CONTROLEUR} secondaire"),
        Some(i) => format!("{CONTROLEUR} secondaire {}", i + 1),
        None => CONTROLEUR.into(),
    }
}

/// Les serveurs de Google étalent les secondes intercalaires : ils ne se mélangent
/// pas avec ceux qui ne le font pas.
pub fn est_google(s: &str) -> bool {
    let s = s.split(':').next().unwrap_or("").trim_end_matches('.').to_lowercase();
    s.strip_suffix(".google.com").map_or(false, |d| d.starts_with("time") && !d.contains('.'))
}

/// Ajoute un serveur en retirant ceux qui ne vont pas avec lui. Vrai s'il en a retiré.
pub fn ajouter_compatible(liste: &mut Vec<String>, s: &str) -> bool {
    let avant = liste.len();
    liste.retain(|x| est_google(x) == est_google(s));
    let retire = liste.len() != avant;
    liste.push(s.to_string());
    retire
}

/// Sélection en cours dans la liste à cocher.
#[derive(Clone, Default)]
pub struct Choix {
    pub liste: Vec<String>,
    /// Ce qui était choisi avant de cocher Google, rétabli si on le décoche.
    avant: Option<Vec<String>>,
}

impl Choix {
    pub fn nouveau(liste: &[String]) -> Choix {
        Choix { liste: liste.to_vec(), avant: None }
    }

    pub fn a(&self, s: &str) -> bool {
        self.liste.iter().any(|x| x.eq_ignore_ascii_case(s))
    }

    /// Peut-on encore cocher `s` ? Google libère toujours la place, et inversement.
    pub fn cochable(&self, s: &str, max: usize) -> bool {
        self.a(s) || self.liste.iter().filter(|x| est_google(x) == est_google(s)).count() < max
    }

    pub fn basculer(&mut self, s: &str, max: usize) {
        if !self.cochable(s, max) {
            return;
        }
        if self.a(s) {
            self.liste.retain(|x| !x.eq_ignore_ascii_case(s));
            if est_google(s) {
                if let Some(v) = self.avant.take() {
                    self.liste = v;
                }
            }
        } else {
            let precedent = self.liste.clone();
            let retire = ajouter_compatible(&mut self.liste, s);
            self.avant = (est_google(s) && retire).then_some(precedent);
        }
    }
}

/// Délai avant un nouvel essai après `echecs` échecs de suite, en minutes.
pub fn attente_apres_echec(echecs: u32, intervalle_min: u32) -> u32 {
    let m = match echecs {
        0 | 1 => 1,
        2 => 5,
        3 => 15,
        _ => 30,
    };
    m.min(intervalle_min)
}

/// « +0,018 s », « −2,310 s », « +12 min 03 s », « −3 h 05 min », « +412 j »
pub fn texte_ecart(ms: i64) -> String {
    let signe = if ms < 0 { "−" } else { "+" };
    let a = ms.unsigned_abs();
    let s = a / 1000;
    if s < 60 {
        format!("{signe}{},{:03} s", s, a % 1000)
    } else if s < 3600 {
        format!("{signe}{} min {:02} s", s / 60, s % 60)
    } else if s < 86400 {
        format!("{signe}{} h {:02} min", s / 3600, s % 3600 / 60)
    } else {
        format!("{signe}{} j", s / 86400)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decisions() {
        use Action::*;
        use Role::*;
        assert_eq!(decider(18, 300, false, Autonome, false), Rien);
        assert_eq!(decider(-49, 300, false, Membre, true), Rien);
        assert_eq!(decider(-600, 300, false, Autonome, false), Douceur);
        assert_eq!(decider(2310, 300, false, Autonome, false), Saut);
        assert_eq!(decider(2310, 300, false, Membre, true), ParWindows);
        assert_eq!(decider(-720_000, 300, false, Autonome, false), DemanderAccord);
        assert_eq!(decider(-720_000, 300, true, Autonome, false), Saut);
        assert_eq!(decider(-720_000, 0, false, Autonome, false), Saut);
        assert_eq!(decider(300_000, 300, false, Autonome, false), Saut);
        // jamais de correction directe d'un contrôleur de domaine
        for e in [60, 900, 5000, 900_000] {
            assert_eq!(decider(e, 0, true, ControleurPrincipal, false), ParWindows);
            assert_eq!(decider(e, 0, true, Controleur, false), ParWindows);
        }
        assert_eq!(decider(i64::MIN, 300, false, Autonome, false), DemanderAccord);
    }

    #[test]
    fn sources() {
        assert!(source_domaine(Mode::Auto, Role::Membre));
        assert!(!source_domaine(Mode::Auto, Role::Autonome));
        assert!(!source_domaine(Mode::Auto, Role::ControleurPrincipal));
        assert!(source_domaine(Mode::Auto, Role::Controleur));
        assert!(!source_domaine(Mode::Internet, Role::Membre));
    }

    #[test]
    fn google_seul() {
        for (s, v) in [("time.google.com", true), ("TIME3.google.com", true), ("time.google.com:123", true), ("maps.google.com", false), ("time.google.com.exemple.fr", false), ("time.x.google.com", false), ("time.windows.com", false)] {
            assert_eq!(est_google(s), v, "{s}");
        }
        let v: Vec<String> = ["10.0.0.1", "ntp.obspm.fr"].map(String::from).to_vec();
        let mut c = Choix::nouveau(&v);
        c.basculer("time.google.com", 6);
        assert_eq!(c.liste, ["time.google.com"]);
        c.basculer("time.google.com", 6); // décoché : tout revient, dans l'ordre
        assert_eq!(c.liste, v);
        c.basculer("time.google.com", 6);
        c.basculer("ntp.metas.ch", 6); // un autre serveur chasse Google
        assert_eq!(c.liste, ["ntp.metas.ch"]);
        c.basculer("ntp.metas.ch", 6);
        assert!(c.liste.is_empty());
    }

    #[test]
    fn six_au_plus() {
        let mut c = Choix::default();
        for i in 0..8 {
            c.basculer(&format!("s{i}"), 6);
        }
        assert_eq!(c.liste.len(), 6);
        assert!(!c.cochable("s7", 6) && c.cochable("s1", 6) && c.cochable("time.google.com", 6));
        c.basculer("time.google.com", 6);
        assert_eq!(c.liste.len(), 1);
    }

    #[test]
    fn etiquettes() {
        let t: Vec<String> = ["SRV2.X", "SRV3.X", "SRV1.X"].map(String::from).to_vec();
        assert_eq!(etiquette("srv1.x", &t, "SRV1.X"), "Contrôleur de domaine primaire");
        assert_eq!(etiquette("SRV2.X", &t, "SRV1.X"), "Contrôleur de domaine secondaire");
        assert_eq!(etiquette("SRV3.X", &t, "SRV1.X"), "Contrôleur de domaine secondaire 2");
        assert_eq!(etiquette("SRV9.X", &t, "SRV1.X"), "Contrôleur de domaine");
    }

    #[test]
    fn textes() {
        assert_eq!(texte_ecart(18), "+0,018 s");
        assert_eq!(texte_ecart(-2310), "−2,310 s");
        assert_eq!(texte_ecart(-720_000), "−12 min 00 s");
        assert_eq!(texte_ecart(3_900_000), "+1 h 05 min");
        assert_eq!(texte_ecart(0), "+0,000 s");
        assert_eq!(attente_apres_echec(1, 180), 1);
        assert_eq!(attente_apres_echec(9, 180), 30);
    }
}
