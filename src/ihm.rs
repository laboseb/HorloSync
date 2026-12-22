//! Icône près de l'horloge, fenêtre principale, bulle et alerte.
use crate::aide::{Bloc, Image, SUJETS, SUJET_ETAT};
use crate::bureau::{self, borner_opacite, texte_date, COULEURS, POLICES, TAILLES};
use crate::config::*;
use crate::dessin::*;
use crate::journal::{self, Ligne, Niveau};
use crate::moteur::{ajouter_compatible, est_google, etiquette, texte_ecart, Choix, Mode, CONTROLEUR};
use crate::ntp;
use crate::win::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::System::Services::SERVICE_RUNNING;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcessId};
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const COPYRIGHT: &str = "© S.BAILLEUL - Dec 2026 - Freeware";
const L: f32 = 920.0;
const H: f32 = 640.0;
const NAV: f32 = 208.0;
const X0: f32 = 244.0; // bord gauche du contenu
const LC: f32 = 640.0; // largeur du contenu
const BULLE: (f32, f32) = (320.0, 232.0);
const ALERTE: (f32, f32) = (360.0, 190.0);

const CL_ICONE: &str = "HorloSyncIcone";
const CL_FENETRE: &str = "HorloSyncFenetre";
const CL_REGLAGES: &str = "HorloSyncReglages";
const CL_BULLE: &str = "HorloSyncBulle";
const WM_ICONE: u32 = WM_APP + 1;
const WM_OUVRIR: u32 = WM_APP + 2;
const WM_TESTS: u32 = WM_APP + 3;
const WM_REELS: u32 = WM_APP + 4;
const DEMASQUE_MS: u64 = 5 * 60_000;
const BOITE: R = R { x: 334.0, y: 206.0, l: 460.0, h: 214.0 };
const BALLON_CLIC: u32 = WM_USER + 5;
const TIMER: usize = 1;
const WM_MOUSELEAVE: u32 = 0x02A3;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lancement {
    Icone,
    Fenetre,
    Reglages,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Etat,
    Serveurs,
    Reglages,
    Bureau,
    Journal,
    Aide,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Case {
    Demarrage,
    Reveil,
    Echecs,
    Succes,
    Windows,
    AntiQuitter,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Aller(Page),
    Synchro,
    Corriger,
    PlusTard,
    Ouvrir,
    ChoisirMode(Mode),
    Monter(usize),
    Oter(usize),
    Ajouter,
    OuvrirListe,
    FermerListe,
    PrendreListe,
    Exemple(usize),
    Tester,
    Demasquer,
    Masquer,
    ValiderCode,
    FermerCode,
    Cocher(Case),
    MenuIntervalle(R),
    MenuSeuil(R),
    MenuDuree(R),
    Enregistrer,
    Annuler,
    Elever,
    Exporter,
    BurActif,
    BurAvantPlan(bool),
    BurVerrou,
    BurPleinEcran,
    BurCadre,
    BurPolice(R),
    BurDate(R),
    BurTaille(R),
    BurCouleur(R),
    BurOpacite(R),
    Sujet(usize),
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Zone {
    r: R,
    a: Act,
}

struct Fen {
    h: HWND,
    echelle: f32,
    zones: Vec<Zone>,
    focus: Option<Act>,
    clavier: bool,
    survol: Option<Act>,
}

impl Fen {
    fn neuve() -> Fen {
        Fen { h: 0, echelle: 1.0, zones: Vec::new(), focus: None, clavier: false, survol: None }
    }
}

struct App {
    role: Lancement,
    icone: HWND,
    fen: Fen,
    bulle: Fen,
    bulle_alerte: bool,
    saisie: HWND,
    champ_code: HWND,
    code_ouvert: bool,
    code_erreur: String,
    code_essais: u32,
    code_bloque: u64,
    demasque: u64,
    police_saisie: HFONT,
    page: Page,
    sujet: usize,
    glisse: Option<R>,
    choix: Option<Choix>,
    etat: Etat,
    service: bool,
    eleve: bool,
    serveur: bool,
    cfg: Config,
    brouillon: Config,
    message: String,
    journal: Vec<Ligne>,
    haut: usize,
    icone_posee: bool,
    icone_vue: (usize, String),
    fermee_a: u64,
    muette_jusqua: u64,
    signale: u32,
    demande_a: u64,
    tours: u32,
    msg_barre: u32,
}

thread_local! { static APP: RefCell<Option<App>> = const { RefCell::new(None) }; }
static TESTS: Mutex<Option<HashMap<String, Result<ntp::Mesure, String>>>> = Mutex::new(None);
/// Contrôleurs démasqués : étiquette -> (nom DNS, IPv4). Vide tant que le code n'est pas donné.
static REELS: Mutex<Option<HashMap<String, (String, String)>>> = Mutex::new(None);
static TEST_EN_COURS: Mutex<bool> = Mutex::new(false);

/// Accès à l'état de l'application. Aucune fonction Windows bloquante ou modale
/// ne doit être appelée à l'intérieur.
fn avec<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

pub fn instance() -> HINSTANCE {
    unsafe { GetModuleHandleW(null()) }
}

fn copier(dst: &mut [u16], s: &str) {
    let max = dst.len() - 1;
    let mut n = 0;
    for c in s.chars() {
        let mut b = [0u16; 2];
        let e = c.encode_utf16(&mut b);
        if n + e.len() > max {
            break;
        }
        dst[n..n + e.len()].copy_from_slice(e);
        n += e.len();
    }
    dst[n] = 0;
}

fn hm(t: i64) -> String {
    let d = heure_locale(t);
    format!("{:02}:{:02}", d.wHour, d.wMinute)
}

fn meme_jour(t: i64) -> bool {
    let (a, b) = (heure_locale(t), heure_locale(unix()));
    (a.wYear, a.wMonth, a.wDay) == (b.wYear, b.wMonth, b.wDay)
}

fn quand(t: i64) -> String {
    let d = heure_locale(t);
    if meme_jour(t) { hm(t) } else { format!("{:02}/{:02} à {}", d.wDay, d.wMonth, hm(t)) }
}

fn dans(t: i64) -> String {
    let m = (t - unix() + 30).max(0) / 60;
    match m {
        0 => "dans un instant".into(),
        1..=59 => format!("dans {m} min"),
        _ => format!("dans {} h {:02} min", m / 60, m % 60),
    }
}

fn date_longue(d: &SYSTEMTIME) -> String {
    const J: [&str; 7] = ["Dimanche", "Lundi", "Mardi", "Mercredi", "Jeudi", "Vendredi", "Samedi"];
    const M: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];
    let jour = if d.wDay == 1 { "1er".to_string() } else { d.wDay.to_string() };
    format!("{} {} {} {}", J[d.wDayOfWeek as usize % 7], jour, M[(d.wMonth as usize + 11) % 12], d.wYear)
}

/// Vrai nom et adresse d'un contrôleur, si le code a été donné.
fn reel(etiq: &str) -> Option<(String, String)> {
    REELS.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(etiq).cloned()
}

/// « Contrôleur de domaine secondaire » -> « Contrôleur secondaire »
fn court(etiq: &str) -> String {
    match etiq.strip_prefix(CONTROLEUR) {
        Some("") => CONTROLEUR.into(),
        Some(r) => format!("Contrôleur{r}"),
        None => etiq.into(),
    }
}

/// Contrôleurs du domaine : (étiquette, vrai nom). Interroge l'annuaire : à lancer hors de l'interface.
fn lister_controleurs() -> Vec<(String, String)> {
    let (_, domaine) = role();
    let tous = controleurs(&domaine);
    let pdc = primaire(&domaine);
    tous.iter().map(|n| (etiquette(n, &tous, &pdc), n.clone())).collect()
}

fn ipv4(nom: &str) -> String {
    use std::net::ToSocketAddrs;
    let mut v: Vec<String> = (nom, 123u16).to_socket_addrs().map(|a| a.filter(|x| x.is_ipv4()).map(|x| x.ip().to_string()).collect()).unwrap_or_default();
    v.dedup();
    if v.is_empty() { "IP inconnue".into() } else { v.join(", ") }
}

impl App {
    fn titre(&self) -> &'static str {
        if !self.service {
            return "Service HorloSync arrêté";
        }
        if self.demande_a != 0 {
            return "Vérification en cours";
        }
        match self.etat.statut {
            Statut::Inconnu => "Première vérification à venir",
            Statut::EnCours => "Vérification en cours",
            Statut::Ok => "Le PC est à l’heure",
            Statut::Douceur | Statut::ParWindows => "Correction en cours",
            Statut::Attente => "Écart important détecté",
            Statut::Echec => {
                if self.etat.ecart_ms.is_some() { "L’heure n’a pas pu être réglée" } else { "Aucun serveur ne répond" }
            }
        }
    }

    fn en_cours(&self) -> bool {
        self.service && (self.etat.statut == Statut::EnCours || self.demande_a != 0)
    }

    fn attend_accord(&self) -> bool {
        self.service && self.etat.statut == Statut::Attente
    }

    fn ecart(&self) -> String {
        match self.etat.ecart_ms {
            _ if self.en_cours() => "mesure…".into(),
            Some(v) => texte_ecart(v),
            None => "non mesuré".into(),
        }
    }

    fn source_courte(&self) -> String {
        match reel(&self.etat.source) {
            _ if !self.etat.via_domaine => self.etat.source.clone(),
            Some((nom, _)) => nom.split('.').next().unwrap_or("").to_string(),
            None => court(&self.etat.source),
        }
    }

    fn demasque(&self) -> bool {
        self.demasque != 0
    }

    /// Numéro de l'icône à montrer (voir res/horlosync.rc).
    fn numero_icone(&self) -> usize {
        if !self.service {
            return 5;
        }
        match self.etat.statut {
            _ if self.demande_a != 0 => 3,
            Statut::EnCours | Statut::Douceur | Statut::ParWindows => 3,
            Statut::Attente => 4,
            Statut::Echec if self.etat.ecart_ms.is_some() => 4,
            Statut::Echec => 5,
            Statut::Ok | Statut::Inconnu => 2,
        }
    }

    fn modifie(&self) -> bool {
        self.eleve && self.brouillon != self.cfg
    }

    // -------------------------------------------------------- composants

    fn bouton(&mut self, t: &Toile, bulle: bool, z: R, texte: &str, a: Act, fond: Option<u32>) {
        let f = if bulle { &mut self.bulle } else { &mut self.fen };
        let survol = f.survol == Some(a);
        match fond {
            Some(c) => {
                t.arrondi(z, 8.0, c);
                if survol {
                    t.arrondi(z, 8.0, 0x26FFFFFF);
                }
                t.centre(texte, z, 14.5, Graisse::Gras, NUIT);
            }
            None => {
                if survol {
                    t.arrondi(z, 8.0, TRAIT);
                }
                t.contour(z, 8.0, BORD, 1.0);
                t.centre(texte, z, 14.0, Graisse::Normal, TEXTE);
            }
        }
        Self::zone(f, t, z, a);
    }

    fn zone(f: &mut Fen, t: &Toile, z: R, a: Act) {
        if f.clavier && f.focus == Some(a) {
            t.contour(r(z.x - 3.0, z.y - 3.0, z.l + 6.0, z.h + 6.0), 10.0, BLANC, 2.0);
        }
        f.zones.push(Zone { r: z, a });
    }

    fn radio(&mut self, t: &Toile, y: f32, texte: &str, actif: bool, a: Act) {
        let c = if self.eleve { TEXTE } else { DOUX };
        t.cercle(X0 + 10.0, y + 14.0, 8.0, if actif { OR } else { BORD }, 2.0);
        if actif {
            t.disque(X0 + 10.0, y + 14.0, 4.5, OR);
        }
        let z = r(X0, y, LC, 28.0);
        t.texte(texte, r(X0 + 32.0, y, LC - 32.0, 28.0), 14.0, Graisse::Normal, c);
        if self.eleve {
            Self::zone(&mut self.fen, t, z, a);
        }
    }

    fn case(&mut self, t: &Toile, y: f32, texte: &str, cochee: bool, q: Case) {
        let c = if self.eleve { TEXTE } else { DOUX };
        Self::coche(t, X0 + 1.0, y + 7.0, cochee, if self.eleve { OR } else { BORD });
        t.texte(texte, r(X0 + 32.0, y, LC - 32.0, 32.0), 14.0, Graisse::Normal, c);
        if self.eleve {
            Self::zone(&mut self.fen, t, r(X0, y, LC, 32.0), Act::Cocher(q));
        }
    }

    fn coche(t: &Toile, x: f32, y: f32, cochee: bool, fond: u32) {
        let b = r(x, y, 18.0, 18.0);
        if cochee {
            t.arrondi(b, 4.0, fond);
            t.trait_(x + 4.5, y + 9.5, x + 8.0, y + 13.0, NUIT, 2.2);
            t.trait_(x + 8.0, y + 13.0, x + 14.0, y + 5.0, NUIT, 2.2);
        } else {
            t.contour(b, 4.0, BORD, 1.6);
        }
    }

    fn liste(&mut self, t: &Toile, z: R, texte: &str, a: Act) {
        t.arrondi(z, 6.0, PANNEAU);
        t.contour(z, 6.0, BORD, 1.0);
        if !self.eleve {
            t.texte(texte, r(z.x + 12.0, z.y, z.l - 40.0, z.h), 14.0, Graisse::Normal, DOUX);
            return;
        }
        self.champ_liste(t, z, texte, a);
    }

    /// Liste déroulante active, quels que soient les droits.
    fn champ_liste(&mut self, t: &Toile, z: R, texte: &str, a: Act) {
        t.arrondi(z, 6.0, PANNEAU);
        t.contour(z, 6.0, BORD, 1.0);
        t.texte(texte, r(z.x + 12.0, z.y, z.l - 40.0, z.h), 14.0, Graisse::Normal, TEXTE);
        {
            let (cx, cy) = (z.x + z.l - 18.0, z.y + z.h / 2.0);
            t.trait_(cx - 5.0, cy - 2.5, cx, cy + 2.5, TEXTE, 1.6);
            t.trait_(cx, cy + 2.5, cx + 5.0, cy - 2.5, TEXTE, 1.6);
            Self::zone(&mut self.fen, t, z, a);
        }
    }

    /// Bas des pages Serveurs et Réglages.
    fn pied(&mut self, t: &Toile) {
        let y = H - 26.0 - 44.0;
        if self.eleve {
            let m = if self.modifie() { "Modifications non enregistrées".to_string() } else { self.message.clone() };
            t.texte(&m, r(X0, y, LC - 270.0, 44.0), 13.0, Graisse::Normal, if self.modifie() { AMBRE } else { VERT });
            if self.modifie() {
                self.bouton(t, false, r(X0 + LC - 248.0, y, 104.0, 44.0), "Annuler", Act::Annuler, None);
                self.bouton(t, false, r(X0 + LC - 132.0, y, 132.0, 44.0), "Enregistrer", Act::Enregistrer, Some(OR));
            }
        } else {
            t.texte("Réglages réservés aux administrateurs.", r(X0, y, LC - 250.0, 44.0), 14.0, Graisse::Normal, DOUX);
            self.bouton(t, false, r(X0 + LC - 224.0, y, 224.0, 44.0), "Modifier (administrateur)", Act::Elever, None);
        }
    }

    // -------------------------------------------------------- fenêtre

    fn peindre(&mut self, t: &Toile) {
        self.fen.zones.clear();
        t.plein(r(0.0, 0.0, L, H), NUIT);
        t.plein(r(0.0, 0.0, NAV, H), NUIT_FONCE);
        let pages = [(Page::Etat, "État"), (Page::Serveurs, "Serveurs"), (Page::Reglages, "Réglages"), (Page::Bureau, "Horloge du bureau"), (Page::Journal, "Journal"), (Page::Aide, "Aide")];
        // Réglage personnel : sans objet dans la fenêtre ouverte en administrateur, qui peut
        // tourner sous un autre compte.
        let perso = self.role != Lancement::Reglages;
        for (i, (p, nom)) in pages.iter().filter(|x| perso || x.0 != Page::Bureau).enumerate() {
            let z = r(12.0, 20.0 + i as f32 * 48.0, NAV - 24.0, 44.0);
            let ici = self.page == *p;
            if ici {
                t.arrondi(z, 8.0, OR);
            } else if self.fen.survol == Some(Act::Aller(*p)) {
                t.arrondi(z, 8.0, PANNEAU);
            }
            let (g, c) = if ici { (Graisse::Gras, NUIT) } else { (Graisse::Normal, 0xFFC9D3EA) };
            t.texte(nom, r(z.x + 14.0, z.y, z.l - 20.0, z.h), 14.5, g, c);
            Self::zone(&mut self.fen, t, z, Act::Aller(*p));
        }
        t.texte("Aide : touche F1", r(12.0, H - 66.0, NAV - 16.0, 20.0), 13.0, Graisse::Normal, DOUX);
        t.plein(r(0.0, H - 40.0, NAV, 2.0), OR);
        t.ajuste(COPYRIGHT, r(12.0, H - 31.0, NAV - 18.0, 18.0), 11.0, 7.0, DOUX);
        match self.page {
            Page::Etat => self.page_etat(t),
            Page::Serveurs if self.choix.is_some() => self.page_exemples(t),
            Page::Serveurs => self.page_serveurs(t),
            Page::Reglages => self.page_reglages(t),
            Page::Bureau => self.page_bureau(t),
            Page::Journal => self.page_journal(t),
            Page::Aide => self.page_aide(t),
        }
        if self.code_ouvert {
            self.boite_code(t);
        }
    }

    /// Demande du code administrateur, par-dessus la page.
    fn boite_code(&mut self, t: &Toile) {
        self.fen.zones.clear();
        let b = BOITE;
        t.plein(r(0.0, 0.0, L, H), 0xB0060B18);
        t.arrondi(b, 12.0, NUIT);
        t.contour(b, 12.0, BORD, 1.0);
        t.texte("Code administrateur", r(b.x + 24.0, b.y + 16.0, b.l - 48.0, 30.0), 18.0, Graisse::Gras, TEXTE);
        t.texte("Il affiche les noms DNS et adresses IPv4 pendant 5 minutes.", r(b.x + 24.0, b.y + 46.0, b.l - 48.0, 24.0), 13.5, Graisse::Normal, DOUX);
        let z = r(b.x + 24.0, b.y + 80.0, b.l - 48.0, 36.0);
        t.arrondi(z, 6.0, PANNEAU);
        t.contour(z, 6.0, BORD, 1.0);
        t.texte(&self.code_erreur, r(b.x + 24.0, b.y + 118.0, b.l - 48.0, 24.0), 13.0, Graisse::Normal, CORAIL);
        self.bouton(t, false, r(b.x + b.l - 264.0, b.y + b.h - 60.0, 110.0, 44.0), "Annuler", Act::FermerCode, None);
        self.bouton(t, false, r(b.x + b.l - 142.0, b.y + b.h - 60.0, 118.0, 44.0), "Démasquer", Act::ValiderCode, Some(OR));
    }

    fn page_etat(&mut self, t: &Toile) {
        let mut d: SYSTEMTIME = unsafe { std::mem::zeroed() };
        unsafe { GetLocalTime(&mut d) };
        t.horloge(X0 + 125.0, 157.0, 125.0, d.wHour, d.wMinute, d.wSecond);
        let x = X0 + 284.0;
        let l = X0 + LC - x + 20.0;
        t.texte(self.titre(), r(x, 52.0, l, 40.0), 25.0, Graisse::Gras, TEXTE);
        t.texte(&format!("{:02}:{:02}:{:02}", d.wHour, d.wMinute, d.wSecond), r(x, 92.0, l, 68.0), 54.0, Graisse::Fin, TEXTE);
        t.texte(&date_longue(&d), r(x, 162.0, l, 24.0), 15.0, Graisse::Normal, DOUX);
        let z = r(x, 206.0, 234.0, 46.0);
        if self.attend_accord() && self.demande_a == 0 {
            self.bouton(t, false, z, "Corriger l’heure du PC", Act::Corriger, Some(OR));
        } else if self.en_cours() {
            t.arrondi(z, 8.0, TRAIT);
            t.centre("Interrogation du serveur…", z, 14.5, Graisse::Gras, DOUX);
        } else {
            self.bouton(t, false, z, "Synchroniser maintenant", Act::Synchro, Some(TURQUOISE));
        }

        let y = 322.0;
        t.texte("Écart mesuré avec la référence", r(X0, y, 400.0, 24.0), 14.0, Graisse::Normal, DOUX);
        let e = self.etat.ecart_ms.filter(|_| !self.en_cours());
        let sens = match e {
            Some(v) if v >= crate::moteur::TOLERANCE_MS => "  (le PC avance)",
            Some(v) if v <= -crate::moteur::TOLERANCE_MS => "  (le PC retarde)",
            _ => "",
        };
        t.droite(&format!("{}{sens}", self.ecart()), r(X0 + 240.0, y, LC - 240.0, 24.0), 18.0, Graisse::Gras, TEXTE);
        t.arrondi(r(X0, y + 36.0, LC, 6.0), 3.0, TRAIT);
        t.arrondi(r(X0 + LC / 2.0 - 32.0, y + 36.0, 64.0, 6.0), 3.0, 0xFF6FCBA0);
        if let Some(v) = e {
            let px = X0 + LC / 2.0 + (v.clamp(-1000, 1000) as f32 / 1000.0) * (LC / 2.0 - 10.0);
            let hors = v.abs() > 1000;
            t.disque(px, y + 39.0, 9.5, NUIT);
            t.disque(px, y + 39.0, 7.0, if hors { ROUGE } else { BLANC });
        }
        t.texte("−1 s", r(X0, y + 50.0, 60.0, 18.0), 12.0, Graisse::Normal, DOUX);
        t.centre("0", r(X0 + LC / 2.0 - 30.0, y + 50.0, 60.0, 18.0), 12.0, Graisse::Normal, DOUX);
        t.droite("+1 s", r(X0 + LC - 60.0, y + 50.0, 60.0, 18.0), 12.0, Graisse::Normal, DOUX);

        t.plein(r(X0, y + 90.0, LC, 1.0), TRAIT);
        let source = if self.etat.source.is_empty() {
            "aucune pour l’instant".to_string()
        } else {
            match reel(&self.etat.source).filter(|_| self.etat.via_domaine) {
                Some((nom, ip)) => format!("{nom} ({ip})"),
                None if self.etat.via_domaine => self.etat.source.clone(),
                None => format!("{}, serveur Internet", self.etat.source),
            }
        };
        let derniere = if self.etat.derniere == 0 { "aucune pour l’instant".into() } else { quand(self.etat.derniere) };
        let prochaine = if !self.service {
            "service arrêté".into()
        } else if self.etat.prochaine == 0 {
            "bientôt".into()
        } else if self.etat.statut == Statut::ParWindows {
            "nouvelle mesure toutes les 30 secondes".into()
        } else {
            format!("{}, {}", quand(self.etat.prochaine), dans(self.etat.prochaine))
        };
        let detail = if !self.service {
            "L’heure n’est plus surveillée. Voir Aide, « En cas de problème ».".to_string()
        } else if self.attend_accord() {
            "Vérifiez l’heure affichée ci-dessus avant d’accepter.".into()
        } else if self.etat.detail.is_empty() {
            "–".into()
        } else {
            self.etat.detail.clone()
        };
        for (i, (nom, v)) in [("Source utilisée", source), ("Dernière vérification", derniere), ("Prochaine", prochaine), ("Résultat", detail)].iter().enumerate() {
            let yy = y + 106.0 + i as f32 * 30.0;
            t.texte(nom, r(X0, yy, 170.0, 26.0), 14.0, Graisse::Normal, DOUX);
            t.texte(v, r(X0 + 176.0, yy, LC - 176.0, 26.0), 14.0, Graisse::Normal, TEXTE);
        }
    }

    fn page_serveurs(&mut self, t: &Toile) {
        t.texte("Source de l’heure", r(X0, 18.0, LC, 30.0), 20.0, Graisse::Gras, TEXTE);
        t.bloc("NTP est le protocole qui permet à un PC de demander l’heure exacte à un serveur de temps. Les échanges passent par le port UDP 123, à ouvrir au pare-feu pour joindre un serveur Internet.", r(X0, 51.0, LC, 38.0), 13.0, DOUX);
        let c = self.brouillon.clone();
        self.radio(t, 92.0, "Automatique : contrôleur de domaine si le PC est dans un domaine, sinon Internet", c.mode == Mode::Auto, Act::ChoisirMode(Mode::Auto));
        self.radio(t, 120.0, "Contrôleur de domaine uniquement", c.mode == Mode::Domaine, Act::ChoisirMode(Mode::Domaine));
        self.radio(t, 148.0, "Serveurs Internet uniquement (déconseillé dans un domaine)", c.mode == Mode::Internet, Act::ChoisirMode(Mode::Internet));

        t.texte("Serveurs, par ordre d’essai", r(X0, 184.0, 300.0, 32.0), 16.0, Graisse::Gras, TEXTE);
        let test = *TEST_EN_COURS.lock().unwrap_or_else(|e| e.into_inner());
        let z = r(X0 + LC - 116.0, 184.0, 116.0, 32.0);
        if test {
            t.centre("Test en cours…", z, 13.5, Graisse::Normal, DOUX);
        } else {
            self.bouton(t, false, z, "Tester tout", Act::Tester, None);
        }
        let dc: Vec<String> = self.etat.controleurs.iter().take(3).cloned().collect();
        if !dc.is_empty() {
            let z = r(X0 + LC - 242.0, 184.0, 116.0, 32.0);
            if self.demasque() {
                self.bouton(t, false, z, "Masquer", Act::Masquer, None);
            } else {
                self.bouton(t, false, z, "Démasquer", Act::Demasquer, None);
            }
        }
        let n = dc.len() + c.serveurs.len();
        let hl = 28.0;
        let y = 224.0;
        t.arrondi(r(X0, y, LC, hl * (n.max(1) as f32 + 1.0)), 8.0, PANNEAU);
        for (nom, x) in [("Serveur", 14.0), ("Origine", 284.0), ("Dernier test", 394.0)] {
            t.texte(nom, r(X0 + x, y, 200.0, hl), 13.0, Graisse::Normal, DOUX);
        }
        if n == 0 {
            t.texte("Aucun serveur : ajoutez-en un ci-dessous.", r(X0 + 14.0, y + hl, LC - 28.0, hl), 14.0, Graisse::Normal, DOUX);
        }
        let res = TESTS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
        for (i, s) in dc.iter().chain(c.serveurs.iter()).enumerate() {
            let yy = y + hl * (i as f32 + 1.0);
            let domaine = i < dc.len();
            t.plein(r(X0, yy, LC, 1.0), TRAIT);
            match reel(s).filter(|_| domaine) {
                Some((nom, ip)) => {
                    let genre = s.strip_prefix(CONTROLEUR).unwrap_or("").trim();
                    t.ajuste(&format!("{nom} ({genre})"), r(X0 + 14.0, yy, 264.0, hl), 14.0, 10.0, OR);
                    t.ajuste(&ip, r(X0 + 284.0, yy, 104.0, hl), 14.0, 9.0, OR);
                }
                None => {
                    t.texte(s, r(X0 + 14.0, yy, 264.0, hl), 14.0, Graisse::Gras, TEXTE);
                    t.texte(if domaine { "Domaine" } else { "Internet" }, r(X0 + 284.0, yy, 104.0, hl), 14.0, Graisse::Normal, TEXTE);
                }
            }
            let (m, coul) = match res.get(s) {
                None => ("–".to_string(), DOUX),
                Some(Ok(m)) => (format!("Répond, écart {}", texte_ecart(m.ecart_ms)), VERT),
                Some(Err(e)) => (format!("{}{}", e.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default(), e.chars().skip(1).collect::<String>()), CORAIL),
            };
            t.texte(&m, r(X0 + 394.0, yy, if self.eleve && !domaine { 176.0 } else { 238.0 }, hl), 13.5, Graisse::Normal, coul);
            if self.eleve && !domaine {
                let k = i - dc.len();
                if k > 0 {
                    let b = r(X0 + LC - 66.0, yy + 1.0, 30.0, hl - 2.0);
                    let (cx, cy) = (b.x + 15.0, b.y + 14.0);
                    t.trait_(cx - 5.0, cy, cx, cy - 5.0, TEXTE, 1.8);
                    t.trait_(cx + 5.0, cy, cx, cy - 5.0, TEXTE, 1.8);
                    t.trait_(cx, cy - 5.0, cx, cy + 6.0, TEXTE, 1.8);
                    Self::zone(&mut self.fen, t, b, Act::Monter(k));
                }
                let b = r(X0 + LC - 34.0, yy + 1.0, 30.0, hl - 2.0);
                let (cx, cy) = (b.x + 15.0, b.y + 14.0);
                t.trait_(cx - 4.5, cy - 4.5, cx + 4.5, cy + 4.5, CORAIL, 1.8);
                t.trait_(cx + 4.5, cy - 4.5, cx - 4.5, cy + 4.5, CORAIL, 1.8);
                Self::zone(&mut self.fen, t, b, Act::Oter(k));
            }
        }
        if self.eleve {
            let zs = self.zone_saisie();
            t.arrondi(r(zs.x - 10.0, zs.y - 7.0, zs.l + 20.0, 34.0), 6.0, PANNEAU);
            t.contour(r(zs.x - 10.0, zs.y - 7.0, zs.l + 20.0, 34.0), 6.0, BORD, 1.0);
            self.bouton(t, false, r(X0 + 316.0, zs.y - 7.0, 96.0, 34.0), "Ajouter", Act::Ajouter, None);
            self.bouton(t, false, r(X0 + 424.0, zs.y - 7.0, 216.0, 34.0), "Choisir dans une liste", Act::OuvrirListe, None);
        }
        self.pied(t);
    }

    fn zone_saisie(&self) -> R {
        r(X0 + 10.0, 528.0, 284.0, 20.0)
    }

    /// Serveurs publics à cocher.
    fn page_exemples(&mut self, t: &Toile) {
        let Some(c) = self.choix.clone() else { return };
        t.texte("Choisir un serveur Internet", r(X0, 22.0, LC, 32.0), 20.0, Graisse::Gras, TEXTE);
        t.texte("Cochez jusqu’à 6 serveurs. HorloSync les essaie dans l’ordre de la liste.", r(X0, 54.0, LC, 24.0), 14.0, Graisse::Normal, 0xFFC9D3EA);
        let hl = 36.0;
        let y0 = 94.0;
        t.arrondi(r(X0, y0, LC, 32.0 + hl * EXEMPLES.len() as f32 + 12.0), 8.0, PANNEAU);
        t.texte("Serveur", r(X0 + 48.0, y0, 200.0, 32.0), 13.0, Graisse::Normal, DOUX);
        t.texte("Qui le gère", r(X0 + 290.0, y0, 200.0, 32.0), 13.0, Graisse::Normal, DOUX);
        let mut y = y0 + 32.0;
        for (i, (nom, qui, note)) in EXEMPLES.iter().enumerate() {
            let h = if note.is_empty() { hl } else { hl + 12.0 };
            let (coche, libre) = (c.a(nom), c.cochable(nom, MAX_SERVEURS));
            t.plein(r(X0, y, LC, 1.0), TRAIT);
            Self::coche(t, X0 + 15.0, y + h / 2.0 - 9.0, coche, OR);
            t.texte(nom, r(X0 + 48.0, y, 236.0, h), 14.0, Graisse::Gras, if libre { TEXTE } else { DOUX });
            let moitie = if note.is_empty() { h } else { h / 2.0 + 4.0 };
            t.texte(qui, r(X0 + 290.0, y, LC - 300.0, moitie), 14.0, Graisse::Normal, if libre { 0xFFC9D3EA } else { DOUX });
            if !note.is_empty() {
                t.texte(note, r(X0 + 290.0, y + h / 2.0 - 1.0, LC - 300.0, h / 2.0 - 4.0), 12.5, Graisse::Normal, AMBRE);
            }
            if libre {
                Self::zone(&mut self.fen, t, r(X0 + 4.0, y + 2.0, LC - 8.0, h - 3.0), Act::Exemple(i));
            }
            y += h;
        }
        let perso = c.liste.iter().filter(|s| !EXEMPLES.iter().any(|e| e.0.eq_ignore_ascii_case(s))).count();
        let mut info = String::from("Dans un domaine, ces serveurs ne servent pas en mode automatique : les PC suivent les contrôleurs.");
        if perso > 0 {
            info = format!("{} saisi{} à la main {} aussi. {info}", if perso == 1 { "1 serveur".into() } else { format!("{perso} serveurs") }, if perso > 1 { "s" } else { "" }, if perso > 1 { "comptent" } else { "compte" });
        }
        t.bloc(&info, r(X0, y + 24.0, LC, 40.0), 13.0, 0xFFC9D3EA);
        let n = c.liste.len();
        let compte = if c.liste.iter().any(|s| est_google(s)) {
            "Google seul, les autres sont décochés".to_string()
        } else if n == 0 {
            "Cochez au moins un serveur".into()
        } else if n >= MAX_SERVEURS {
            format!("{n} sur {MAX_SERVEURS} : décochez-en un pour changer")
        } else {
            format!("{n} sur {MAX_SERVEURS} choisi{}", if n > 1 { "s" } else { "" })
        };
        let yb = H - 26.0 - 44.0;
        t.texte(&compte, r(X0, yb, 320.0, 44.0), 13.5, Graisse::Normal, if n == 0 { AMBRE } else { DOUX });
        self.bouton(t, false, r(X0 + LC - 312.0, yb, 104.0, 44.0), "Annuler", Act::FermerListe, None);
        let z = r(X0 + LC - 196.0, yb, 196.0, 44.0);
        if n == 0 {
            t.arrondi(z, 8.0, TRAIT);
            t.centre("Utiliser ces serveurs", z, 14.5, Graisse::Gras, DOUX);
        } else {
            self.bouton(t, false, z, "Utiliser ces serveurs", Act::PrendreListe, Some(OR));
        }
    }

    fn page_reglages(&mut self, t: &Toile) {
        let c = self.brouillon.clone();
        let nom = |v: &[(u32, &str)], x: u32| v.iter().find(|i| i.0 == x).map(|i| i.1.to_string());
        let h2 = |s: &str, y: f32| t.texte(s, r(X0, y, LC, 30.0), 18.0, Graisse::Gras, TEXTE);
        let gris = if self.eleve { TEXTE } else { DOUX };

        h2("Application", 14.0);
        self.case(t, 44.0, "Démarrer avec Windows (10, 11 et Server 2012 à 2025)", c.avec_windows, Case::Windows);
        self.case(t, 74.0, "Protection anti-Quitter", c.anti_quitter, Case::AntiQuitter);
        t.bloc("« Quitter » est bloqué et l’icône revient d’elle-même si on la ferme de force.", r(X0 + 32.0, 104.0, LC - 32.0, 22.0), 13.0, DOUX);

        h2("Quand synchroniser", 138.0);
        t.texte("Toutes les", r(X0, 170.0, 90.0, 36.0), 14.0, Graisse::Normal, gris);
        let z = r(X0 + 80.0, 170.0, 160.0, 36.0);
        let v = nom(&INTERVALLES, c.intervalle_min).unwrap_or(format!("{} minutes", c.intervalle_min));
        self.liste(t, z, &v, Act::MenuIntervalle(z));
        self.case(t, 210.0, "Au démarrage de Windows", c.au_demarrage, Case::Demarrage);
        self.case(t, 240.0, "À la sortie de veille", c.au_reveil, Case::Reveil);

        h2("Prudence et alertes", 286.0);
        t.texte("Demander confirmation si l’écart dépasse", r(X0, 318.0, 290.0, 36.0), 14.0, Graisse::Normal, gris);
        let z = r(X0 + 288.0, 318.0, 170.0, 36.0);
        let v = nom(&SEUILS, c.seuil_s).unwrap_or(format!("{} secondes", c.seuil_s));
        self.liste(t, z, &v, Act::MenuSeuil(z));
        self.case(t, 358.0, "Alerter après 3 échecs de suite", c.alerter_echecs, Case::Echecs);
        self.case(t, 388.0, "Notifier chaque synchronisation réussie", c.notifier_succes, Case::Succes);

        h2("Journal", 434.0);
        t.texte("Conserver les vérifications pendant", r(X0, 466.0, 290.0, 36.0), 14.0, Graisse::Normal, gris);
        let z = r(X0 + 288.0, 466.0, 170.0, 36.0);
        let v = nom(&DUREES, c.journal_jours).unwrap_or(format!("{} jours", c.journal_jours));
        self.liste(t, z, &v, Act::MenuDuree(z));
        t.texte("5 000 lignes au plus", r(X0 + 474.0, 466.0, LC - 474.0, 36.0), 13.0, Graisse::Normal, DOUX);
        self.pied(t);
    }

    fn option(&mut self, t: &Toile, z: R, texte: &str, etat: Option<bool>, coche: bool, a: Act) {
        match etat {
            Some(choisi) => {
                t.cercle(z.x + 10.0, z.y + 16.0, 8.0, if choisi { OR } else { BORD }, 2.0);
                if choisi {
                    t.disque(z.x + 10.0, z.y + 16.0, 4.5, OR);
                }
            }
            None => Self::coche(t, z.x + 1.0, z.y + 7.0, coche, OR),
        }
        t.texte(texte, r(z.x + 32.0, z.y, z.l - 32.0, z.h), 14.0, Graisse::Normal, TEXTE);
        Self::zone(&mut self.fen, t, z, a);
    }

    fn page_bureau(&mut self, t: &Toile) {
        const CLAIR: u32 = 0xFFC9D3EA;
        let c = bureau::cfg();
        let d = bureau::maintenant();
        t.texte("Horloge du bureau", r(X0, 18.0, 300.0, 34.0), 20.0, Graisse::Gras, TEXTE);
        self.option(t, r(X0 + LC - 258.0, 20.0, 258.0, 32.0), "Afficher l’heure sur le bureau", None, c.actif, Act::BurActif);

        // Aperçu : un bureau et une application
        let z = r(X0, 62.0, LC, 176.0);
        t.plein(r(z.x, z.y, z.l, 98.0), 0xFF3D6E9E);
        t.plein(r(z.x, z.y + 98.0, z.l, 78.0), 0xFF2F5A3F);
        if c.actif {
            t.disque(z.x + 422.0, z.y + 76.0, 42.0, 0xFFF5DFA0);
        }
        let horloge = |t: &Toile| {
            if !c.actif {
                return;
            }
            if let Some(i) = bureau::rendre(&c, &d, t.echelle(), false) {
                let (l, h) = (i.l as f32 / t.echelle(), i.h as f32 / t.echelle());
                let k = (150.0 / h).min(400.0 / l);
                let i = if k < 1.0 { bureau::rendre(&c, &d, t.echelle() * k, false) } else { Some(i) };
                if let Some(i) = i {
                    let (l, h) = (i.l as f32 / t.echelle(), i.h as f32 / t.echelle());
                    t.composer(&i, z.x + 325.0 - l / 2.0, z.y + 78.0 - h / 2.0, c.opacite);
                }
            }
        };
        if !c.avant_plan {
            horloge(t);
        }
        t.arrondi(r(z.x + 40.0, z.y + 22.0, 250.0, 118.0), 6.0, 0xFFF3F5F9);
        t.plein(r(z.x + 40.0, z.y + 28.0, 250.0, 18.0), 0xFFD5DCE8);
        t.texte("Une application", r(z.x + 50.0, z.y + 24.0, 200.0, 22.0), 12.0, Graisse::Normal, NUIT);
        for (i, l) in [200.0, 155.0, 175.0].iter().enumerate() {
            t.plein(r(z.x + 50.0, z.y + 58.0 + i as f32 * 17.0, *l, 8.0), 0xFFC5CDDB);
        }
        if c.avant_plan {
            horloge(t);
        }
        t.plein(r(z.x, z.y + 156.0, z.l, 20.0), 0xFFEDF1F8);
        if !c.actif {
            t.centre("Horloge non affichée", r(z.x + 300.0, z.y + 50.0, 320.0, 50.0), 16.0, Graisse::Gras, BLANC);
        }

        let y = 254.0;
        let h2 = |s: &str, x: f32, y: f32| t.texte(s, r(x, y, 300.0, 24.0), 15.0, Graisse::Gras, TEXTE);
        h2("Emplacement", X0, y);
        self.option(t, r(X0, y + 28.0, 300.0, 32.0), "Toujours en avant-plan", Some(c.avant_plan), false, Act::BurAvantPlan(true));
        self.option(t, r(X0, y + 60.0, 300.0, 32.0), "Uniquement sur le bureau", Some(!c.avant_plan), false, Act::BurAvantPlan(false));
        h2("Position", X0, y + 106.0);
        self.option(t, r(X0, y + 134.0, 300.0, 32.0), "Verrouiller et laisser passer les clics", None, c.verrou, Act::BurVerrou);
        self.option(t, r(X0, y + 166.0, 300.0, 32.0), "Masquer pendant un plein écran", None, c.masquer_plein_ecran, Act::BurPleinEcran);
        let (aide, coul) = if c.verrou {
            ("Pour la déplacer, déverrouillez-la puis faites-la glisser. Sa place est retenue.", CLAIR)
        } else {
            ("Faites glisser l’horloge sur l’écran, puis verrouillez-la.", TURQUOISE)
        };
        t.bloc(aide, r(X0, y + 204.0, 290.0, 60.0), 13.0, coul);

        let x = X0 + 340.0;
        h2("Apparence", x, y);
        let nom_date = |f: u32| if f == 3 { "Sans date".to_string() } else { texte_date(f, d.wDayOfWeek, d.wDay, d.wMonth, d.wYear) };
        let nom = |v: &[(u32, &str)], k: u32| v.iter().find(|i| i.0 == k).map_or(String::new(), |i| i.1.to_string());
        let ch = |i: f32| r(x + 88.0, y + 28.0 + i * 42.0, 212.0, 36.0);
        for (i, (lib, val, a)) in [
            ("Police", c.police.clone(), Act::BurPolice(ch(0.0))),
            ("Date", nom_date(c.format_date), Act::BurDate(ch(1.0))),
            ("Taille", nom(&TAILLES, c.taille), Act::BurTaille(ch(2.0))),
            ("Couleur", nom(&COULEURS, c.couleur), Act::BurCouleur(ch(3.0))),
        ].into_iter().enumerate() {
            let z = ch(i as f32);
            t.texte(lib, r(x, z.y, 84.0, z.h), 14.0, Graisse::Normal, TEXTE);
            self.champ_liste(t, z, &val, a);
        }
        let yo = y + 28.0 + 4.0 * 42.0;
        t.texte("Opacité", r(x, yo, 84.0, 36.0), 14.0, Graisse::Normal, TEXTE);
        let g = r(x + 80.0, yo, 172.0, 36.0);
        let part = (c.opacite - bureau::OPACITE_MIN) as f32 / (bureau::OPACITE_MAX - bureau::OPACITE_MIN) as f32;
        let px = g.x + 8.0 + part * (g.l - 16.0);
        t.arrondi(r(g.x + 4.0, yo + 15.5, g.l - 8.0, 5.0), 2.5, TRAIT);
        t.arrondi(r(g.x + 4.0, yo + 15.5, (px - g.x - 4.0).max(5.0), 5.0), 2.5, OR);
        t.disque(px, yo + 18.0, 8.0, OR);
        Self::zone(&mut self.fen, t, g, Act::BurOpacite(g));
        t.droite(&format!("{} %", c.opacite), r(x + 250.0, yo, 50.0, 36.0), 14.0, Graisse::Gras, if c.opacite < 20 { AMBRE } else { TEXTE });
        self.option(t, r(x, yo + 40.0, 300.0, 32.0), "Cadre d’isolement derrière le texte", None, c.cadre, Act::BurCadre);
        if c.opacite < 20 {
            t.texte("À ce niveau, l’heure est difficile à lire.", r(x, yo + 74.0, 300.0, 22.0), 13.0, Graisse::Normal, AMBRE);
        }
        t.texte("Réglage personnel, appliqué tout de suite : chaque utilisateur a le sien.", r(X0, H - 44.0, LC, 24.0), 13.0, Graisse::Normal, DOUX);
    }

    fn lignes_visibles() -> usize {
        12
    }

    fn page_journal(&mut self, t: &Toile) {
        t.texte("Dernières vérifications", r(X0, 26.0, 400.0, 36.0), 20.0, Graisse::Gras, TEXTE);
        if !self.journal.is_empty() {
            self.bouton(t, false, r(X0 + LC - 150.0, 24.0, 150.0, 40.0), "Exporter en CSV", Act::Exporter, None);
        }
        let nv = Self::lignes_visibles();
        self.haut = self.haut.min(self.journal.len().saturating_sub(nv));
        let vues = self.journal.len().min(nv);
        let hl = 38.0;
        let y = 84.0;
        t.arrondi(r(X0, y, LC, hl * (vues.max(1) as f32 + 1.0)), 8.0, PANNEAU);
        t.texte("Date et heure", r(X0 + 14.0, y, 110.0, hl), 13.0, Graisse::Normal, DOUX);
        t.texte("Source", r(X0 + 128.0, y, 130.0, hl), 13.0, Graisse::Normal, DOUX);
        t.droite("Écart", r(X0 + 280.0, y, 94.0, hl), 13.0, Graisse::Normal, DOUX);
        t.texte("Résultat", r(X0 + 390.0, y, 200.0, hl), 13.0, Graisse::Normal, DOUX);
        if vues == 0 {
            t.texte("Aucune vérification pour l’instant.", r(X0 + 14.0, y + hl, LC - 28.0, hl), 14.0, Graisse::Normal, DOUX);
        }
        for (i, l) in self.journal.iter().skip(self.haut).take(nv).enumerate() {
            let yy = y + hl * (i as f32 + 1.0);
            let d = heure_locale(l.quand);
            t.plein(r(X0, yy, LC, 1.0), TRAIT);
            t.texte(&format!("{:02}/{:02} à {}", d.wDay, d.wMonth, hm(l.quand)), r(X0 + 14.0, yy, 112.0, hl), 14.0, Graisse::Normal, TEXTE);
            // Le fichier ne contient que l'étiquette ; le vrai nom n'apparaît qu'avec le code.
            let source = match reel(&l.source) {
                Some((nom, _)) => nom.split('.').next().unwrap_or("").to_string(),
                None => court(&l.source),
            };
            t.ajuste(if source.is_empty() { "–" } else { &source }, r(X0 + 128.0, yy, 152.0, hl), 14.0, 11.0, TEXTE);
            t.droite(&l.ecart_ms.map(texte_ecart).unwrap_or("–".into()), r(X0 + 280.0, yy, 94.0, hl), 14.0, Graisse::Normal, TEXTE);
            let c = match l.niveau { Niveau::Ok => TEXTE, Niveau::Correction => AMBRE, Niveau::Echec => CORAIL };
            t.ajuste(&l.texte(), r(X0 + 390.0, yy, LC - 400.0, hl), 13.5, 11.0, c);
        }
        let bas = if self.journal.len() > nv {
            format!("{} à {} sur {}. Molette ou flèches pour défiler. {} jours conservés.", self.haut + 1, self.haut + vues, self.journal.len(), self.cfg.journal_jours)
        } else {
            format!("Les {} derniers jours sont conservés sur le PC.", self.cfg.journal_jours)
        };
        t.texte(&bas, r(X0, H - 46.0, LC, 24.0), 13.0, Graisse::Normal, DOUX);
    }

    fn page_aide(&mut self, t: &Toile) {
        // Sommaire, en deux groupes
        let mut y = 22.0;
        let mut groupe = "";
        for (i, s) in SUJETS.iter().enumerate() {
            if s.groupe != groupe {
                groupe = s.groupe;
                y += if i > 0 { 12.0 } else { 0.0 };
                t.texte(groupe, r(X0 + 2.0, y, 164.0, 24.0), 12.5, Graisse::Normal, DOUX);
                y += 26.0;
            }
            let z = r(X0 - 10.0, y, 170.0, 36.0);
            let ici = i == self.sujet;
            if ici || self.fen.survol == Some(Act::Sujet(i)) {
                t.arrondi(z, 6.0, if ici { TRAIT } else { PANNEAU });
            }
            t.texte(s.nom, r(z.x + 12.0, z.y, z.l - 16.0, z.h), 13.5, if ici { Graisse::Gras } else { Graisse::Normal }, TEXTE);
            Self::zone(&mut self.fen, t, z, Act::Sujet(i));
            y += 39.0;
        }
        let s = &SUJETS[self.sujet];
        let (x, l) = (X0 + 186.0, LC - 186.0);
        const CLAIR: u32 = 0xFFC9D3EA;
        t.texte(s.nom, r(x, 20.0, l, 32.0), 20.0, Graisse::Gras, TEXTE);
        let h = t.hauteur(s.intro, l, 14.0);
        t.bloc(s.intro, r(x, 53.0, l, h + 4.0), 14.0, CLAIR);
        let mut y = 53.0 + h + 14.0;
        let mut ligne_avant = false;
        for b in s.blocs {
            let ligne = matches!(b, Bloc::Ligne(..));
            if ligne && !ligne_avant {
                y += 4.0;
            }
            ligne_avant = ligne;
            match b {
                Bloc::Titre(n) => {
                    t.texte(n, r(x, y + 4.0, l, 24.0), 15.0, Graisse::Gras, TEXTE);
                    y += 34.0;
                }
                Bloc::Texte(n) => {
                    let h = t.hauteur(n, l, 13.5);
                    t.bloc(n, r(x, y, l, h + 4.0), 13.5, CLAIR);
                    y += h + 8.0;
                }
                Bloc::Carte(img, titre, texte, etiq) => {
                    let lt = l - 84.0;
                    let ht = t.hauteur(texte, lt, 13.0);
                    let h = (ht + 42.0).max(62.0);
                    let z = r(x, y, l, h);
                    t.arrondi(z, 10.0, PANNEAU);
                    let mut etiq = *etiq;
                    match img {
                        Image::Icone(n) => {
                            t.icone(*n, x + 15.0, y + (h - 42.0) / 2.0, 42.0);
                            let connu = !self.service || self.etat.statut != Statut::Inconnu;
                            if self.sujet == SUJET_ETAT && connu && self.numero_icone() == *n {
                                t.contour(z, 10.0, TURQUOISE, 2.0);
                                etiq = "En ce moment";
                            }
                        }
                        Image::Dessin(p) => t.picto(*p, x + 20.0, y + (h - 32.0) / 2.0, 32.0, OR),
                    }
                    let yt = y + (h - ht - 24.0) / 2.0;
                    let mut lm = lt;
                    if !etiq.is_empty() {
                        let le = t.largeur(etiq, 12.0) + 22.0;
                        let ze = r(x + l - 12.0 - le, yt + 1.0, le, 20.0);
                        t.arrondi(ze, 10.0, TURQUOISE);
                        t.centre(etiq, ze, 12.0, Graisse::Gras, NUIT);
                        lm -= le;
                    }
                    t.texte(titre, r(x + 72.0, yt, lm, 22.0), 14.5, Graisse::Gras, TEXTE);
                    t.bloc(texte, r(x + 72.0, yt + 23.0, lt, ht + 4.0), 13.0, CLAIR);
                    y += h + 8.0;
                }
                Bloc::Schema(e) => {
                    let lb = (l - 2.0 * 30.0) / 3.0;
                    // Hauteur commune, selon le titre le plus long.
                    let ht = e.iter().map(|b| t.hauteur(b.1, lb - 8.0, 14.0)).fold(0.0, f32::max);
                    let hb = 86.0 + ht;
                    for (i, (p, titre, texte)) in e.iter().enumerate() {
                        let bx = x + i as f32 * (lb + 30.0);
                        let z = r(bx, y, lb, hb);
                        t.arrondi(z, 10.0, PANNEAU);
                        t.contour(z, 10.0, if i == 1 { TURQUOISE } else { TRAIT }, if i == 1 { 1.6 } else { 1.0 });
                        t.picto(*p, bx + lb / 2.0 - 15.0, y + 11.0, 30.0, OR);
                        t.centre_bloc(titre, r(bx + 4.0, y + 46.0, lb - 8.0, ht + 4.0), 13.0, Graisse::Gras, TEXTE);
                        t.centre_bloc(texte, r(bx + 4.0, y + 48.0 + ht, lb - 8.0, 36.0), 12.0, Graisse::Normal, CLAIR);
                        if i > 0 {
                            t.fleche(bx - 24.0, bx - 6.0, y + hb / 2.0, TURQUOISE);
                        }
                    }
                    y += hb + 8.0;
                }
                Bloc::Ligne(nom, texte) => {
                    let (l1, l2) = (128.0, l - 140.0);
                    let h = t.hauteur(texte, l2, 13.5).max(t.hauteur(nom, l1, 14.5));
                    t.plein(r(x, y, l, 1.0), TRAIT);
                    t.gras_bloc(nom, r(x, y + 9.0, l1, h + 6.0), 13.5, TEXTE);
                    t.bloc(texte, r(x + 140.0, y + 9.0, l2, h + 4.0), 13.5, CLAIR);
                    y += h + 18.0;
                }
                Bloc::Barre => {
                    let z = r(x, y, l, 50.0);
                    t.arrondi(z, 10.0, 0xFFEDF1F8);
                    let mut d: SYSTEMTIME = unsafe { std::mem::zeroed() };
                    unsafe { GetLocalTime(&mut d) };
                    t.droite(&format!("{:02}:{:02}", d.wHour, d.wMinute), r(x + l - 110.0, y + 7.0, 96.0, 18.0), 12.5, Graisse::Normal, NUIT);
                    t.droite(&format!("{:02}/{:02}/{}", d.wDay, d.wMonth, d.wYear), r(x + l - 110.0, y + 25.0, 96.0, 18.0), 12.5, Graisse::Normal, NUIT);
                    let p = r(x + l - 136.0, y + 7.0, 36.0, 36.0);
                    t.arrondi(p, 6.0, 0xFFC5D3EC);
                    t.contour(p, 6.0, 0xFFE4572E, 2.0);
                    t.icone(2, p.x + 7.0, p.y + 7.0, 22.0);
                    let fx = p.x - 24.0;
                    t.trait_(fx - 5.0, y + 27.0, fx, y + 22.0, NUIT, 1.6);
                    t.trait_(fx, y + 22.0, fx + 5.0, y + 27.0, NUIT, 1.6);
                    y += 58.0;
                }
                Bloc::Echelle => {
                    let seuil = if self.cfg.seuil_s == 0 { None } else { Some(SEUILS.iter().find(|s| s.0 == self.cfg.seuil_s).map_or(format!("{} s", self.cfg.seuil_s), |s| s.1.replace(" minutes", " min").replace(" minute", " min"))) };
                    let mut v = vec![(0xFF6FCBA0, "Moins de 0,05 s".to_string(), "Rien à faire"), (OR, "Jusqu’à 1 s".into(), "Correction en douceur"), (0xFF4F9BFF, "Plus de 1 s".into(), "Réglage d’un coup")];
                    if let Some(s) = seuil {
                        v.push((0xFFE4572E, format!("Plus de {s}"), "Votre accord d’abord"));
                    }
                    let lb = (l - 6.0 * (v.len() - 1) as f32) / v.len() as f32;
                    for (i, (c, a, b)) in v.iter().enumerate() {
                        let bx = x + i as f32 * (lb + 6.0);
                        t.arrondi(r(bx, y, lb, 8.0), 4.0, *c);
                        t.gras_bloc(a, r(bx, y + 13.0, lb, 20.0), 13.0, TEXTE);
                        t.bloc(b, r(bx, y + 32.0, lb, 36.0), 12.5, CLAIR);
                    }
                    y += 74.0;
                }
            }
        }
        #[cfg(feature = "essai")]
        let _ = ecrire_texte(CLE, &format!("EssaiAide{}", self.sujet), &format!("{y:.0}"));
        let _ = y;
    }

    // -------------------------------------------------------- bulle et alerte

    fn peindre_bulle(&mut self, t: &Toile) {
        self.bulle.zones.clear();
        let (l, h) = if self.bulle_alerte { ALERTE } else { BULLE };
        t.plein(r(0.0, 0.0, l, h), NUIT);
        t.contour(r(0.5, 0.5, l - 1.0, h - 1.0), 1.0, BORD, 1.0);
        if self.bulle_alerte {
            t.icone(4, 20.0, 20.0, 28.0);
            t.texte("Écart important détecté", r(60.0, 18.0, l - 76.0, 32.0), 16.0, Graisse::Gras, TEXTE);
            let ms = self.etat.ecart_ms.unwrap_or(0);
            let v = texte_ecart(ms);
            let v = v.trim_start_matches(['+', '−']);
            let m = format!("Ce PC {} de {} par rapport à la référence ({}). Corriger l’heure maintenant ?", if ms < 0 { "retarde" } else { "avance" }, v, self.source_courte());
            t.bloc(&m, r(20.0, 62.0, l - 40.0, 60.0), 14.0, TEXTE);
            self.bouton(t, true, r(20.0, h - 62.0, 154.0, 44.0), "Corriger", Act::Corriger, Some(OR));
            self.bouton(t, true, r(186.0, h - 62.0, 154.0, 44.0), "Plus tard", Act::PlusTard, None);
            return;
        }
        t.icone(self.numero_icone(), 18.0, 21.0, 46.0);
        t.texte(self.titre(), r(78.0, 20.0, l - 90.0, 26.0), 16.5, Graisse::Gras, TEXTE);
        t.texte(&format!("Écart {}", self.ecart()), r(78.0, 46.0, l - 90.0, 22.0), 14.0, Graisse::Normal, DOUX);
        let src = if self.etat.source.is_empty() { "–".into() } else { self.source_courte() };
        let lignes = [
            ("Source", src),
            ("Dernière", if self.etat.derniere == 0 { "–".into() } else { quand(self.etat.derniere) }),
            ("Prochaine", if !self.service || self.etat.prochaine == 0 { "–".into() } else { quand(self.etat.prochaine) }),
        ];
        for (i, (n, v)) in lignes.iter().enumerate() {
            let y = 82.0 + i as f32 * 24.0;
            t.texte(n, r(20.0, y, 80.0, 24.0), 14.0, Graisse::Normal, DOUX);
            t.texte(v, r(104.0, y, l - 120.0, 24.0), 14.0, Graisse::Normal, TEXTE);
        }
        let z = r(20.0, h - 62.0, l - 40.0, 44.0);
        if !self.service {
            self.bouton(t, true, z, "Ouvrir HorloSync", Act::Ouvrir, None);
        } else if self.en_cours() {
            t.arrondi(z, 8.0, TRAIT);
            t.centre("Interrogation du serveur…", z, 14.5, Graisse::Gras, DOUX);
        } else if self.attend_accord() {
            self.bouton(t, true, z, "Corriger l’heure du PC", Act::Corriger, Some(OR));
        } else {
            self.bouton(t, true, z, "Synchroniser maintenant", Act::Synchro, Some(TURQUOISE));
        }
    }
}

// ------------------------------------------------------------------ actions

pub fn redessiner() {
    if let Some((a, b)) = avec(|a| (a.fen.h, a.bulle.h)) {
        unsafe {
            if a != 0 { InvalidateRect(a, null(), 0); }
            if b != 0 { InvalidateRect(b, null(), 0); }
        }
    }
}

fn proprietaire() -> HWND {
    avec(|a| if a.fen.h != 0 && unsafe { IsWindowVisible(a.fen.h) } != 0 { a.fen.h } else { a.icone }).unwrap_or(0)
}

fn message(texte: &str, genre: u32) -> i32 {
    unsafe { MessageBoxW(proprietaire(), w(texte).as_ptr(), w("HorloSync").as_ptr(), genre | MB_SETFOREGROUND) }
}

/// Relance HorloSync avec l'élévation Windows (UAC). Faux si l'utilisateur refuse.
fn en_administrateur(arguments: &str) -> bool {
    let h = unsafe { ShellExecuteW(proprietaire(), w("runas").as_ptr(), w(&exe()).as_ptr(), w(arguments).as_ptr(), null(), SW_SHOWNORMAL) };
    h > 32
}

fn ordre(code: u32) {
    let fait = match commander(code) {
        Ok(()) => true,
        Err(ERROR_ACCESS_DENIED) => en_administrateur(&format!("--commande {code}")),
        Err(_) => {
            message("Le service HorloSync ne répond pas.\n\nUn administrateur peut le démarrer dans services.msc.", MB_ICONWARNING);
            false
        }
    };
    if fait {
        avec(|a| a.demande_a = tick());
        redessiner();
    }
}

fn placer_saisie() {
    if let Some((h, z, k, voir, c, code)) = avec(|a| (a.saisie, a.zone_saisie(), a.fen.echelle, a.page == Page::Serveurs && a.eleve && !a.code_ouvert && a.choix.is_none(), a.champ_code, a.code_ouvert)) {
        let zc = r(BOITE.x + 34.0, BOITE.y + 88.0, BOITE.l - 68.0, 20.0);
        for (h, z, voir) in [(h, z, voir), (c, zc, code)] {
            if h == 0 {
                continue;
            }
            unsafe {
                if voir {
                    MoveWindow(h, (z.x * k) as i32, (z.y * k) as i32, (z.l * k) as i32, (z.h * k) as i32, 1);
                }
                ShowWindow(h, if voir { SW_SHOW } else { SW_HIDE });
            }
        }
    }
}

/// Après un changement d'écran : place ou cache le champ d'adresse, et rend le clavier à la fenêtre.
fn fermer_saisie() {
    placer_saisie();
    if let Some(h) = avec(|a| a.fen.h) {
        unsafe { SetFocus(h) };
    }
}

fn ouvrir_code(ouvert: bool) {
    let Some((c, f)) = avec(|a| {
        a.code_ouvert = ouvert;
        a.code_erreur.clear();
        a.fen.focus = None;
        (a.champ_code, a.fen.h)
    }) else { return };
    unsafe { SetWindowTextW(c, w("").as_ptr()) };
    placer_saisie();
    unsafe { SetFocus(if ouvert { c } else { f }) };
}

fn masquer() {
    avec(|a| a.demasque = 0);
    *REELS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Vérifie le code ; après 3 erreurs, une minute d'attente.
fn valider_code() {
    let Some((c, f, bloque)) = avec(|a| (a.champ_code, a.fen.h, a.code_bloque)) else { return };
    let refuser = |t: String| {
        avec(|a| a.code_erreur = t);
        unsafe {
            SetWindowTextW(c, w("").as_ptr());
            SetFocus(c);
        }
    };
    if tick() < bloque {
        return refuser(format!("Trop d’essais : réessayez dans {} s.", (bloque - tick()) / 1000 + 1));
    }
    let mut b = [0u16; 128];
    let n = unsafe { GetWindowTextW(c, b.as_mut_ptr(), 128) } as usize;
    let bon = crate::secret::code_valable(&String::from_utf16_lossy(&b[..n]));
    b.fill(0);
    if !bon {
        let trop = avec(|a| {
            a.code_essais += 1;
            if a.code_essais >= 3 {
                a.code_essais = 0;
                a.code_bloque = tick() + 60_000;
                return true;
            }
            false
        });
        return refuser(if trop == Some(true) { "Code incorrect. Nouvel essai possible dans une minute.".into() } else { "Code incorrect.".into() });
    }
    avec(|a| {
        a.code_essais = 0;
        a.demasque = tick() + DEMASQUE_MS;
    });
    ouvrir_code(false);
    let fin = avec(|a| a.demasque).unwrap_or(0);
    std::thread::spawn(move || {
        let m: HashMap<_, _> = lister_controleurs().into_iter().map(|(e, n)| { let ip = ipv4(&n); (e, (n, ip)) }).collect();
        // Remis à l'interface, qui ne l'accepte que si l'affichage est toujours autorisé.
        unsafe { PostMessageW(f, WM_REELS, fin as usize, Box::into_raw(Box::new(m)) as isize) };
    });
}

fn aller(p: Page) {
    avec(|a| {
        a.page = p;
        a.choix = None;
        a.message.clear();
        if p == Page::Journal {
            a.journal = journal::lire();
            a.haut = 0;
        }
        if !a.modifie() {
            a.cfg = Config::lire();
            a.brouillon = a.cfg.clone();
        }
    });
    placer_saisie();
    if let Some(h) = avec(|a| a.fen.h) {
        unsafe { SetFocus(h) };
    }
    redessiner();
}

fn ouvrir(p: Option<Page>) {
    cacher_bulle();
    if avec(|a| a.fen.h).unwrap_or(0) == 0 {
        creer_fenetre();
    }
    if let Some(p) = p.or_else(|| avec(|a| a.page)) {
        rafraichir_etat(true);
        aller(p);
    }
    if let Some(h) = avec(|a| a.fen.h) {
        unsafe {
            ShowWindow(h, if IsIconic(h) != 0 { SW_RESTORE } else { SW_SHOW });
            SetForegroundWindow(h);
        }
    }
}

fn menu_choix(z: R, choix: &[(u32, &str)], actuel: u32) -> Option<u32> {
    let (h, k) = avec(|a| (a.fen.h, a.fen.echelle))?;
    unsafe {
        let m = CreatePopupMenu();
        for (i, (v, nom)) in choix.iter().enumerate() {
            AppendMenuW(m, MF_STRING | if *v == actuel { MF_CHECKED } else { 0 }, i + 1, w(nom).as_ptr());
        }
        let mut p = POINT { x: (z.x * k) as i32, y: ((z.y + z.h) * k) as i32 };
        ClientToScreen(h, &mut p);
        let n = TrackPopupMenu(m, TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN, p.x, p.y, 0, h, null());
        DestroyMenu(m);
        (n > 0).then(|| choix[n as usize - 1].0)
    }
}

/// Police de l'horloge : quelques classiques installés, ou le choix habituel de Windows.
fn choisir_police(z: R) {
    let actuelle = bureau::cfg().police;
    let mut noms: Vec<String> = POLICES.iter().filter(|p| police_existe(p)).map(|p| p.to_string()).collect();
    if !noms.contains(&actuelle) {
        noms.push(actuelle.clone());
    }
    let mut v: Vec<(u32, &str)> = noms.iter().enumerate().map(|(i, n)| (i as u32, n.as_str())).collect();
    v.push((99, "Autre police…"));
    let ici = noms.iter().position(|n| *n == actuelle).unwrap_or(0) as u32;
    match menu_choix(z, &v, ici) {
        Some(99) => unsafe {
            let mut f: LOGFONTW = std::mem::zeroed();
            f.lfHeight = -24;
            f.lfWeight = 400;
            f.lfCharSet = DEFAULT_CHARSET as u8;
            copier(&mut f.lfFaceName, &actuelle);
            let mut c: CHOOSEFONTW = std::mem::zeroed();
            c.lStructSize = std::mem::size_of::<CHOOSEFONTW>() as u32;
            c.hwndOwner = proprietaire();
            c.lpLogFont = &mut f;
            c.Flags = CF_SCREENFONTS | CF_TTONLY | CF_INITTOLOGFONTSTRUCT | CF_NOSTYLESEL | CF_NOSIZESEL | CF_NOSCRIPTSEL | CF_NOVERTFONTS | CF_FORCEFONTEXIST;
            if ChooseFontW(&mut c) != 0 {
                let nom = depuis_pw(f.lfFaceName.as_ptr());
                if !nom.is_empty() {
                    bureau::modifier(|b| b.police = nom);
                }
            }
        },
        Some(i) => {
            let nom = noms[i as usize].clone();
            bureau::modifier(|b| b.police = nom);
        }
        None => {}
    }
}

/// Règle l'opacité d'après la position de la souris sur la glissière.
fn glisser(z: R, l: LPARAM) {
    let k = avec(|a| a.fen.echelle).unwrap_or(1.0);
    let x = (l & 0xFFFF) as i16 as f32 / k;
    let part = ((x - z.x - 8.0) / (z.l - 16.0)).clamp(0.0, 1.0);
    let v = borner_opacite((5.0 + part * 90.0).round() as i32);
    if bureau::cfg().opacite != v {
        bureau::modifier(|b| b.opacite = v);
        redessiner();
    }
}

fn enregistrer() -> bool {
    let Some(c) = avec(|a| a.brouillon.clone()) else { return false };
    let r = c.enregistrer().and_then(|_| c.appliquer_demarrage());
    match r {
        Ok(()) => {
            // Le service relit ses réglages ; s'il était arrêté, on le remet en route.
            let pris = commander(CMD_RECHARGER).is_ok() || demarrer_service(NOM_SERVICE).is_ok();
            avec(|a| {
                a.cfg = c;
                a.message = if pris { "Réglages enregistrés." } else { "Enregistrés, mais le service est arrêté." }.into();
            });
            true
        }
        Err(e) => {
            message(&format!("Les réglages n’ont pas pu être enregistrés (code Windows {e})."), MB_ICONERROR);
            false
        }
    }
}

fn ajouter_serveur() {
    let Some((h, choix)) = avec(|a| (a.saisie, Choix::nouveau(&a.brouillon.serveurs))) else { return };
    let mut b = [0u16; 300];
    let n = unsafe { GetWindowTextW(h, b.as_mut_ptr(), 300) } as usize;
    let s = String::from_utf16_lossy(&b[..n]).trim().to_string();
    if s.is_empty() {
        unsafe { SetFocus(h) };
        return;
    }
    if !ntp::nom_valide(&s) {
        message("Cette adresse n’est pas valable.\n\nExemples : fr.pool.ntp.org ou 10.0.0.1", MB_ICONWARNING);
        return;
    }
    if avec(|a| a.brouillon.serveurs.iter().any(|x| x.eq_ignore_ascii_case(&s))) == Some(true) {
        message("Ce serveur est déjà dans la liste.", MB_ICONINFORMATION);
        return;
    }
    if !choix.cochable(&s, MAX_SERVEURS) {
        message("La liste est limitée à 6 serveurs. Retirez-en un d’abord.", MB_ICONINFORMATION);
        return;
    }
    let google = est_google(&s);
    let retire = avec(|a| ajouter_compatible(&mut a.brouillon.serveurs, &s));
    unsafe { SetWindowTextW(h, w("").as_ptr()) };
    if retire == Some(true) {
        redessiner();
        message(if google { "Les serveurs de Google s’utilisent seuls : les autres ont été retirés de la liste." } else { "Les serveurs de Google s’utilisent seuls : ils ont été retirés de la liste." }, MB_ICONINFORMATION);
    }
}

fn tester() {
    {
        let mut t = TEST_EN_COURS.lock().unwrap_or_else(|e| e.into_inner());
        if *t {
            return;
        }
        *t = true;
    }
    let Some((h, liste)) = avec(|a| (a.fen.h, a.brouillon.serveurs.clone())) else { return };
    *TESTS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    std::thread::spawn(move || {
        // (nom affiché, nom réel) : les contrôleurs restent désignés par leur étiquette.
        let mut cibles = lister_controleurs();
        cibles.extend(liste.into_iter().map(|s| (s.clone(), s)));
        let fils: Vec<_> = cibles
            .into_iter()
            .map(|(e, s)| {
                std::thread::spawn(move || {
                    let m = ntp::mesurer(&s);
                    TESTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(e, m);
                    unsafe { PostMessageW(h, WM_TESTS, 0, 0) };
                })
            })
            .collect();
        for f in fils {
            let _ = f.join();
        }
        *TEST_EN_COURS.lock().unwrap_or_else(|e| e.into_inner()) = false;
        unsafe { PostMessageW(h, WM_TESTS, 0, 0) };
    });
}

fn exporter() {
    let d = heure_locale(unix());
    let mut nom = [0u16; 1024];
    copier(&mut nom, &format!("HorloSync-journal-{}-{:02}-{:02}.csv", d.wYear, d.wMonth, d.wDay));
    let filtre: Vec<u16> = "Fichier CSV\0*.csv\0\0".encode_utf16().collect();
    let ext = w("csv");
    unsafe {
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = proprietaire();
        o.lpstrFilter = filtre.as_ptr();
        o.lpstrFile = nom.as_mut_ptr();
        o.nMaxFile = nom.len() as u32;
        o.lpstrDefExt = ext.as_ptr();
        o.Flags = OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
        if GetSaveFileNameW(&mut o) == 0 {
            return;
        }
    }
    // Lecture puis écriture : le fichier créé garde les droits normaux de l'utilisateur.
    let r = std::fs::read(journal::fichier()).and_then(|b| std::fs::write(unsafe { depuis_pw(nom.as_ptr()) }, b));
    if let Err(e) = r {
        message(&format!("L’export n’a pas abouti.\n\n{e}"), MB_ICONERROR);
    }
}

fn agir(a: Act) {
    match a {
        Act::Aller(p) => aller(p),
        Act::Synchro => ordre(CMD_SYNCHRO),
        Act::Corriger => {
            if avec(|a| a.bulle_alerte) == Some(true) {
                cacher_bulle();
            }
            ordre(CMD_CORRIGER);
        }
        Act::PlusTard => {
            avec(|a| a.muette_jusqua = tick() + 4 * 3_600_000);
            cacher_bulle();
        }
        Act::Ouvrir => ouvrir(Some(Page::Etat)),
        Act::ChoisirMode(m) => { avec(|a| a.brouillon.mode = m); }
        Act::Monter(i) => { avec(|a| if i > 0 && i < a.brouillon.serveurs.len() { a.brouillon.serveurs.swap(i, i - 1) }); }
        Act::Oter(i) => { avec(|a| if i < a.brouillon.serveurs.len() { a.brouillon.serveurs.remove(i); }); }
        Act::Ajouter => ajouter_serveur(),
        Act::OuvrirListe => {
            avec(|a| {
                a.choix = Some(Choix::nouveau(&a.brouillon.serveurs));
                a.fen.focus = None;
            });
            fermer_saisie();
        }
        Act::FermerListe => {
            avec(|a| a.choix = None);
            fermer_saisie();
        }
        Act::PrendreListe => {
            avec(|a| {
                if let Some(c) = a.choix.take().filter(|c| !c.liste.is_empty()) {
                    a.brouillon.serveurs = c.liste;
                }
            });
            fermer_saisie();
        }
        Act::Exemple(i) => { avec(|a| if let Some(c) = a.choix.as_mut() { c.basculer(EXEMPLES[i].0, MAX_SERVEURS) }); }
        Act::Tester => tester(),
        Act::Demasquer => {
            if crate::secret::code_defini() {
                ouvrir_code(true);
            } else {
                message("Cette version a été compilée sans code administrateur : les contrôleurs de domaine restent masqués.", MB_ICONINFORMATION);
            }
        }
        Act::Masquer => masquer(),
        Act::FermerCode => ouvrir_code(false),
        Act::ValiderCode => valider_code(),
        Act::Cocher(q) => {
            avec(|a| {
                let b = &mut a.brouillon;
                let v = match q {
                    Case::Demarrage => &mut b.au_demarrage,
                    Case::Reveil => &mut b.au_reveil,
                    Case::Echecs => &mut b.alerter_echecs,
                    Case::Succes => &mut b.notifier_succes,
                    Case::Windows => &mut b.avec_windows,
                    Case::AntiQuitter => &mut b.anti_quitter,
                };
                *v = !*v;
            });
        }
        Act::MenuIntervalle(z) => {
            let v = avec(|a| a.brouillon.intervalle_min).unwrap_or(0);
            if let Some(n) = menu_choix(z, &INTERVALLES, v) {
                avec(|a| a.brouillon.intervalle_min = n);
            }
        }
        Act::MenuSeuil(z) => {
            let v = avec(|a| a.brouillon.seuil_s).unwrap_or(0);
            if let Some(n) = menu_choix(z, &SEUILS, v) {
                avec(|a| a.brouillon.seuil_s = n);
            }
        }
        Act::MenuDuree(z) => {
            let v = avec(|a| a.brouillon.journal_jours).unwrap_or(0);
            if let Some(n) = menu_choix(z, &DUREES, v) {
                avec(|a| a.brouillon.journal_jours = n);
            }
        }
        Act::Enregistrer => { enregistrer(); }
        Act::Annuler => { avec(|a| a.brouillon = a.cfg.clone()); }
        Act::Elever => {
            if en_administrateur("--reglages") {
                if let Some(h) = avec(|a| a.fen.h) {
                    unsafe { ShowWindow(h, SW_HIDE) };
                }
            }
        }
        Act::Exporter => exporter(),
        Act::BurActif => bureau::modifier(|b| b.actif = !b.actif),
        Act::BurAvantPlan(v) => bureau::modifier(|b| b.avant_plan = v),
        Act::BurVerrou => bureau::modifier(|b| b.verrou = !b.verrou),
        Act::BurPleinEcran => bureau::modifier(|b| b.masquer_plein_ecran = !b.masquer_plein_ecran),
        Act::BurCadre => bureau::modifier(|b| b.cadre = !b.cadre),
        Act::BurPolice(z) => choisir_police(z),
        Act::BurDate(z) => {
            let d = bureau::maintenant();
            let noms: Vec<String> = (0..4).map(|f| if f == 3 { "Sans date".into() } else { texte_date(f, d.wDayOfWeek, d.wDay, d.wMonth, d.wYear) }).collect();
            let v: Vec<(u32, &str)> = noms.iter().enumerate().map(|(i, n)| (i as u32, n.as_str())).collect();
            if let Some(n) = menu_choix(z, &v, bureau::cfg().format_date) {
                bureau::modifier(|b| b.format_date = n);
            }
        }
        Act::BurTaille(z) => {
            if let Some(n) = menu_choix(z, &TAILLES, bureau::cfg().taille) {
                bureau::modifier(|b| b.taille = n);
            }
        }
        Act::BurCouleur(z) => {
            if let Some(n) = menu_choix(z, &COULEURS, bureau::cfg().couleur) {
                bureau::modifier(|b| b.couleur = n);
            }
        }
        Act::BurOpacite(_) => {} // réglée à la souris ou aux flèches
        Act::Sujet(i) => { avec(|a| a.sujet = i); }
    }
    redessiner();
}

// ------------------------------------------------------------------ icône

fn donnees_icone(h: HWND) -> NOTIFYICONDATAW {
    let mut n: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    n.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = h;
    n.uID = 1;
    n
}

fn charger_icone(num: usize, taille: i32) -> HICON {
    unsafe { LoadImageW(instance(), num as *const u16, IMAGE_ICON, taille, taille, LR_DEFAULTCOLOR) }
}

/// Pose ou met à jour l'icône ; réessayé toutes les secondes tant que la barre n'est pas prête.
fn maj_icone(forcer: bool) {
    let Some((h, posee, vue, num, bulle)) = avec(|a| {
        let mut t = format!("HorloSync : {}", a.titre());
        if a.service && a.etat.ecart_ms.is_some() && !a.en_cours() {
            t.push_str(&format!("\nÉcart {}", a.ecart()));
        }
        if a.service && a.etat.prochaine > 0 {
            t.push_str(&format!("\nProchaine vérification : {}", quand(a.etat.prochaine)));
        }
        (a.icone, a.icone_posee, a.icone_vue.clone(), a.numero_icone(), t)
    }) else { return };
    if h == 0 || (posee && !forcer && vue == (num, bulle.clone())) {
        return;
    }
    unsafe {
        let ic = charger_icone(num, GetSystemMetrics(SM_CXSMICON));
        let mut n = donnees_icone(h);
        n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        n.uCallbackMessage = WM_ICONE;
        n.hIcon = ic;
        copier(&mut n.szTip, &bulle);
        let mut ok = false;
        if posee && !forcer {
            ok = Shell_NotifyIconW(NIM_MODIFY, &n) != 0;
        }
        if !ok {
            ok = Shell_NotifyIconW(NIM_ADD, &n) != 0 || Shell_NotifyIconW(NIM_MODIFY, &n) != 0;
        }
        DestroyIcon(ic);
        avec(|a| {
            a.icone_posee = ok;
            a.icone_vue = (num, bulle);
        });
    }
}

fn notifier(titre: &str, texte: &str, genre: u32) {
    let Some(h) = avec(|a| a.icone).filter(|h| *h != 0) else { return };
    let mut n = donnees_icone(h);
    n.uFlags = NIF_INFO;
    n.dwInfoFlags = genre;
    copier(&mut n.szInfoTitle, titre);
    copier(&mut n.szInfo, texte);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &n) };
}

fn rafraichir_etat(forcer: bool) {
    let Some(tours) = avec(|a| {
        a.tours = a.tours.wrapping_add(1);
        a.tours
    }) else { return };
    let numero = lire_dword(CLE_ETAT, "Numero").unwrap_or(0);
    let service = if forcer || tours % 5 == 0 { Some(etat_service(NOM_SERVICE) == Some(SERVICE_RUNNING)) } else { None };
    let neuf = avec(|a| a.etat.numero != numero).unwrap_or(false);
    let etat = if neuf || forcer { Some(Etat::lire()) } else { None };
    avec(|a| {
        if let Some(s) = service {
            a.service = s;
        }
        if let Some(e) = etat {
            if e.numero != a.etat.numero {
                a.demande_a = 0;
            }
            if a.page == Page::Journal && a.fen.h != 0 && e.numero != a.etat.numero {
                a.journal = journal::lire();
            }
            a.etat = e;
        }
        if a.demande_a != 0 && tick() - a.demande_a > 12_000 {
            a.demande_a = 0; // le service ne donne pas suite : on n'attend pas indéfiniment
        }
    });
}

/// Alerte ou notification quand l'état vient de changer.
fn signaler() {
    enum S { Rien, Alerte, Echec(String), Succes(String) }
    let s = avec(|a| {
        if a.role == Lancement::Reglages || a.signale == a.etat.numero || a.etat.statut == Statut::EnCours {
            return S::Rien;
        }
        let premiere = a.signale == u32::MAX;
        a.signale = a.etat.numero;
        let c = Config::lire();
        match a.etat.statut {
            Statut::Attente if tick() >= a.muette_jusqua => S::Alerte,
            Statut::Echec if c.alerter_echecs && a.etat.echecs == 3 && !premiere => S::Echec(a.etat.detail.clone()),
            Statut::Ok if c.notifier_succes && !premiere && a.etat.derniere > 0 => {
                S::Succes(format!("Écart {} avec {}", a.ecart(), a.source_courte()))
            }
            _ => S::Rien,
        }
    });
    match s {
        Some(S::Alerte) => {
            // Sur un serveur, seuls les administrateurs sont sollicités.
            if avec(|a| a.serveur) == Some(false) || peut_administrer() {
                montrer_bulle(true);
            }
        }
        Some(S::Echec(d)) => notifier("L’heure n’est plus vérifiée", &format!("{d} HorloSync continue d’essayer."), NIIF_WARNING),
        Some(S::Succes(d)) => notifier("Le PC est à l’heure", &d, NIIF_INFO),
        _ => {
            // L'écart a été réglé entre-temps : l'alerte n'a plus lieu d'être.
            if avec(|a| a.bulle.h != 0 && a.bulle_alerte && !matches!(a.etat.statut, Statut::Attente | Statut::EnCours)) == Some(true) {
                cacher_bulle();
            }
        }
    }
}

fn menu_icone() {
    let Some(h) = avec(|a| a.icone) else { return };
    let protege = Config::lire().anti_quitter;
    let n = unsafe {
        let m = CreatePopupMenu();
        let dispo = avec(|a| a.service && !a.en_cours()).unwrap_or(false);
        AppendMenuW(m, MF_STRING | if dispo { 0 } else { MF_GRAYED }, 1, w("Synchroniser maintenant").as_ptr());
        AppendMenuW(m, MF_STRING, 2, w("Ouvrir HorloSync").as_ptr());
        AppendMenuW(m, MF_STRING, 3, w("Réglages").as_ptr());
        AppendMenuW(m, MF_STRING, 4, w("Journal").as_ptr());
        AppendMenuW(m, MF_STRING | if bureau::cfg().actif { MF_CHECKED } else { 0 }, 7, w("Horloge du bureau").as_ptr());
        AppendMenuW(m, MF_STRING, 5, w("Aide").as_ptr());
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        if protege {
            AppendMenuW(m, MF_STRING | MF_GRAYED, 9, w("Quitter (protection activée)").as_ptr());
        } else {
            AppendMenuW(m, MF_STRING, 6, w("Quitter l’icône").as_ptr());
        }
        SetMenuDefaultItem(m, 2, 0);
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        SetForegroundWindow(h); // sinon le menu ne se referme pas quand on clique ailleurs
        let n = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, p.x, p.y, 0, h, null());
        PostMessageW(h, WM_NULL, 0, 0);
        DestroyMenu(m);
        n
    };
    match n {
        1 => ordre(if avec(|a| a.attend_accord()) == Some(true) { CMD_CORRIGER } else { CMD_SYNCHRO }),
        2 => ouvrir(Some(Page::Etat)),
        3 => ouvrir(Some(Page::Reglages)),
        4 => ouvrir(Some(Page::Journal)),
        5 => ouvrir(Some(Page::Aide)),
        6 => quitter(),
        7 => agir(Act::BurActif),
        _ => {}
    }
}

/// Ferme l'icône, sauf si la protection anti-Quitter est active.
fn quitter() {
    if Config::lire().anti_quitter {
        return;
    }
    if let Some(h) = avec(|a| a.icone) {
        unsafe { DestroyWindow(h) };
    }
}

// ------------------------------------------------------------------ fenêtres

pub fn dpi_de(h: HWND) -> f32 {
    unsafe {
        // GetDpiForWindow n'existe pas avant Windows 10 : on la cherche à l'exécution.
        let m = GetModuleHandleW(w("user32.dll").as_ptr());
        if let Some(f) = GetProcAddress(m, b"GetDpiForWindow\0".as_ptr()) {
            let f: unsafe extern "system" fn(HWND) -> u32 = std::mem::transmute(f);
            let d = f(h);
            if d >= 72 {
                return d as f32 / 96.0;
            }
        }
        let dc = GetDC(0);
        let d = GetDeviceCaps(dc, LOGPIXELSX as i32);
        ReleaseDC(0, dc);
        (d.max(96)) as f32 / 96.0
    }
}

/// L'écran où se trouve ce point : entier, ou sans la barre des tâches.
pub fn ecran_de(p: POINT, entier: bool) -> RECT {
    unsafe {
        let mut i: MONITORINFO = std::mem::zeroed();
        i.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut i) == 0 {
            return RECT { left: 0, top: 0, right: 1024, bottom: 768 };
        }
        if entier { i.rcMonitor } else { i.rcWork }
    }
}

const STYLE: u32 = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;

/// Taille extérieure, réduite si l'écran est trop petit pour l'échelle demandée.
fn dimensionner(h: HWND, dpi: f32, centrer: bool) {
    unsafe {
        let mut rc: RECT = std::mem::zeroed();
        GetWindowRect(h, &mut rc);
        let zone = ecran_de(POINT { x: (rc.left + rc.right) / 2, y: (rc.top + rc.bottom) / 2 }, false);
        let mut b = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        AdjustWindowRectEx(&mut b, STYLE, 0, 0);
        let (bl, bh) = ((b.right - b.left) as f32 * dpi.max(1.0), (b.bottom - b.top) as f32 * dpi.max(1.0));
        let k = dpi.min(((zone.right - zone.left) as f32 - bl) / L).min(((zone.bottom - zone.top) as f32 - bh) / H).max(0.6);
        let (l, ht) = ((L * k).ceil() as i32, (H * k).ceil() as i32);
        avec(|a| a.fen.echelle = k);
        // Deux passes : la bordure réelle est mesurée, pas supposée.
        for _ in 0..2 {
            let mut e: RECT = std::mem::zeroed();
            let mut c: RECT = std::mem::zeroed();
            GetWindowRect(h, &mut e);
            GetClientRect(h, &mut c);
            let (tl, th) = (e.right - e.left - c.right + l, e.bottom - e.top - c.bottom + ht);
            let (mut x, mut y) = (e.left, e.top);
            if centrer {
                x = zone.left + (zone.right - zone.left - tl) / 2;
                y = zone.top + (zone.bottom - zone.top - th) / 2;
            }
            SetWindowPos(h, 0, x.max(zone.left), y.max(zone.top), tl, th, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
    police_saisie();
    placer_saisie();
}

fn police_saisie() {
    let Some((h, c, k, avant)) = avec(|a| (a.saisie, a.champ_code, a.fen.echelle, a.police_saisie)) else { return };
    if h == 0 {
        return;
    }
    unsafe {
        let p = CreateFontW(-(14.0 * k).round() as i32, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, w("Segoe UI").as_ptr());
        SendMessageW(h, WM_SETFONT, p as usize, 1);
        SendMessageW(c, WM_SETFONT, p as usize, 1);
        avec(|a| a.police_saisie = p);
        if avant != 0 {
            DeleteObject(avant);
        }
    }
}

fn creer_fenetre() {
    let reglages = avec(|a| a.role == Lancement::Reglages).unwrap_or(false);
    unsafe {
        let classe = if reglages { CL_REGLAGES } else { CL_FENETRE };
        let titre = if reglages { "HorloSync - réglages (administrateur)" } else { "HorloSync" };
        let h = CreateWindowExW(0, w(classe).as_ptr(), w(titre).as_ptr(), STYLE, CW_USEDEFAULT, CW_USEDEFAULT, 940, 680, 0, 0, instance(), null());
        if h == 0 {
            return;
        }
        // Barre de titre bleu nuit : Windows 11, à défaut sombre sous Windows 10.
        let sombre = 1i32;
        let fond = 0x0028140Bu32;
        let texte = 0x00FBF6F4u32;
        DwmSetWindowAttribute(h, 20, &sombre as *const _ as *const _, 4);
        DwmSetWindowAttribute(h, 35, &fond as *const _ as *const _, 4);
        DwmSetWindowAttribute(h, 36, &texte as *const _ as *const _, 4);
        let e = CreateWindowExW(0, w("EDIT").as_ptr(), null(), WS_CHILD | ES_AUTOHSCROLL as u32, 0, 0, 10, 10, h, 100, instance(), null());
        SendMessageW(e, 0x00C5, 253, 0); // EM_LIMITTEXT
        SendMessageW(e, 0x1501, 1, w("Adresse, par exemple ntp.obspm.fr").as_ptr() as isize); // EM_SETCUEBANNER
        let c = CreateWindowExW(0, w("EDIT").as_ptr(), null(), WS_CHILD | (ES_AUTOHSCROLL | ES_PASSWORD) as u32, 0, 0, 10, 10, h, 101, instance(), null());
        SendMessageW(c, 0x00C5, 64, 0);
        avec(|a| {
            a.fen.h = h;
            a.champ_code = c;
            a.saisie = e;
        });
        let d = dpi_de(h);
        dimensionner(h, d, true);
        SetTimer(h, TIMER, 500, None);
    }
}

fn montrer_bulle(alerte: bool) {
    cacher_bulle();
    let mut p = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut p);
        if alerte {
            p = POINT { x: GetSystemMetrics(SM_CXSCREEN) - 1, y: GetSystemMetrics(SM_CYSCREEN) - 1 };
        }
        let z = ecran_de(p, false);
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | if alerte { WS_EX_NOACTIVATE } else { 0 }, w(CL_BULLE).as_ptr(), w("HorloSync").as_ptr(), WS_POPUP, z.right - 10, z.bottom - 10, 10, 10, avec(|a| a.icone).unwrap_or(0), 0, instance(), null());
        if h == 0 {
            return;
        }
        let k = dpi_de(h);
        let (l, ht) = if alerte { ALERTE } else { BULLE };
        let (l, ht) = ((l * k).ceil() as i32, (ht * k).ceil() as i32);
        let m = (12.0 * k) as i32;
        let (x, y) = if alerte { (z.right - l - m, z.bottom - ht - m) } else { (p.x - l / 2, p.y - ht - m) };
        let x = x.min(z.right - l - m).max(z.left + m);
        let y = y.min(z.bottom - ht - m).max(z.top + m);
        avec(|a| {
            a.bulle = Fen { h, echelle: k, ..Fen::neuve() };
            a.bulle_alerte = alerte;
        });
        let coins = 2i32; // coins arrondis sous Windows 11, sans effet ailleurs
        DwmSetWindowAttribute(h, 33, &coins as *const _ as *const _, 4);
        SetWindowPos(h, HWND_TOPMOST, x, y, l, ht, SWP_NOACTIVATE);
        ShowWindow(h, if alerte { SW_SHOWNOACTIVATE } else { SW_SHOW });
        SetTimer(h, TIMER, 500, None);
        if !alerte {
            SetForegroundWindow(h);
        }
    }
}

fn cacher_bulle() {
    let h = avec(|a| {
        a.fermee_a = tick();
        std::mem::replace(&mut a.bulle.h, 0)
    })
    .unwrap_or(0);
    if h != 0 {
        unsafe { DestroyWindow(h) };
    }
}

fn peindre(h: HWND, bulle: bool) {
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(h, &mut ps);
        let mut c: RECT = std::mem::zeroed();
        GetClientRect(h, &mut c);
        if c.right > 0 && c.bottom > 0 {
            let mem = CreateCompatibleDC(dc);
            let bmp = CreateCompatibleBitmap(dc, c.right, c.bottom);
            let vieux = SelectObject(mem, bmp);
            let fait = avec(|a| {
                let k = if bulle { a.bulle.echelle } else { a.fen.echelle };
                let Some(t) = Toile::nouvelle(mem, k) else { return false };
                if bulle { a.peindre_bulle(&t) } else { a.peindre(&t) }
                true
            });
            if fait == Some(true) {
                BitBlt(dc, 0, 0, c.right, c.bottom, mem, 0, 0, SRCCOPY);
            }
            SelectObject(mem, vieux);
            DeleteObject(bmp);
            DeleteDC(mem);
        }
        EndPaint(h, &ps);
    }
}

fn f(a: &mut App, bulle: bool) -> &mut Fen {
    if bulle { &mut a.bulle } else { &mut a.fen }
}

fn sous(h_bulle: bool, l: LPARAM) -> Option<Act> {
    let (x, y) = ((l & 0xFFFF) as i16 as f32, ((l >> 16) & 0xFFFF) as i16 as f32);
    avec(|a| {
        let f = f(a, h_bulle);
        let (x, y) = (x / f.echelle, y / f.echelle);
        f.zones.iter().rev().find(|z| z.r.contient(x, y)).map(|z| z.a)
    })
    .flatten()
}

/// Souris, communs à la fenêtre et à la bulle. Vrai si le message est traité.
fn souris(h: HWND, m: u32, l: LPARAM, bulle: bool) -> bool {
    if !bulle {
        match (m, avec(|a| a.glisse).flatten()) {
            (WM_MOUSEMOVE, Some(z)) => {
                glisser(z, l);
                return true;
            }
            (WM_LBUTTONUP, Some(_)) => {
                avec(|a| a.glisse = None);
                unsafe { ReleaseCapture() };
                return true;
            }
            (WM_CAPTURECHANGED, _) => {
                avec(|a| a.glisse = None);
            }
            _ => {}
        }
    }
    match m {
        WM_MOUSEMOVE => {
            let s = sous(bulle, l);
            if avec(|a| { let f = f(a, bulle); let c = f.survol != s; f.survol = s; c }) == Some(true) {
                unsafe { InvalidateRect(h, null(), 0) };
            }
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            unsafe { TrackMouseEvent(&mut t) };
            true
        }
        WM_MOUSELEAVE => {
            avec(|a| f(a, bulle).survol = None);
            unsafe { InvalidateRect(h, null(), 0) };
            true
        }
        WM_LBUTTONDOWN => {
            let s = sous(bulle, l);
            avec(|a| { let f = f(a, bulle); f.clavier = false; f.focus = s; });
            if !bulle {
                unsafe { SetFocus(h) };
                if let Some(Act::BurOpacite(z)) = s {
                    unsafe { SetCapture(h) };
                    avec(|a| a.glisse = Some(z));
                    glisser(z, l);
                }
            }
            true
        }
        WM_LBUTTONUP => {
            // Comme un vrai bouton : il faut appuyer et relâcher au même endroit.
            if let Some(x) = sous(bulle, l) {
                if avec(|a| f(a, bulle).focus) == Some(Some(x)) {
                    agir(x);
                }
            }
            true
        }
        _ => false,
    }
}

fn curseur(bulle: bool) -> bool {
    if avec(|a| f(a, bulle).survol.is_some()) == Some(true) {
        unsafe { SetCursor(LoadCursorW(0, IDC_HAND)) };
        return true;
    }
    false
}

/// Clavier : Tab, Entrée, Espace, Échap, F1, flèches. Vrai si la touche est consommée.
fn clavier(msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN {
        return false;
    }
    let Some((fen, bul, saisie, code)) = avec(|a| (a.fen.h, a.bulle.h, a.saisie, a.champ_code)) else { return false };
    let dans_saisie = msg.hwnd != 0 && (msg.hwnd == saisie || msg.hwnd == code);
    let bulle = bul != 0 && msg.hwnd == bul;
    if !bulle && !dans_saisie && (fen == 0 || msg.hwnd != fen) {
        return false;
    }
    let touche = msg.wParam as u16;
    if !bulle && avec(|a| a.code_ouvert) == Some(true) {
        match touche {
            VK_ESCAPE => agir(Act::FermerCode),
            VK_RETURN if avec(|a| a.fen.clavier && a.fen.focus == Some(Act::FermerCode)) == Some(true) => agir(Act::FermerCode),
            VK_RETURN => agir(Act::ValiderCode),
            VK_TAB => {
                // Champ -> Annuler -> Démasquer -> champ
                let arriere = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
                let cycle = [None, Some(Act::FermerCode), Some(Act::ValiderCode)];
                let n = avec(|a| {
                    let i = cycle.iter().position(|x| *x == a.fen.focus).unwrap_or(0);
                    a.fen.clavier = true;
                    a.fen.focus = cycle[(i + if arriere { 2 } else { 1 }) % 3];
                    a.fen.focus.is_none()
                });
                unsafe { SetFocus(if n == Some(true) { code } else { fen }) };
                redessiner();
            }
            _ => return msg.hwnd != code,
        }
        return true;
    }
    match touche {
        VK_F1 => {
            if bulle { ouvrir(Some(Page::Aide)) } else { aller(Page::Aide) }
            true
        }
        VK_ESCAPE => {
            if bulle { cacher_bulle() } else if avec(|a| a.choix.is_some()) == Some(true) { agir(Act::FermerListe) } else { unsafe { PostMessageW(fen, WM_CLOSE, 0, 0); } }
            true
        }
        VK_TAB => {
            let arriere = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
            avec(|a| {
                let champ = !bulle && a.page == Page::Serveurs && a.eleve;
                let f = f(a, bulle);
                f.clavier = true;
                // La saisie d'adresse se place juste avant le bouton Ajouter.
                let mut ordre: Vec<Option<Act>> = Vec::new();
                for z in &f.zones {
                    if champ && z.a == Act::Ajouter {
                        ordre.push(None);
                    }
                    ordre.push(Some(z.a));
                }
                if ordre.is_empty() {
                    return None;
                }
                let ici = if dans_saisie { ordre.iter().position(|x| x.is_none()) } else { f.focus.and_then(|c| ordre.iter().position(|x| *x == Some(c))) };
                let n = ordre.len();
                let k = match (ici, arriere) { (None, false) => 0, (None, true) => n - 1, (Some(i), false) => (i + 1) % n, (Some(i), true) => (i + n - 1) % n };
                f.focus = ordre[k];
                Some(if ordre[k].is_none() { saisie } else if bulle { bul } else { fen })
            })
            .flatten()
            .map(|h| unsafe { SetFocus(h) });
            redessiner();
            true
        }
        VK_RETURN if dans_saisie => {
            agir(Act::Ajouter);
            true
        }
        VK_RETURN | VK_SPACE if !dans_saisie => {
            if let Some(Some(x)) = avec(|a| { let f = f(a, bulle); f.focus.filter(|c| f.clavier && f.zones.iter().any(|z| z.a == *c)) }) {
                agir(x);
            }
            true
        }
        VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN if !dans_saisie && !bulle && avec(|a| matches!(a.fen.focus, Some(Act::BurOpacite(_)))) == Some(true) => {
            let pas = if touche == VK_LEFT || touche == VK_DOWN { -5 } else { 5 };
            bureau::modifier(|b| b.opacite = borner_opacite(b.opacite as i32 + pas));
            redessiner();
            true
        }
        VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT if !dans_saisie && !bulle => {
            defiler(match touche { VK_UP => -1, VK_DOWN => 1, VK_PRIOR => -10, _ => 10 });
            true
        }
        _ => false,
    }
}

fn defiler(n: i32) {
    if avec(|a| {
        if a.page != Page::Journal {
            return false;
        }
        let max = a.journal.len().saturating_sub(App::lignes_visibles()) as i32;
        a.haut = (a.haut as i32 + n).clamp(0, max) as usize;
        true
    }) == Some(true)
    {
        redessiner();
    }
}

unsafe extern "system" fn proc_fenetre(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    if souris(h, m, l, false) {
        return 0;
    }
    match m {
        WM_PAINT => {
            peindre(h, false);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_SETCURSOR if (l & 0xFFFF) as u32 == HTCLIENT && curseur(false) => return 1,
        WM_TIMER => {
            if avec(|a| a.role == Lancement::Reglages) == Some(true) {
                rafraichir_etat(false);
            }
            if avec(|a| a.demasque != 0 && tick() >= a.demasque) == Some(true) {
                masquer();
            }
            if IsWindowVisible(h) != 0 && IsIconic(h) == 0 {
                InvalidateRect(h, null(), 0);
            }
            return 0;
        }
        WM_TESTS => {
            InvalidateRect(h, null(), 0);
            return 0;
        }
        WM_REELS => {
            // Seul notre propre fil envoie ce message ; le jeton doit correspondre.
            if wp != 0 && avec(|a| a.demasque as usize == wp) == Some(true) && l != 0 {
                let m = Box::from_raw(l as *mut HashMap<String, (String, String)>);
                *REELS.lock().unwrap_or_else(|e| e.into_inner()) = Some(*m);
                InvalidateRect(h, null(), 0);
            }
            return 0;
        }
        WM_MOUSEWHEEL => {
            defiler(-(((wp >> 16) & 0xFFFF) as i16 as i32) / 40);
            return 0;
        }
        WM_CTLCOLOREDIT => {
            SetTextColor(wp as HDC, 0x00FBF6F4);
            SetBkColor(wp as HDC, 0x004A2616);
            SetDCBrushColor(wp as HDC, 0x004A2616);
            return GetStockObject(DC_BRUSH) as LRESULT;
        }
        WM_DPICHANGED => {
            let p = &*(l as *const RECT);
            SetWindowPos(h, 0, p.left, p.top, p.right - p.left, p.bottom - p.top, SWP_NOZORDER | SWP_NOACTIVATE);
            dimensionner(h, (wp & 0xFFFF) as f32 / 96.0, false);
            InvalidateRect(h, null(), 0);
            return 0;
        }
        WM_CLOSE => {
            if avec(|a| a.modifie()) == Some(true) {
                match message("Enregistrer les réglages modifiés ?", MB_YESNOCANCEL | MB_ICONQUESTION) {
                    IDYES => {
                        if !enregistrer() {
                            return 0;
                        }
                    }
                    IDNO => { avec(|a| a.brouillon = a.cfg.clone()); }
                    _ => return 0,
                }
            }
            if avec(|a| a.role == Lancement::Reglages) == Some(true) {
                DestroyWindow(h);
            } else {
                masquer();
                if avec(|a| a.code_ouvert) == Some(true) {
                    ouvrir_code(false);
                }
                ShowWindow(h, SW_HIDE); // l'icône reste active
            }
            return 0;
        }
        WM_OUVRIR => {
            ouvrir(None);
            return 0;
        }
        WM_DESTROY => {
            avec(|a| { a.fen.h = 0; a.saisie = 0; a.champ_code = 0; });
            if avec(|a| a.role == Lancement::Reglages) == Some(true) {
                PostQuitMessage(0);
            }
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(h, m, wp, l)
}

unsafe extern "system" fn proc_bulle(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    if souris(h, m, l, true) {
        return 0;
    }
    match m {
        WM_PAINT => {
            peindre(h, true);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_MOUSEACTIVATE if avec(|a| a.bulle_alerte) == Some(true) => return MA_NOACTIVATE as LRESULT,
        WM_SETCURSOR if (l & 0xFFFF) as u32 == HTCLIENT && curseur(true) => return 1,
        WM_TIMER => {
            InvalidateRect(h, null(), 0);
            return 0;
        }
        WM_ACTIVATE if wp & 0xFFFF == 0 => {
            // On a cliqué ailleurs : la bulle se ferme, l'alerte attend une réponse.
            if avec(|a| a.bulle.h == h && !a.bulle_alerte) == Some(true) {
                cacher_bulle();
            }
            return 0;
        }
        WM_CLOSE => {
            cacher_bulle();
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(h, m, wp, l)
}

unsafe extern "system" fn proc_icone(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_ICONE => {
            match l as u32 {
                WM_LBUTTONUP => {
                    let recente = avec(|a| tick() - a.fermee_a < 400).unwrap_or(true);
                    if !recente {
                        rafraichir_etat(true);
                        montrer_bulle(false);
                    }
                }
                WM_LBUTTONDBLCLK => ouvrir(Some(Page::Etat)),
                WM_RBUTTONUP => menu_icone(),
                BALLON_CLIC => ouvrir(Some(Page::Etat)),
                _ => {}
            }
            return 0;
        }
        WM_TIMER => {
            rafraichir_etat(false);
            maj_icone(false);
            signaler();
            return 0;
        }
        WM_OUVRIR => {
            ouvrir(None);
            return 0;
        }
        WM_TIMECHANGE => {
            redessiner();
            return 0;
        }
        WM_CLOSE => {
            quitter(); // sans effet si la protection est active
            return 0;
        }
        WM_DESTROY => {
            Shell_NotifyIconW(NIM_DELETE, &donnees_icone(h));
            PostQuitMessage(0);
            return 0;
        }
        _ => {
            // L'Explorateur a redémarré : l'icône est à reposer.
            if m != 0 && avec(|a| a.msg_barre == m) == Some(true) {
                maj_icone(true);
                return 0;
            }
        }
    }
    DefWindowProcW(h, m, wp, l)
}

fn classe(nom: &str, p: WNDPROC, ombre: bool) {
    unsafe {
        let n = w(nom);
        let c = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: if ombre { CS_DROPSHADOW } else { 0 },
            lpfnWndProc: p,
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance(),
            hIcon: charger_icone(1, GetSystemMetrics(SM_CXICON)),
            hCursor: LoadCursorW(0, IDC_ARROW),
            hbrBackground: 0,
            lpszMenuName: null(),
            lpszClassName: n.as_ptr(),
            hIconSm: charger_icone(2, GetSystemMetrics(SM_CXSMICON)),
        };
        RegisterClassExW(&c);
    }
}

pub fn executer(role: Lancement) -> i32 {
    let reglages = role == Lancement::Reglages;
    unsafe {
        // Une seule icône, et une seule fenêtre de réglages, par session.
        let _verrou = CreateMutexW(null(), 1, w(if reglages { "Local\\HorloSync.Reglages" } else { "Local\\HorloSync.Icone" }).as_ptr());
        let e = GetLastError();
        if e == ERROR_ALREADY_EXISTS || e == ERROR_ACCESS_DENIED {
            if role != Lancement::Icone {
                let cible = if reglages { CL_REGLAGES } else { CL_ICONE };
                for _ in 0..20 {
                    let h = FindWindowW(w(cible).as_ptr(), null());
                    if h != 0 {
                        let mut pid = 0;
                        GetWindowThreadProcessId(h, &mut pid);
                        AllowSetForegroundWindow(pid);
                        PostMessageW(h, WM_OUVRIR, 0, 0);
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            }
            return 0;
        }
        if !reglages {
            // Gardé jusqu'à la fin du programme : le service sait ainsi que l'icône est là.
            let mut session = 0;
            ProcessIdToSessionId(GetCurrentProcessId(), &mut session);
            CreateMutexW(null(), 0, w(&verrou_icone(session)).as_ptr());
        }
        if !demarrer() {
            message("L’affichage graphique (GDI+) n’a pas pu démarrer.", MB_ICONERROR);
            return 1;
        }
        let cfg = Config::lire();
        let app = App {
            role,
            icone: 0,
            fen: Fen::neuve(),
            bulle: Fen::neuve(),
            bulle_alerte: false,
            saisie: 0,
            champ_code: 0,
            code_ouvert: false,
            code_erreur: String::new(),
            code_essais: 0,
            code_bloque: 0,
            demasque: 0,
            police_saisie: 0,
            page: if reglages { Page::Reglages } else { Page::Etat },
            sujet: 0,
            glisse: None,
            choix: None,
            etat: Etat::lire(),
            service: etat_service(NOM_SERVICE) == Some(SERVICE_RUNNING),
            eleve: est_eleve(),
            serveur: est_serveur(),
            brouillon: cfg.clone(),
            cfg,
            message: String::new(),
            journal: Vec::new(),
            haut: 0,
            icone_posee: false,
            icone_vue: (0, String::new()),
            fermee_a: 0,
            muette_jusqua: 0,
            signale: u32::MAX,
            demande_a: 0,
            tours: 0,
            msg_barre: RegisterWindowMessageW(w("TaskbarCreated").as_ptr()),
        };
        APP.with(|a| *a.borrow_mut() = Some(app));
        classe(CL_FENETRE, Some(proc_fenetre), false);
        classe(CL_REGLAGES, Some(proc_fenetre), false);
        classe(CL_BULLE, Some(proc_bulle), true);
        classe(CL_ICONE, Some(proc_icone), false);
        classe(bureau::CLASSE, Some(bureau::procedure), false);
        if !reglages {
            let h = CreateWindowExW(0, w(CL_ICONE).as_ptr(), w("HorloSync").as_ptr(), WS_POPUP, 0, 0, 0, 0, 0, 0, instance(), null());
            if h == 0 {
                return 1;
            }
            avec(|a| a.icone = h);
            // Si l'icône tourne en administrateur, elle doit tout de même entendre
            // l'Explorateur et un second lancement ordinaire.
            ChangeWindowMessageFilterEx(h, avec(|a| a.msg_barre).unwrap_or(0), MSGFLT_ALLOW, null_mut());
            ChangeWindowMessageFilterEx(h, WM_OUVRIR, MSGFLT_ALLOW, null_mut());
            SetTimer(h, TIMER, 1000, None);
            maj_icone(true);
            bureau::appliquer();
        }
        if role != Lancement::Icone {
            ouvrir(None);
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            if clavier(&msg) {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    0
}
