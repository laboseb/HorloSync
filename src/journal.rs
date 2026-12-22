//! Journal CSV des synchronisations : durée réglable, 5 000 lignes au plus.
use crate::win::{heure_locale, unix};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

/// Plafond, appliqué même si aucune synchronisation ne réussit jamais.
pub const MAX_LIGNES: usize = 5000;
const ENTETE: &str = "\u{FEFF}Instant;Date;Heure;Source;Ecart (ms);Niveau;Resultat;Nombre;Depuis\r\n";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Niveau {
    Ok,
    Correction,
    Echec,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ligne {
    pub quand: i64,
    pub source: String,
    pub ecart_ms: Option<i64>,
    pub niveau: Niveau,
    pub resultat: String,
    /// Échecs identiques regroupés : combien, et instant du premier.
    pub nombre: u32,
    pub depuis: i64,
}

impl Ligne {
    pub fn neuve(quand: i64, source: &str, ecart_ms: Option<i64>, niveau: Niveau, resultat: &str) -> Ligne {
        Ligne { quand, source: source.into(), ecart_ms, niveau, resultat: resultat.into(), nombre: 1, depuis: quand }
    }

    pub fn texte(&self) -> String {
        if self.nombre > 1 { format!("{} ({} fois)", self.resultat, self.nombre) } else { self.resultat.clone() }
    }

    /// Seuls les échecs sans mesure se regroupent : les autres portent un écart à garder.
    fn regroupable(&self) -> bool {
        self.niveau == Niveau::Echec && self.ecart_ms.is_none()
    }
}

/// Deux tâches du service écrivent dans le journal : chacune son tour.
static TOUR: Mutex<()> = Mutex::new(());

pub fn dossier() -> PathBuf {
    let base = std::env::var_os("ProgramData").unwrap_or_else(|| "C:\\ProgramData".into());
    PathBuf::from(base).join("HorloSync")
}

pub fn fichier() -> PathBuf {
    dossier().join("journal.csv")
}

fn propre(s: &str) -> String {
    s.chars().map(|c| if c == ';' || c.is_control() || c == '"' { ' ' } else { c }).collect()
}

fn vers_csv(l: &Ligne) -> String {
    let d = heure_locale(l.quand);
    format!(
        "{};{:02}/{:02}/{};{:02}:{:02}:{:02};{};{};{};{};{};{}\r\n",
        l.quand, d.wDay, d.wMonth, d.wYear, d.wHour, d.wMinute, d.wSecond,
        propre(&l.source),
        l.ecart_ms.map(|v| v.to_string()).unwrap_or_default(),
        match l.niveau { Niveau::Ok => "ok", Niveau::Correction => "correction", Niveau::Echec => "echec" },
        propre(&l.resultat),
        l.nombre,
        horodate(l.depuis)
    )
}

fn horodate(t: i64) -> String {
    let d = heure_locale(t);
    format!("{:02}/{:02}/{} {:02}:{:02}:{:02}", d.wDay, d.wMonth, d.wYear, d.wHour, d.wMinute, d.wSecond)
}

/// Instant Unix d'un « jj/mm/aaaa hh:mm:ss » en heure locale.
fn lire_horodate(s: &str) -> Option<i64> {
    let n: Vec<u16> = s.split(['/', ' ', ':']).map(|x| x.parse().ok()).collect::<Option<_>>()?;
    if n.len() != 6 { return None; }
    crate::win::unix_depuis_locale(n[2], n[1], n[0], n[3], n[4], n[5])
}

fn depuis_csv(s: &str) -> Option<Ligne> {
    let c: Vec<&str> = s.trim_end().split(';').collect();
    if c.len() < 7 {
        return None;
    }
    let quand = c[0].parse().ok()?;
    Some(Ligne {
        quand,
        source: c[3].to_string(),
        ecart_ms: c[4].parse().ok(),
        niveau: match c[5] { "ok" => Niveau::Ok, "correction" => Niveau::Correction, _ => Niveau::Echec },
        resultat: c[6].to_string(),
        // Absents des journaux des versions 1.0.0 et 1.0.1.
        nombre: c.get(7).and_then(|n| n.parse().ok()).unwrap_or(1).max(1),
        depuis: c.get(8).and_then(|d| lire_horodate(d)).unwrap_or(quand),
    })
}

/// Ajoute `l` à `v` (la plus récente en tête). Vrai si le fichier doit être réécrit,
/// faux si une simple ligne en fin de fichier suffit.
fn integrer(v: &mut Vec<Ligne>, mut l: Ligne) -> bool {
    let mut reecrire = false;
    if l.regroupable() {
        // Avec plusieurs serveurs muets, leurs échecs alternent : on cherche dans toute
        // la série d'échecs en cours, pas seulement sur la dernière ligne.
        let serie = v.iter().take_while(|x| x.regroupable()).count();
        if let Some(i) = v[..serie].iter().position(|x| x.source == l.source && x.resultat == l.resultat) {
            let ancien = v.remove(i);
            l.nombre = ancien.nombre.saturating_add(1);
            l.depuis = ancien.depuis;
            reecrire = true;
        }
    }
    v.insert(0, l);
    if v.len() > MAX_LIGNES {
        v.truncate(MAX_LIGNES);
        reecrire = true;
    }
    reecrire
}

pub fn ajouter(l: &Ligne) {
    let _tour = TOUR.lock().unwrap_or_else(|e| e.into_inner());
    // Une ligne propre d'emblée, pour la comparer à celles relues du fichier.
    let l = Ligne { source: propre(&l.source), resultat: propre(&l.resultat), ..l.clone() };
    let mut v = lire();
    if integrer(&mut v, l.clone()) && remplacer(&v) {
        return;
    }
    let f = fichier();
    let neuf = !f.exists();
    if let Ok(mut h) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
        let t = if neuf { format!("{ENTETE}{}", vers_csv(&l)) } else { vers_csv(&l) };
        let _ = h.write_all(t.as_bytes());
    }
}

/// Au démarrage : met l'en-tête à jour et applique le plafond.
pub fn mettre_a_niveau() {
    let _tour = TOUR.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(b) = std::fs::read(fichier()) else { return };
    let mut v = lire();
    if !b.starts_with(ENTETE.as_bytes()) || v.len() > MAX_LIGNES {
        v.truncate(MAX_LIGNES);
        remplacer(&v);
    }
}

/// Les lignes du journal, la plus récente en tête.
pub fn lire() -> Vec<Ligne> {
    let Ok(b) = std::fs::read(fichier()) else { return Vec::new() };
    let mut v: Vec<Ligne> = String::from_utf8_lossy(&b).lines().filter_map(depuis_csv).collect();
    v.reverse();
    v
}

/// Retire les lignes de plus de `jours` jours, en remplaçant le fichier d'un bloc.
pub fn purger(jours: u32) {
    let _tour = TOUR.lock().unwrap_or_else(|e| e.into_inner());
    let limite = unix() - jours as i64 * 86400;
    let mut v = lire();
    let avant = v.len();
    // Les lignes « futures » (horloge fausse à l'époque) partent aussi au-delà d'un jour.
    v.retain(|l| l.quand >= limite && l.quand <= unix() + 86400);
    if v.len() != avant {
        remplacer(&v);
    }
}

/// Remplace des noms de source dans tout le journal (noms réels laissés par la 1.0.0).
pub fn renommer(f: impl Fn(&str) -> Option<String>) {
    let _tour = TOUR.lock().unwrap_or_else(|e| e.into_inner());
    let mut v = lire();
    let mut change = false;
    for l in v.iter_mut() {
        if let Some(n) = f(&l.source) {
            l.source = n;
            change = true;
        }
    }
    if change {
        remplacer(&v);
    }
}

/// Réécrit le fichier d'un bloc. `v` est classé du plus récent au plus ancien.
fn remplacer(v: &[Ligne]) -> bool {
    let mut t = String::from(ENTETE);
    for l in v.iter().rev() {
        t.push_str(&vers_csv(l));
    }
    let tmp = dossier().join("journal.tmp");
    let ok = std::fs::write(&tmp, t).is_ok() && std::fs::rename(&tmp, fichier()).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp); // fichier ouvert dans Excel, par exemple
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aller_retour() {
        let l = Ligne::neuve(1_797_935_000, "SRV1", Some(-42), Niveau::Correction, "Corrigée");
        assert_eq!(depuis_csv(&vers_csv(&l)), Some(l.clone()));
        let sale = Ligne { resultat: "a;b\r\nc\"".into(), ecart_ms: None, ..l };
        let t = vers_csv(&sale);
        assert_eq!(t.matches(';').count(), 8);
        assert_eq!(depuis_csv(&t).unwrap().ecart_ms, None);
        assert!(depuis_csv(ENTETE).is_none());
        // ligne écrite par la 1.0.1
        let v = depuis_csv("1797935000;22/12/2026;11:23:20;SRV1;-42;ok;À l’heure").unwrap();
        assert_eq!((v.nombre, v.depuis), (1, 1_797_935_000));
    }

    fn echec(t: i64, s: &str) -> Ligne {
        Ligne::neuve(t, s, None, Niveau::Echec, "Échec : pas de réponse")
    }

    #[test]
    fn regroupement() {
        let mut v = Vec::new();
        for t in 0..12 {
            for s in ["a", "b", "c"] {
                integrer(&mut v, echec(100 + t, s));
            }
        }
        assert_eq!(v.len(), 3);
        assert_eq!((v[0].source.as_str(), v[0].nombre, v[0].depuis, v[0].quand), ("c", 12, 100, 111));
        assert_eq!(v[0].texte(), "Échec : pas de réponse (12 fois)");
        // une réussite clôt la série : l'échec suivant ouvre une nouvelle ligne
        assert!(!integrer(&mut v, Ligne::neuve(200, "a", Some(3), Niveau::Ok, "À l’heure")));
        assert!(!integrer(&mut v, echec(201, "a")));
        assert_eq!((v.len(), v[0].nombre), (5, 1));
        // un motif différent n'est pas mélangé
        integrer(&mut v, Ligne::neuve(202, "a", None, Niveau::Echec, "Échec : DNS"));
        assert_eq!(v.len(), 6);
    }

    #[test]
    fn plafond() {
        let mut v = Vec::new();
        for t in 0..MAX_LIGNES as i64 + 10 {
            integrer(&mut v, Ligne::neuve(t, "a", Some(1), Niveau::Ok, "x"));
        }
        assert_eq!(v.len(), MAX_LIGNES);
        assert_eq!((v[0].quand, v[MAX_LIGNES - 1].quand), (MAX_LIGNES as i64 + 9, 10));
    }
}
