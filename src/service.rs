//! Service Windows : c'est lui qui mesure et règle l'heure (les utilisateurs
//! standard n'en ont pas le droit), et qui relance l'icône si on la ferme de force.
use crate::config::*;
use crate::journal::{self, Ligne, Niveau};
use crate::moteur::*;
use crate::ntp;
use crate::win::*;
use std::ptr::{null, null_mut};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Authorization::*;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Environment::*;
use windows_sys::Win32::System::RemoteDesktop::*;
use windows_sys::Win32::System::Services::*;
use windows_sys::Win32::System::SystemInformation::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::PBT_APMRESUMEAUTOMATIC;

/// Rythme des mesures pendant une correction progressive par Windows.
const SUIVI_MS: u64 = 30_000;
/// Écart encore admis juste après un réglage direct de l'heure.
const RESTE_MAX_MS: i64 = 200;

const ARRET: u32 = 1;
const SYNCHRO: u32 = 2;
const RECHARGER: u32 = 4;
const CORRIGER: u32 = 8;
const REVEIL: u32 = 16;

static SIGNAUX: Mutex<u32> = Mutex::new(0);
static REVEILLE: Condvar = Condvar::new();
/// Levé dès la demande d'arrêt : plus aucune relance ensuite.
static ARRETER: AtomicBool = AtomicBool::new(false);
static POIGNEE: AtomicIsize = AtomicIsize::new(0);

fn signaler(s: u32) {
    *SIGNAUX.lock().unwrap_or_else(|e| e.into_inner()) |= s;
    REVEILLE.notify_all();
}

fn attendre(ms: u64) -> u32 {
    let g = SIGNAUX.lock().unwrap_or_else(|e| e.into_inner());
    let (mut g, _) = REVEILLE.wait_timeout_while(g, Duration::from_millis(ms), |s| *s == 0).unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut *g)
}

fn arret_demande() -> bool {
    *SIGNAUX.lock().unwrap_or_else(|e| e.into_inner()) & ARRET != 0
}

fn annoncer(etat: u32) {
    let st = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: etat,
        dwControlsAccepted: if etat == SERVICE_RUNNING { SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN | SERVICE_ACCEPT_POWEREVENT } else { 0 },
        dwWin32ExitCode: 0,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: 0,
        dwWaitHint: if etat == SERVICE_RUNNING || etat == SERVICE_STOPPED { 0 } else { 45_000 },
    };
    unsafe { SetServiceStatus(POIGNEE.load(Ordering::SeqCst), &st); }
}

unsafe extern "system" fn sur_ordre(code: u32, genre: u32, _: *mut core::ffi::c_void, _: *mut core::ffi::c_void) -> u32 {
    match code {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            ARRETER.store(true, Ordering::SeqCst);
            annoncer(SERVICE_STOP_PENDING);
            signaler(ARRET);
        }
        SERVICE_CONTROL_POWEREVENT => {
            if genre == PBT_APMRESUMEAUTOMATIC {
                signaler(REVEIL);
            }
        }
        CMD_SYNCHRO => signaler(SYNCHRO),
        CMD_RECHARGER => signaler(RECHARGER),
        CMD_CORRIGER => signaler(CORRIGER),
        SERVICE_CONTROL_INTERROGATE => {}
        _ => return ERROR_CALL_NOT_IMPLEMENTED,
    }
    0
}

unsafe extern "system" fn principal(_: u32, _: *mut *mut u16) {
    let h = RegisterServiceCtrlHandlerExW(w(NOM_SERVICE).as_ptr(), Some(sur_ordre), null());
    if h == 0 {
        return;
    }
    POIGNEE.store(h, Ordering::SeqCst);
    annoncer(SERVICE_START_PENDING);
    activer_privilege("SeSystemtimePrivilege");
    annoncer(SERVICE_RUNNING);
    let garde = std::thread::spawn(garder_icones);
    Moteur::nouveau().boucle();
    ARRETER.store(true, Ordering::SeqCst);
    let _ = garde.join();
    annoncer(SERVICE_STOPPED);
}

/// Point d'entrée quand Windows lance « HorloSync.exe --service ».
pub fn executer() -> i32 {
    let nom = w(NOM_SERVICE);
    let table = [
        SERVICE_TABLE_ENTRYW { lpServiceName: nom.as_ptr() as *mut u16, lpServiceProc: Some(principal) },
        SERVICE_TABLE_ENTRYW { lpServiceName: null_mut(), lpServiceProc: None },
    ];
    if unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } == 0 { 1 } else { 0 }
}

/// Réglage d'origine de la cadence de l'horloge, à remettre après une correction douce.
struct Douceur {
    fin: u64,
    ajustement: u32,
    desactive: i32,
}

struct Moteur {
    cfg: Config,
    etat: Etat,
    prochaine: u64,
    derniere: u64,
    douceur: Option<Douceur>,
    /// Synchros de suite où Windows n'a pas résorbé un gros écart.
    obstine: u32,
    purge: u64,
    /// Vrais noms, gardés en mémoire seulement : le Registre et le journal, lisibles
    /// par tous, ne reçoivent que « primaire » ou « secondaire ».
    dc: Vec<String>,
    pdc: String,
    journal_masque: bool,
    /// Serveur à remesurer pendant que Windows corrige, et prochain contrôle.
    suivi: Option<(String, u64)>,
}

impl Moteur {
    fn nouveau() -> Moteur {
        let cfg = Config::lire();
        let mut etat = Etat::vide();
        etat.numero = Etat::lire().numero; // la suite des numéros ne repart pas de zéro
        let delai = if cfg.au_demarrage { 8_000 } else { cfg.intervalle_min as u64 * 60_000 };
        etat.prochaine = unix() + delai as i64 / 1000;
        etat.publier();
        Moteur { cfg, etat, prochaine: tick() + delai, derniere: 0, douceur: None, obstine: 0, purge: 0, dc: Vec::new(), pdc: String::new(), journal_masque: false, suivi: None }
    }

    fn boucle(&mut self) {
        journal::mettre_a_niveau();
        let mut demande = false;
        loop {
            let s = attendre(if demande { 300 } else { 2_000 });
            demande |= s & SYNCHRO != 0;
            if s & ARRET != 0 {
                break;
            }
            let t = tick();
            if s & RECHARGER != 0 {
                let avant = self.cfg.intervalle_min;
                let jours = self.cfg.journal_jours;
                self.cfg = Config::lire();
                if self.cfg.journal_jours != jours {
                    self.purge = 0; // au plus tard à la prochaine synchronisation réussie
                    if self.etat.statut == Statut::Ok {
                        journal::purger(self.cfg.journal_jours);
                    }
                }
                if self.cfg.intervalle_min != avant {
                    self.programmer(self.cfg.intervalle_min);
                    self.etat.publier();
                }
            }
            if s & REVEIL != 0 && self.cfg.au_reveil {
                self.prochaine = self.prochaine.min(t + 10_000); // le temps que le réseau revienne
            }
            if self.douceur.as_ref().map_or(false, |d| t >= d.fin) {
                self.finir_douceur();
                self.etat.statut = Statut::Ok;
                self.etat.detail = "Correction en douceur terminée".into();
                self.etat.ecart_ms = Some(0);
                self.prochaine = self.prochaine.min(t + 5_000); // contrôle du résultat
                self.etat.publier();
            }
            if s & CORRIGER != 0 {
                demande = false;
                self.synchroniser(true);
            } else if (demande && t.saturating_sub(self.derniere) > 3_000) || t >= self.prochaine {
                // Au plus une interrogation toutes les 3 s, même si on clique sans arrêt.
                demande = false;
                self.synchroniser(false);
            }
            if self.suivi.as_ref().map_or(false, |s| tick() >= s.1) {
                self.suivre();
            }
            if arret_demande() {
                break;
            }
        }
        self.finir_douceur();
    }

    fn programmer(&mut self, minutes: u32) {
        self.prochaine = tick() + minutes as u64 * 60_000;
        self.etat.prochaine = unix() + minutes as i64 * 60;
    }

    /// Nom à montrer et à enregistrer : jamais le vrai nom d'un contrôleur.
    fn public(&self, s: &str, via_domaine: bool) -> String {
        if via_domaine { etiquette(s, &self.dc, &self.pdc) } else { s.to_string() }
    }

    /// Pendant que Windows corrige, remesure toutes les 30 s et tient l'affichage à jour.
    fn suivre(&mut self) {
        let Some((source, _)) = self.suivi.clone() else { return };
        self.suivi = Some((source.clone(), tick() + SUIVI_MS));
        let Ok(m) = ntp::mesurer(&source) else { return };
        self.etat.ecart_ms = Some(m.ecart_ms);
        self.etat.derniere = unix();
        if m.ecart_ms.abs() < TOLERANCE_MS {
            self.suivi = None;
            self.obstine = 0;
            self.etat.statut = Statut::Ok;
            self.etat.detail = "À l’heure, corrigée par Windows".into();
            let s = self.etat.source.clone();
            self.noter(&s, Some(m.ecart_ms), Niveau::Ok, "À l’heure, corrigée par Windows");
            self.programmer(self.cfg.intervalle_min);
        } else {
            self.etat.detail = texte_progressif(m.ecart_ms);
        }
        self.etat.publier();
    }

    fn noter(&self, source: &str, ecart_ms: Option<i64>, niveau: Niveau, resultat: &str) {
        journal::ajouter(&Ligne::neuve(unix(), source, ecart_ms, niveau, resultat));
    }

    fn synchroniser(&mut self, accord: bool) {
        self.finir_douceur();
        self.suivi = None;
        self.etat.statut = Statut::EnCours;
        self.etat.detail.clear();
        self.etat.publier();

        let (role, domaine) = role();
        let via_domaine = source_domaine(self.cfg.mode, role);
        let trouves = controleurs(&domaine);
        if !trouves.is_empty() || domaine.is_empty() {
            self.dc = trouves; // sinon on garde les derniers connus
        }
        let pdc = primaire(&domaine);
        if !pdc.is_empty() || domaine.is_empty() {
            self.pdc = pdc;
        }
        let mut noms: Vec<String> = self.dc.iter().map(|s| self.public(s, true)).collect();
        noms.sort();
        self.etat.controleurs = noms;
        if !self.journal_masque && !domaine.is_empty() {
            self.journal_masque = true;
            let fin = format!(".{}", domaine.to_lowercase());
            let connu = |s: &str| self.dc.iter().chain(std::iter::once(&self.pdc)).any(|d| d.eq_ignore_ascii_case(s));
            journal::renommer(|s| (connu(s) || (s.to_lowercase().ends_with(&fin) && !self.cfg.serveurs.iter().any(|x| x == s))).then(|| self.public(s, true)));
        }
        let candidats = if via_domaine { self.dc.clone() } else { self.cfg.serveurs.clone() };

        let mut mesure = None;
        for s in &candidats {
            if arret_demande() {
                return;
            }
            match ntp::mesurer(s) {
                Ok(m) => {
                    mesure = Some((s.clone(), m));
                    break;
                }
                Err(e) => self.noter(&self.public(s, via_domaine), None, Niveau::Echec, &format!("Échec : {e}")),
            }
        }
        self.derniere = tick();
        self.etat.derniere = unix();
        self.etat.via_domaine = via_domaine;

        let Some((source, m)) = mesure else {
            self.etat.echecs += 1;
            self.etat.statut = Statut::Echec;
            self.etat.ecart_ms = None;
            self.etat.source = String::new();
            self.etat.detail = match (candidats.is_empty(), via_domaine) {
                (true, true) if domaine.is_empty() => "Ce PC n’est pas dans un domaine : choisissez une autre source.",
                (true, true) => "Aucun autre contrôleur de domaine n’a été trouvé.",
                (true, false) => "Aucun serveur Internet n’est configuré.",
                (false, true) => "Aucun contrôleur de domaine n’a répondu.",
                (false, false) => "Aucun serveur Internet n’a répondu (port UDP 123).",
            }
            .into();
            if candidats.is_empty() {
                let d = self.etat.detail.clone();
                self.noter("", None, Niveau::Echec, &d);
            }
            self.programmer(attente_apres_echec(self.etat.echecs, self.cfg.intervalle_min));
            self.etat.publier();
            return;
        };

        self.etat.echecs = 0;
        self.etat.source = self.public(&source, via_domaine);
        self.etat.ecart_ms = Some(m.ecart_ms);
        let mut attente = self.cfg.intervalle_min;
        let e = m.ecart_ms;
        let action = decider(e, self.cfg.seuil_s, accord, role, via_domaine);
        if action != Action::ParWindows {
            self.obstine = 0;
        }
        let (statut, niveau, texte) = match action {
            Action::Rien => (Statut::Ok, Niveau::Ok, "À l’heure".to_string()),
            Action::DemanderAccord => {
                attente = attente.min(30);
                (Statut::Attente, Niveau::Echec, "Écart important : accord demandé".to_string())
            }
            Action::ParWindows => self.par_windows(&source, e, role, via_domaine, &mut attente),
            Action::Douceur => {
                if self.commencer_douceur(e) {
                    (Statut::Douceur, Niveau::Correction, "Corrigée en douceur".to_string())
                } else {
                    self.sauter(&source, e, &mut attente)
                }
            }
            Action::Saut => self.sauter(&source, e, &mut attente),
        };
        let affichee = self.etat.source.clone();
        self.noter(&affichee, Some(e), niveau, &texte);
        self.etat.derniere = unix(); // relue : l'heure vient peut-être de changer
        self.etat.statut = statut;
        self.etat.detail = texte;
        if statut == Statut::ParWindows {
            self.etat.detail = texte_progressif(self.etat.ecart_ms.unwrap_or(e));
            self.suivi = Some((source.clone(), tick() + SUIVI_MS));
        }
        self.programmer(attente);
        self.etat.publier();

        // Purge quotidienne, uniquement quand l'heure est sûre.
        if statut == Statut::Ok && (self.purge == 0 || tick() - self.purge > 86_400_000) {
            journal::purger(self.cfg.journal_jours);
            self.purge = tick().max(1);
        }
    }

    /// Règle l'heure d'un coup, puis vérifie auprès du même serveur.
    fn sauter(&mut self, source: &str, ecart_ms: i64, attente: &mut u32) -> (Statut, Niveau, String) {
        if !regler_heure(ecart_ms) {
            let code = unsafe { GetLastError() };
            *attente = (*attente).min(30);
            return (Statut::Echec, Niveau::Echec, format!("Réglage refusé par Windows (code {code})"));
        }
        if let Ok(m) = ntp::mesurer(source) {
            self.etat.ecart_ms = Some(m.ecart_ms);
            if m.ecart_ms.abs() >= RESTE_MAX_MS {
                *attente = (*attente).min(15);
                return (Statut::Echec, Niveau::Echec, "Un autre programme modifie l’heure".into());
            }
        }
        (Statut::Ok, Niveau::Correction, "Corrigée".into())
    }

    /// Demande la correction au service de temps Windows (W32Time).
    fn par_windows(&mut self, source: &str, ecart_ms: i64, role: Role, via_domaine: bool, attente: &mut u32) -> (Statut, Niveau, String) {
        let accepte = (cfg!(feature = "essai") || demarrer_service("W32Time").is_ok()) && w32tm_resync();
        for _ in 0..15 {
            if arret_demande() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let reste = ntp::mesurer(source).map(|m| m.ecart_ms).unwrap_or(ecart_ms);
        self.etat.ecart_ms = Some(reste);
        if reste.abs() < TOLERANCE_MS {
            self.obstine = 0;
            return (Statut::Ok, Niveau::Correction, "Corrigée par Windows".into());
        }
        self.obstine += 1;
        let controleur = matches!(role, Role::Controleur | Role::ControleurPrincipal);
        // Sur un poste membre seulement : si le service Windows est en panne, ou
        // laisse plus d'une seconde d'écart deux fois de suite, on corrige soi-même.
        let insuffisant = !accepte || (self.obstine >= 2 && reste.abs() > DOUCEUR_MAX_MS);
        if insuffisant && !controleur && via_domaine {
            self.obstine = 0;
            return self.sauter(source, reste, attente);
        }
        if accepte && self.obstine >= 2 && reste.abs() <= DOUCEUR_MAX_MS {
            // Windows tolère lui-même ces petits écarts : inutile d'insister.
            self.obstine = 0;
            return (Statut::Ok, Niveau::Ok, "À l’heure (écart toléré par Windows)".into());
        }
        *attente = (*attente).min(10);
        if accepte && controleur && self.obstine >= 3 {
            *attente = self.cfg.intervalle_min.min(30);
            return (Statut::Echec, Niveau::Echec, "Source de temps du contrôleur à revoir (w32tm)".into());
        }
        if accepte {
            (Statut::ParWindows, Niveau::Correction, "Correction en cours par Windows".into())
        } else {
            *attente = (*attente).max(self.cfg.intervalle_min.min(30));
            (Statut::Echec, Niveau::Echec, "Service de temps Windows en panne".into())
        }
    }

    /// Accélère ou ralentit l'horloge de 0,5 % le temps de résorber l'écart.
    fn commencer_douceur(&mut self, ecart_ms: i64) -> bool {
        unsafe {
            let (mut ajustement, mut pas, mut desactive) = (0u32, 0u32, 0i32);
            if GetSystemTimeAdjustment(&mut ajustement, &mut pas, &mut desactive) == 0 || pas < 200 {
                return false;
            }
            let delta = pas / 200;
            let vitesse = if ecart_ms > 0 { pas - delta } else { pas + delta };
            if SetSystemTimeAdjustment(vitesse, 0) == 0 {
                return false;
            }
            let duree = ecart_ms.unsigned_abs() * pas as u64 / delta as u64;
            self.douceur = Some(Douceur { fin: tick() + duree, ajustement, desactive });
            true
        }
    }

    fn finir_douceur(&mut self) {
        if let Some(d) = self.douceur.take() {
            unsafe { SetSystemTimeAdjustment(d.ajustement, d.desactive); }
        }
    }
}

fn texte_progressif(ecart_ms: i64) -> String {
    format!("Windows ajuste l’heure progressivement, reste {}", texte_ecart(ecart_ms).trim_start_matches(['+', '−']))
}

fn regler_heure(ecart_ms: i64) -> bool {
    unsafe {
        let mut ft: FILETIME = std::mem::zeroed();
        GetSystemTimeAsFileTime(&mut ft);
        let v = ((ft.dwHighDateTime as i64) << 32 | ft.dwLowDateTime as i64).saturating_sub(ecart_ms.saturating_mul(10_000));
        if v <= 0 {
            return false;
        }
        let ft = FILETIME { dwLowDateTime: v as u32, dwHighDateTime: (v >> 32) as u32 };
        let mut st: SYSTEMTIME = std::mem::zeroed();
        windows_sys::Win32::System::Time::FileTimeToSystemTime(&ft, &mut st) != 0 && SetSystemTime(&st) != 0
    }
}

fn w32tm_resync() -> bool {
    use std::os::windows::process::CommandExt;
    let p = std::process::Command::new(format!("{}\\w32tm.exe", systeme32()))
        .arg("/resync")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    let Ok(mut p) = p else { return false };
    for _ in 0..150 {
        match p.try_wait() {
            Ok(Some(s)) => return s.success(),
            Ok(None) if !arret_demande() => std::thread::sleep(Duration::from_millis(200)),
            _ => break,
        }
    }
    let _ = p.kill();
    let _ = p.wait();
    false
}

// ------------------------------------------------ relance de l'icône

/// Ce que le gardien sait d'une session.
#[derive(Default)]
struct Suivi {
    /// L'icône y a déjà été vue : son absence est donc une fermeture forcée.
    connue: bool,
    absente_depuis: u64,
    essais: u32,
    prochain: u64,
}

/// Relance l'icône là où elle manque. Tourne à part, pour ne pas dépendre d'une
/// synchronisation en cours.
fn garder_icones() {
    let mut suivis: HashMap<u32, Suivi> = HashMap::new();
    while !ARRETER.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_secs(2));
        if lire_dword(CLE, "ProtectionAntiQuitter") == Some(0) {
            suivis.clear();
            continue;
        }
        let bureaux = sessions_avec_bureau();
        suivis.retain(|s, _| bureaux.contains(s));
        for session in bureaux {
            let v = suivis.entry(session).or_default();
            if icone_presente(session) {
                if v.essais > 0 && v.connue {
                    noter_garde(Niveau::Correction, "Icône relancée");
                }
                *v = Suivi { connue: true, ..Default::default() };
                continue;
            }
            let t = tick();
            if v.absente_depuis == 0 {
                v.absente_depuis = t;
            }
            // Fermée de force : 2 contrôles de suite suffisent, et évitent de la relancer
            // pendant une fermeture de session. À l'ouverture, on laisse Windows la lancer.
            let patience = if v.connue { 1_500 } else { 15_000 };
            if t - v.absente_depuis < patience || t < v.prochain || ARRETER.load(Ordering::SeqCst) {
                continue;
            }
            v.essais += 1;
            v.prochain = t + if v.essais < 4 { 5_000 } else { 60_000 };
            if let Err((etape, code)) = unsafe { lancer_dans(session) } {
                noter_garde(Niveau::Echec, &format!("Icône non relancée : {etape} (code {code})"));
            }
        }
    }
}

fn noter_garde(niveau: Niveau, texte: &str) {
    journal::ajouter(&Ligne::neuve(unix(), "Anti-Quitter", None, niveau, texte));
}

/// L'icône signale sa présence par un verrou à son nom : contrairement au nom du
/// programme, il ne la confond ni avec ce service ni avec la fenêtre des réglages.
fn icone_presente(session: u32) -> bool {
    const SYNCHRONISER: u32 = 0x0010_0000;
    unsafe {
        let h = OpenMutexW(SYNCHRONISER, 0, w(&verrou_icone(session)).as_ptr());
        if h != 0 {
            CloseHandle(h);
            return true;
        }
        GetLastError() == ERROR_ACCESS_DENIED
    }
}

/// Sessions ouvertes et actives où le bureau de Windows est affiché.
fn sessions_avec_bureau() -> Vec<u32> {
    let mut bureaux = Vec::new();
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if h == INVALID_HANDLE_VALUE {
            return bureaux;
        }
        let mut p: PROCESSENTRY32W = std::mem::zeroed();
        p.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(h, &mut p);
        while ok != 0 {
            if depuis_pw(p.szExeFile.as_ptr()).eq_ignore_ascii_case("explorer.exe") {
                let mut s = 0u32;
                if ProcessIdToSessionId(p.th32ProcessID, &mut s) != 0 && s != 0 && !bureaux.contains(&s) {
                    bureaux.push(s);
                }
            }
            ok = Process32NextW(h, &mut p);
        }
        CloseHandle(h);
        let mut p: *mut WTS_SESSION_INFOW = null_mut();
        let mut n = 0u32;
        if WTSEnumerateSessionsW(0, 0, 1, &mut p, &mut n) == 0 {
            return Vec::new();
        }
        let actives: Vec<u32> = std::slice::from_raw_parts(p, n as usize).iter().filter(|s| s.State == WTSActive).map(|s| s.SessionId).collect();
        WTSFreeMemory(p as *mut _);
        bureaux.retain(|s| actives.contains(s));
    }
    bureaux
}

/// Lance l'icône avec les droits de l'utilisateur de la session, jamais ceux du service.
unsafe fn lancer_dans(session: u32) -> Result<(), (&'static str, u32)> {
    let mut jeton: HANDLE = 0;
    if WTSQueryUserToken(session, &mut jeton) == 0 {
        return Err(("session illisible", GetLastError()));
    }
    let mut env = null_mut();
    if CreateEnvironmentBlock(&mut env, jeton, 0) == 0 {
        env = null_mut(); // sans gravité : l'icône n'en dépend pas
    }
    let app = w(&exe());
    let mut cmd = w(&format!("\"{}\" --icone", exe()));
    let bureau = w("winsta0\\default");
    let mut si: STARTUPINFOW = std::mem::zeroed();
    si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    si.lpDesktop = bureau.as_ptr() as *mut u16;
    let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
    let r = if CreateProcessAsUserW(jeton, app.as_ptr(), cmd.as_mut_ptr(), null(), null(), 0, CREATE_UNICODE_ENVIRONMENT, env, null(), &si, &mut pi) != 0 {
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        Ok(())
    } else {
        Err(("lancement refusé", GetLastError()))
    };
    if !env.is_null() {
        DestroyEnvironmentBlock(env);
    }
    CloseHandle(jeton);
    r
}

// ------------------------------------------------ installation

pub fn regler_type_demarrage(auto: bool) -> Result<(), u32> {
    let s = ouvrir_service(NOM_SERVICE, SERVICE_CHANGE_CONFIG)?;
    let t = if auto { SERVICE_AUTO_START } else { SERVICE_DEMAND_START };
    let ok = unsafe { ChangeServiceConfigW(s.0, SERVICE_NO_CHANGE, t, SERVICE_NO_CHANGE, null(), null(), null_mut(), null(), null(), null(), null()) };
    if ok != 0 { Ok(()) } else { Err(unsafe { GetLastError() }) }
}

/// Dossier du journal : écriture réservée au service et aux administrateurs.
fn preparer_dossier(premiere_fois: bool) -> Result<(), u32> {
    let d = journal::dossier();
    if let Ok(m) = std::fs::symlink_metadata(&d) {
        if m.file_type().is_symlink() {
            let _ = std::fs::remove_dir(&d);
        } else if premiere_fois {
            let _ = std::fs::remove_dir_all(&d);
        }
    }
    let _ = std::fs::create_dir_all(&d);
    appliquer_sddl("O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)", |sd, dacl, owner| unsafe {
        let _ = sd;
        let drapeaux = DACL_SECURITY_INFORMATION | OWNER_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
        match SetNamedSecurityInfoW(w(&d.display().to_string()).as_ptr(), SE_FILE_OBJECT, drapeaux, owner, null_mut(), dacl, null()) {
            0 => Ok(()),
            e => Err(e),
        }
    })
}

fn appliquer_sddl(texte: &str, f: impl Fn(PSECURITY_DESCRIPTOR, *const ACL, PSID) -> Result<(), u32>) -> Result<(), u32> {
    unsafe {
        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(w(texte).as_ptr(), 1, &mut sd, null_mut()) == 0 {
            return Err(GetLastError());
        }
        let (mut present, mut defaut) = (0, 0);
        let mut dacl: *mut ACL = null_mut();
        let mut owner: PSID = null_mut();
        GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaut);
        GetSecurityDescriptorOwner(sd, &mut owner, &mut defaut);
        let r = f(sd, dacl, owner);
        LocalFree(sd as _);
        r
    }
}

/// Crée ou met à jour le service, puis le démarre. Appelé par le setup.
pub fn installer() -> Result<(), (String, u32)> {
    let etape = |s: &str| {
        let s = s.to_string();
        move |e: u32| (s, e)
    };
    let premiere = lire_dword(CLE, "Mode").is_none();
    let cfg = Config::lire();
    cfg.enregistrer().map_err(etape("écriture des réglages"))?;
    preparer_dossier(premiere).map_err(etape("préparation du dossier du journal"))?;
    let _ = arreter();
    let cmd = w(&format!("\"{}\" --service", exe()));
    let m = gestionnaire(SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE).map_err(etape("accès aux services"))?;
    let nom = w(NOM_SERVICE);
    let affiche = w("HorloSync - synchronisation de l’heure");
    unsafe {
        let droits = SERVICE_CHANGE_CONFIG | SERVICE_START | 0x0004_0000; // + WRITE_DAC
        let mut h = CreateServiceW(m.0, nom.as_ptr(), affiche.as_ptr(), droits, SERVICE_WIN32_OWN_PROCESS, SERVICE_AUTO_START, SERVICE_ERROR_NORMAL, cmd.as_ptr(), null(), null_mut(), null(), null(), null());
        if h == 0 {
            if GetLastError() != ERROR_SERVICE_EXISTS {
                return Err(etape("création du service")(GetLastError()));
            }
            h = OpenServiceW(m.0, nom.as_ptr(), droits);
            if h == 0 {
                return Err(etape("ouverture du service")(GetLastError()));
            }
            if ChangeServiceConfigW(h, SERVICE_WIN32_OWN_PROCESS, SERVICE_AUTO_START, SERVICE_ERROR_NORMAL, cmd.as_ptr(), null(), null_mut(), null(), null(), null(), affiche.as_ptr()) == 0 {
                let e = GetLastError();
                CloseServiceHandle(h);
                return Err(etape("mise à jour du service")(e));
            }
        }
        let s = Sc(h);
        let desc = w("Compare l’heure du PC à un serveur de référence et la corrige. S.BAILLEUL - Freeware.");
        let d = SERVICE_DESCRIPTIONW { lpDescription: desc.as_ptr() as *mut u16 };
        ChangeServiceConfig2W(s.0, SERVICE_CONFIG_DESCRIPTION, &d as *const _ as *const _);
        // Service arrêté de force (il porte le même nom que l'icône dans le Gestionnaire
        // des tâches) ou planté : Windows le relance après 1 s, 2 s, puis 5 s.
        let mut a = [1_000u32, 2_000, 5_000].map(|d| SC_ACTION { Type: SC_ACTION_RESTART, Delay: d });
        let f = SERVICE_FAILURE_ACTIONSW { dwResetPeriod: 86_400, lpRebootMsg: null_mut(), lpCommand: null_mut(), cActions: 3, lpsaActions: a.as_mut_ptr() };
        ChangeServiceConfig2W(s.0, SERVICE_CONFIG_FAILURE_ACTIONS, &f as *const _ as *const _);
        // Sur un PC, l'utilisateur connecté peut demander une synchro (droit CR) ;
        // sur un serveur, c'est réservé aux administrateurs. Personne d'autre n'arrête le service.
        let iu = if est_serveur() { "CCLCSWLORC" } else { "CCLCSWLOCRRC" };
        let sddl = format!("D:(A;;CCLCSWRPWPDTLOCRRC;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)(A;;{iu};;;IU)(A;;CCLCSWLORC;;;SU)");
        appliquer_sddl(&sddl, |sd, _, _| {
            if SetServiceObjectSecurity(s.0, DACL_SECURITY_INFORMATION, sd) != 0 { Ok(()) } else { Err(GetLastError()) }
        })
        .map_err(etape("droits du service"))?;
    }
    cfg.appliquer_demarrage().map_err(etape("démarrage avec Windows"))?;
    demarrer_service(NOM_SERVICE).map_err(etape("démarrage du service"))
}

pub fn arreter() -> Result<(), u32> {
    match etat_service(NOM_SERVICE) {
        None | Some(SERVICE_STOPPED) => return Ok(()),
        _ => {}
    }
    let s = ouvrir_service(NOM_SERVICE, SERVICE_STOP | SERVICE_QUERY_STATUS)?;
    unsafe {
        let mut st: SERVICE_STATUS = std::mem::zeroed();
        ControlService(s.0, SERVICE_CONTROL_STOP, &mut st);
    }
    attendre_etat(NOM_SERVICE, SERVICE_STOPPED, 45)
}

pub fn desinstaller() -> Result<(), u32> {
    let _ = regler_demarrage(false);
    let r = arreter();
    const DROIT_SUPPRIMER: u32 = 0x0001_0000;
    match ouvrir_service(NOM_SERVICE, DROIT_SUPPRIMER) {
        Ok(s) => unsafe {
            if DeleteService(s.0) == 0 {
                let e = GetLastError();
                if e != ERROR_SERVICE_MARKED_FOR_DELETE {
                    return Err(e);
                }
            }
        },
        Err(ERROR_SERVICE_DOES_NOT_EXIST) => {}
        Err(e) => return Err(e),
    }
    r
}
