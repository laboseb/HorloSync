//! Petites enveloppes autour de l'API Windows.
use crate::moteur::Role;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Networking::ActiveDirectory::*;
use windows_sys::Win32::NetworkManagement::NetManagement::NetApiBufferFree;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Services::*;
use windows_sys::Win32::System::SystemInformation::*;
use windows_sys::Win32::System::Threading::*;

pub const NOM_SERVICE: &str = "HorloSync";
pub const CLE: &str = "SOFTWARE\\HorloSync";
pub const CLE_ETAT: &str = "SOFTWARE\\HorloSync\\Etat";
pub const CLE_RUN: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run";

pub fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub unsafe fn depuis_pw(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
}

pub fn exe() -> String {
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default()
}

pub fn systeme32() -> String {
    let mut b = [0u16; 300];
    let n = unsafe { GetSystemDirectoryW(b.as_mut_ptr(), 300) } as usize;
    if n == 0 || n >= 300 { "C:\\Windows\\System32".into() } else { String::from_utf16_lossy(&b[..n]) }
}

/// Compteur de ms depuis le démarrage : insensible aux changements d'heure.
pub fn tick() -> u64 {
    unsafe { GetTickCount64() }
}

pub fn unix() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Heure locale d'un instant Unix, heure d'été comprise.
pub fn heure_locale(t: i64) -> SYSTEMTIME {
    unsafe {
        let v = (t.clamp(0, 32_000_000_000) + 11_644_473_600) as u64 * 10_000_000;
        let ft = FILETIME { dwLowDateTime: v as u32, dwHighDateTime: (v >> 32) as u32 };
        let mut utc: SYSTEMTIME = std::mem::zeroed();
        let mut loc: SYSTEMTIME = std::mem::zeroed();
        windows_sys::Win32::System::Time::FileTimeToSystemTime(&ft, &mut utc);
        windows_sys::Win32::System::Time::SystemTimeToTzSpecificLocalTime(null(), &utc, &mut loc);
        loc
    }
}

/// L'inverse de `heure_locale`.
pub fn unix_depuis_locale(a: u16, m: u16, j: u16, h: u16, mn: u16, s: u16) -> Option<i64> {
    unsafe {
        let loc = SYSTEMTIME { wYear: a, wMonth: m, wDayOfWeek: 0, wDay: j, wHour: h, wMinute: mn, wSecond: s, wMilliseconds: 0 };
        let mut utc: SYSTEMTIME = std::mem::zeroed();
        let mut ft: FILETIME = std::mem::zeroed();
        if windows_sys::Win32::System::Time::TzSpecificLocalTimeToSystemTime(null(), &loc, &mut utc) == 0
            || windows_sys::Win32::System::Time::SystemTimeToFileTime(&utc, &mut ft) == 0
        {
            return None;
        }
        Some((((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64) / 10_000_000 - 11_644_473_600)
    }
}

// ---------------------------------------------------------------- registre

fn lire_dword_de(racine: HKEY, cle: &str, nom: &str) -> Option<u32> {
    let mut v = 0u32;
    let mut n = 4u32;
    let r = unsafe {
        RegGetValueW(racine, w(cle).as_ptr(), w(nom).as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut v as *mut _ as *mut _, &mut n)
    };
    (r == 0).then_some(v)
}

fn lire_brut(racine: HKEY, cle: &str, nom: &str, genre: u32) -> Option<Vec<u16>> {
    unsafe {
        let (c, v) = (w(cle), w(nom));
        for _ in 0..3 {
            let mut n = 0u32;
            if RegGetValueW(racine, c.as_ptr(), v.as_ptr(), genre, null_mut(), null_mut(), &mut n) != 0 {
                return None;
            }
            n += 64;
            let mut b = vec![0u16; n as usize / 2 + 1];
            let r = RegGetValueW(racine, c.as_ptr(), v.as_ptr(), genre, null_mut(), b.as_mut_ptr() as *mut _, &mut n);
            if r == 0 {
                b.truncate(n as usize / 2);
                return Some(b);
            }
            if r != ERROR_MORE_DATA {
                return None;
            }
        }
        None
    }
}

fn lire_texte_de(racine: HKEY, cle: &str, nom: &str) -> Option<String> {
    let b = lire_brut(racine, cle, nom, RRF_RT_REG_SZ)?;
    let fin = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    Some(String::from_utf16_lossy(&b[..fin]))
}

pub fn lire_liste(cle: &str, nom: &str) -> Option<Vec<String>> {
    let b = lire_brut(HKEY_LOCAL_MACHINE, cle, nom, RRF_RT_REG_MULTI_SZ)?;
    Some(b.split(|c| *c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect())
}

fn ecrire(racine: HKEY, cle: &str, nom: &str, genre: u32, p: *const u8, n: usize) -> Result<(), u32> {
    unsafe {
        let mut h: HKEY = 0;
        let r = RegCreateKeyExW(racine, w(cle).as_ptr(), 0, null(), 0, KEY_SET_VALUE, null(), &mut h, null_mut());
        if r != 0 {
            return Err(r);
        }
        let r = RegSetValueExW(h, w(nom).as_ptr(), 0, genre, p, n as u32);
        RegCloseKey(h);
        if r == 0 { Ok(()) } else { Err(r) }
    }
}

pub fn ecrire_dword(cle: &str, nom: &str, v: u32) -> Result<(), u32> {
    ecrire(HKEY_LOCAL_MACHINE, cle, nom, REG_DWORD, &v as *const _ as *const u8, 4)
}

pub fn ecrire_texte(cle: &str, nom: &str, v: &str) -> Result<(), u32> {
    let b = w(v);
    ecrire(HKEY_LOCAL_MACHINE, cle, nom, REG_SZ, b.as_ptr() as *const u8, b.len() * 2)
}

pub fn ecrire_liste(cle: &str, nom: &str, v: &[String]) -> Result<(), u32> {
    let mut b: Vec<u16> = Vec::new();
    for s in v {
        b.extend(w(s));
    }
    b.push(0);
    if v.is_empty() {
        b.push(0);
    }
    ecrire(HKEY_LOCAL_MACHINE, cle, nom, REG_MULTI_SZ, b.as_ptr() as *const u8, b.len() * 2)
}

pub fn lire_dword(cle: &str, nom: &str) -> Option<u32> {
    lire_dword_de(HKEY_LOCAL_MACHINE, cle, nom)
}

pub fn lire_texte(cle: &str, nom: &str) -> Option<String> {
    lire_texte_de(HKEY_LOCAL_MACHINE, cle, nom)
}

// Réglages personnels : la partie du Registre propre à l'utilisateur.

pub fn lire_dword_perso(cle: &str, nom: &str) -> Option<u32> {
    lire_dword_de(HKEY_CURRENT_USER, cle, nom)
}

pub fn lire_texte_perso(cle: &str, nom: &str) -> Option<String> {
    lire_texte_de(HKEY_CURRENT_USER, cle, nom)
}

pub fn ecrire_dword_perso(cle: &str, nom: &str, v: u32) -> Result<(), u32> {
    ecrire(HKEY_CURRENT_USER, cle, nom, REG_DWORD, &v as *const _ as *const u8, 4)
}

pub fn ecrire_texte_perso(cle: &str, nom: &str, v: &str) -> Result<(), u32> {
    let b = w(v);
    ecrire(HKEY_CURRENT_USER, cle, nom, REG_SZ, b.as_ptr() as *const u8, b.len() * 2)
}

/// Lancement de l'icône à l'ouverture de session, pour tous les utilisateurs.
pub fn regler_demarrage(actif: bool) -> Result<(), u32> {
    if actif {
        return ecrire_texte(CLE_RUN, NOM_SERVICE, &format!("\"{}\" --icone", exe()));
    }
    unsafe {
        let mut h: HKEY = 0;
        let r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, w(CLE_RUN).as_ptr(), 0, KEY_SET_VALUE, &mut h);
        if r != 0 {
            return Err(r);
        }
        let r = RegDeleteValueW(h, w(NOM_SERVICE).as_ptr());
        RegCloseKey(h);
        if r == 0 || r == ERROR_FILE_NOT_FOUND { Ok(()) } else { Err(r) }
    }
}

// ---------------------------------------------------------------- domaine

/// Rôle du poste et nom DNS du domaine.
pub fn role() -> (Role, String) {
    #[cfg(feature = "essai")]
    match lire_dword(CLE, "EssaiRole") {
        Some(1) => return (Role::Membre, "ESSAI.LAN".into()),
        Some(4) => return (Role::Controleur, "ESSAI.LAN".into()),
        Some(5) => return (Role::ControleurPrincipal, "ESSAI.LAN".into()),
        _ => {}
    }
    unsafe {
        let mut p: *mut u8 = null_mut();
        if DsRoleGetPrimaryDomainInformation(null(), DsRolePrimaryDomainInfoBasic, &mut p) != 0 || p.is_null() {
            return (Role::Autonome, String::new());
        }
        let i = &*(p as *const DSROLE_PRIMARY_DOMAIN_INFO_BASIC);
        let mut nom = depuis_pw(i.DomainNameDns);
        if nom.is_empty() {
            nom = depuis_pw(i.DomainNameFlat);
        }
        let r = match i.MachineRole {
            1 | 3 => Role::Membre,
            4 => Role::Controleur,
            5 => Role::ControleurPrincipal,
            _ => Role::Autonome,
        };
        DsRoleFreeMemory(p as *mut _);
        if r == Role::Autonome { (r, String::new()) } else { (r, nom) }
    }
}

pub fn nom_pc() -> String {
    let mut b = [0u16; 300];
    let mut n = 300u32;
    unsafe {
        if GetComputerNameExW(ComputerNameDnsHostname, b.as_mut_ptr(), &mut n) == 0 {
            return String::new();
        }
    }
    String::from_utf16_lossy(&b[..n as usize])
}

/// Contrôleurs du domaine : le plus proche d'abord, sans doublon ni soi-même.
pub fn controleurs(domaine: &str) -> Vec<String> {
    #[cfg(feature = "essai")]
    if let (false, Some(v)) = (domaine.is_empty(), lire_liste(CLE, "EssaiDC")) {
        return v;
    }
    let mut v: Vec<String> = Vec::new();
    let moi = nom_pc();
    let mut ajoute = |s: String| {
        let s = s.trim_start_matches('\\').trim_end_matches('.').to_string();
        let court = s.split('.').next().unwrap_or("");
        if !s.is_empty() && !court.eq_ignore_ascii_case(&moi) && !v.iter().any(|x| x.eq_ignore_ascii_case(&s)) && crate::ntp::nom_valide(&s) {
            v.push(s);
        }
    };
    if domaine.is_empty() {
        return Vec::new();
    }
    unsafe {
        let d = w(domaine);
        let mut i: *mut DOMAIN_CONTROLLER_INFOW = null_mut();
        if DsGetDcNameW(null(), d.as_ptr(), null(), null(), DS_RETURN_DNS_NAME, &mut i) == 0 && !i.is_null() {
            ajoute(depuis_pw((*i).DomainControllerName));
            NetApiBufferFree(i as *const _);
        }
        let mut h: HANDLE = 0;
        if DsGetDcOpenW(d.as_ptr(), 0, null(), null(), null(), 0, &mut h) == 0 {
            for _ in 0..32 {
                let mut nom: *mut u16 = null_mut();
                if DsGetDcNextW(h, null_mut(), null_mut(), &mut nom) != 0 {
                    break;
                }
                ajoute(depuis_pw(nom));
                NetApiBufferFree(nom as *const _);
            }
            DsGetDcCloseW(h);
        }
    }
    v.truncate(8);
    v
}

/// Le contrôleur primaire du domaine (émulateur PDC), même si c'est ce serveur.
pub fn primaire(domaine: &str) -> String {
    #[cfg(feature = "essai")]
    if let (false, Some(v)) = (domaine.is_empty(), lire_texte(CLE, "EssaiPDC")) {
        return v;
    }
    let mut r = String::new();
    if !domaine.is_empty() {
        unsafe {
            let mut i: *mut DOMAIN_CONTROLLER_INFOW = null_mut();
            if DsGetDcNameW(null(), w(domaine).as_ptr(), null(), null(), DS_RETURN_DNS_NAME | DS_PDC_REQUIRED, &mut i) == 0 && !i.is_null() {
                r = depuis_pw((*i).DomainControllerName).trim_start_matches('\\').trim_end_matches('.').to_string();
                NetApiBufferFree(i as *const _);
            }
        }
    }
    r
}

/// Windows Server (et non Windows 10/11) ?
pub fn est_serveur() -> bool {
    lire_texte("SYSTEM\\CurrentControlSet\\Control\\ProductOptions", "ProductType").map_or(false, |t| !t.eq_ignore_ascii_case("WinNT"))
}

// ---------------------------------------------------------------- droits

pub fn est_eleve() -> bool {
    #[cfg(feature = "essai")]
    if std::env::var("HS_NON_ADMIN").is_ok() {
        return false;
    }
    unsafe {
        let mut t: HANDLE = 0;
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t) == 0 {
            return false;
        }
        let mut e = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut n = 0u32;
        let ok = GetTokenInformation(t, TokenElevation, &mut e as *mut _ as *mut _, 4, &mut n);
        CloseHandle(t);
        ok != 0 && e.TokenIsElevated != 0
    }
}

/// L'utilisateur est-il administrateur, même sans élévation en cours ?
pub fn peut_administrer() -> bool {
    unsafe {
        let mut t: HANDLE = 0;
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t) == 0 {
            return false;
        }
        let mut genre = 0i32;
        let mut n = 0u32;
        GetTokenInformation(t, TokenElevationType, &mut genre as *mut _ as *mut _, 4, &mut n);
        CloseHandle(t);
        genre == TokenElevationTypeFull || genre == TokenElevationTypeLimited || est_eleve()
    }
}

pub fn activer_privilege(nom: &str) -> bool {
    unsafe {
        let mut t: HANDLE = 0;
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut t) == 0 {
            return false;
        }
        let mut p: TOKEN_PRIVILEGES = std::mem::zeroed();
        p.PrivilegeCount = 1;
        p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        let ok = LookupPrivilegeValueW(null(), w(nom).as_ptr(), &mut p.Privileges[0].Luid) != 0
            && AdjustTokenPrivileges(t, 0, &p, 0, null_mut(), null_mut()) != 0
            && GetLastError() == 0;
        CloseHandle(t);
        ok
    }
}

// ---------------------------------------------------------------- services

/// Verrou que l'icône garde tant qu'elle tourne, visible du service.
pub fn verrou_icone(session: u32) -> String {
    format!("Global\\HorloSync.Icone.{session}")
}

pub const CMD_SYNCHRO: u32 = 128;
pub const CMD_RECHARGER: u32 = 129;
pub const CMD_CORRIGER: u32 = 130;

pub struct Sc(pub SC_HANDLE);
impl Drop for Sc {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0); }
    }
}

pub fn gestionnaire(acces: u32) -> Result<Sc, u32> {
    let h = unsafe { OpenSCManagerW(null(), null(), acces) };
    if h == 0 { Err(unsafe { GetLastError() }) } else { Ok(Sc(h)) }
}

pub fn ouvrir_service(nom: &str, acces: u32) -> Result<Sc, u32> {
    let m = gestionnaire(SC_MANAGER_CONNECT)?;
    let h = unsafe { OpenServiceW(m.0, w(nom).as_ptr(), acces) };
    if h == 0 { Err(unsafe { GetLastError() }) } else { Ok(Sc(h)) }
}

pub fn etat_service(nom: &str) -> Option<u32> {
    let s = ouvrir_service(nom, SERVICE_QUERY_STATUS).ok()?;
    unsafe {
        let mut st: SERVICE_STATUS = std::mem::zeroed();
        (QueryServiceStatus(s.0, &mut st) != 0).then_some(st.dwCurrentState)
    }
}

pub fn demarrer_service(nom: &str) -> Result<(), u32> {
    if etat_service(nom) == Some(SERVICE_RUNNING) {
        return Ok(());
    }
    let s = ouvrir_service(nom, SERVICE_START | SERVICE_QUERY_STATUS)?;
    unsafe {
        if StartServiceW(s.0, 0, null()) == 0 {
            let e = GetLastError();
            if e != ERROR_SERVICE_ALREADY_RUNNING {
                return Err(e);
            }
        }
    }
    attendre_etat(nom, SERVICE_RUNNING, 15)
}

pub fn attendre_etat(nom: &str, voulu: u32, secondes: u32) -> Result<(), u32> {
    for _ in 0..secondes * 5 {
        if etat_service(nom) == Some(voulu) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    Err(ERROR_TIMEOUT)
}

/// Transmet un ordre au service HorloSync.
pub fn commander(code: u32) -> Result<(), u32> {
    let s = ouvrir_service(NOM_SERVICE, SERVICE_USER_DEFINED_CONTROL)?;
    unsafe {
        let mut st: SERVICE_STATUS = std::mem::zeroed();
        if ControlService(s.0, code, &mut st) != 0 { Ok(()) } else { Err(GetLastError()) }
    }
}
