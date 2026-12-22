//! Horloge du bureau : l'heure et la date posées sur l'écran, propres à chaque utilisateur.
use crate::dessin::*;
use crate::win::*;
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const CLASSE: &str = "HorloSyncBureau";
const CLE_PERSO: &str = "Software\\HorloSync\\Bureau";
pub const POLICES: [&str; 5] = ["Segoe UI", "Segoe UI Light", "Bahnschrift", "Consolas", "Georgia"];
pub const TAILLES: [(u32, &str); 3] = [(0, "Petite"), (1, "Moyenne"), (2, "Grande")];
pub const COULEURS: [(u32, &str); 4] = [(0, "Blanc"), (1, "Doré"), (2, "Turquoise"), (3, "Noir")];
pub const OPACITE_MIN: u32 = 5;
pub const OPACITE_MAX: u32 = 95;

#[derive(Clone, PartialEq, Debug)]
pub struct Bureau {
    pub actif: bool,
    /// Toujours en avant-plan ; sinon, uniquement sur le bureau.
    pub avant_plan: bool,
    /// Position verrouillée : les clics traversent l'horloge.
    pub verrou: bool,
    pub masquer_plein_ecran: bool,
    pub police: String,
    pub format_date: u32,
    pub taille: u32,
    pub couleur: u32,
    pub opacite: u32,
    pub cadre: bool,
    /// Milieu du bord supérieur, en pixels ; rien tant qu'on ne l'a pas déplacée.
    pub place: Option<(i32, i32)>,
}

/// Ramène l'opacité entre 5 et 95 %, par pas de 5.
pub fn borner_opacite(v: i32) -> u32 {
    ((v.clamp(OPACITE_MIN as i32, OPACITE_MAX as i32) + 2) / 5 * 5) as u32
}

impl Bureau {
    pub fn lire() -> Bureau {
        let n = |nom: &str, d: u32, max: u32| lire_dword_perso(CLE_PERSO, nom).filter(|v| *v <= max).unwrap_or(d);
        let t = |nom: &str| lire_texte_perso(CLE_PERSO, nom);
        Bureau {
            actif: n("Actif", 0, 1) == 1,
            avant_plan: n("AvantPlan", 0, 1) == 1,
            verrou: n("Verrou", 1, 1) == 1,
            masquer_plein_ecran: n("MasquerPleinEcran", 1, 1) == 1,
            police: t("Police").filter(|s| !s.is_empty() && s.chars().count() < 32).unwrap_or("Segoe UI".into()),
            format_date: n("FormatDate", 0, 3),
            taille: n("Taille", 1, 2),
            couleur: n("Couleur", 0, 3),
            opacite: borner_opacite(n("Opacite", 85, 100) as i32),
            cadre: n("Cadre", 1, 1) == 1,
            place: t("Place").and_then(|s| s.split_once(';').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)))),
        }
    }

    fn enregistrer(&self) {
        let n = |nom: &str, v: u32| { let _ = ecrire_dword_perso(CLE_PERSO, nom, v); };
        n("Actif", self.actif as u32);
        n("AvantPlan", self.avant_plan as u32);
        n("Verrou", self.verrou as u32);
        n("MasquerPleinEcran", self.masquer_plein_ecran as u32);
        n("FormatDate", self.format_date);
        n("Taille", self.taille);
        n("Couleur", self.couleur);
        n("Opacite", self.opacite);
        n("Cadre", self.cadre as u32);
        let _ = ecrire_texte_perso(CLE_PERSO, "Police", &self.police);
        if let Some((x, y)) = self.place {
            let _ = ecrire_texte_perso(CLE_PERSO, "Place", &format!("{x};{y}"));
        }
    }
}

const JOURS: [&str; 7] = ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"];
const MOIS: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];

/// 0 : « mar. 22-12-2026 », 1 : « 22-12-2026 », 2 : « mardi 22 décembre 2026 », 3 : rien.
pub fn texte_date(format: u32, js: u16, j: u16, m: u16, a: u16) -> String {
    let jour = JOURS[js as usize % 7];
    match format {
        0 => format!("{}. {j:02}-{m:02}-{a}", &jour[..3]),
        1 => format!("{j:02}-{m:02}-{a}"),
        2 => format!("{jour} {}{} {} {a}", j, if j == 1 { "er" } else { "" }, MOIS[(m as usize + 11) % 12]),
        _ => String::new(),
    }
}

pub fn maintenant() -> SYSTEMTIME {
    unsafe {
        let mut d: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut d);
        d
    }
}

// ------------------------------------------------------------------ rendu

/// Image avec transparence, prête à poser sur l'écran ou dans l'aperçu.
pub struct Image {
    pub dc: HDC,
    bmp: HBITMAP,
    vieux: HGDIOBJ,
    pub l: i32,
    pub h: i32,
}

impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.vieux);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

impl Image {
    fn neuve(l: i32, h: i32) -> Option<(Image, *mut u8)> {
        unsafe {
            let dc = CreateCompatibleDC(0);
            if dc == 0 {
                return None;
            }
            let mut i: BITMAPINFO = std::mem::zeroed();
            i.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            i.bmiHeader.biWidth = l;
            i.bmiHeader.biHeight = -h; // première ligne en haut
            i.bmiHeader.biPlanes = 1;
            i.bmiHeader.biBitCount = 32;
            let mut bits = null_mut();
            let bmp = CreateDIBSection(dc, &i, DIB_RGB_COLORS, &mut bits, 0, 0);
            if bmp == 0 || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let vieux = SelectObject(dc, bmp);
            Some((Image { dc, bmp, vieux, l, h }, bits as *mut u8))
        }
    }
}

/// Dessine l'horloge. `poignee` : fond et contour visibles, pour l'attraper à la souris.
pub fn rendre(c: &Bureau, d: &SYSTEMTIME, echelle: f32, poignee: bool) -> Option<Image> {
    let (th, td) = [(30.0, 13.0), (42.0, 16.0), (54.0, 19.0)][c.taille.min(2) as usize];
    let date = texte_date(c.format_date, d.wDayOfWeek, d.wDay, d.wMonth, d.wYear);
    let heure = format!("{:02}:{:02}:{:02}", d.wHour, d.wMinute, d.wSecond);
    // Une première toile, minuscule, sert seulement à mesurer.
    let (lc, l2p, hh, ld, hd) = {
        let (_essai, bits) = Image::neuve(4, 4)?;
        let t = Toile::sur_image(4, 4, bits, 1.0, &c.police)?;
        // Chaque chiffre occupe la même largeur : l'heure ne bouge pas d'une seconde à l'autre.
        let lc = (0..10).map(|i| t.boite(&i.to_string(), th).0).fold(0.0, f32::max);
        let (l2p, _) = t.boite(":", th);
        let (_, hh) = t.boite("0", th);
        let (ld, hd) = if date.is_empty() { (0.0, 0.0) } else { t.boite(&date, td) };
        (lc, l2p.max(th * 0.22), hh, ld, hd)
    };
    let lh = lc * 6.0 + l2p * 2.0;
    let (mx, my) = (20.0, 10.0);
    let l = lh.max(ld + 4.0) + mx * 2.0;
    let h = hh + hd + my * 2.0;
    let (pl, ph) = ((l * echelle).ceil() as i32, (h * echelle).ceil() as i32);
    let (img, bits) = Image::neuve(pl, ph)?;
    let noir = c.couleur == 3;
    {
        let t = Toile::sur_image(pl, ph, bits, echelle, &c.police)?;
        let z = r(0.75, 0.75, l - 1.5, h - 1.5);
        if c.cadre {
            t.arrondi(z, 12.0, if noir { TEXTE } else { NUIT });
        } else if poignee {
            t.arrondi(z, 12.0, 0x500F1B33);
        }
        if c.cadre || poignee {
            t.contour(z, 12.0, if poignee { TURQUOISE } else { OR }, if poignee { 1.5 } else { 1.0 });
        }
        let coul = [BLANC, OR, TURQUOISE, 0xFF0B1428][c.couleur.min(3) as usize];
        let mut x = (l - lh) / 2.0;
        for ch in heure.chars() {
            let lg = if ch == ':' { l2p } else { lc };
            t.centre(&ch.to_string(), r(x - lg, my, lg * 3.0, hh), th, Graisse::Normal, coul);
            x += lg;
        }
        if !date.is_empty() {
            t.centre(&date, r(0.0, my + hh, l, hd), td, Graisse::Normal, coul);
        }
    }
    Some(img)
}

// ------------------------------------------------------------------ fenêtre

struct Vue {
    h: HWND,
    cfg: Bureau,
    echelle: f32,
    seconde: u16,
    deplacement: bool,
    cachee: bool,
    premier: HWND,
}

thread_local! { static VUE: RefCell<Option<Vue>> = const { RefCell::new(None) }; }

fn vue<T>(f: impl FnOnce(&mut Vue) -> T) -> Option<T> {
    VUE.with(|v| {
        let mut v = v.try_borrow_mut().ok()?;
        Some(f(v.get_or_insert_with(|| Vue { h: 0, cfg: Bureau::lire(), echelle: 1.0, seconde: 99, deplacement: false, cachee: false, premier: 0 })))
    })
}

pub fn cfg() -> Bureau {
    vue(|v| v.cfg.clone()).unwrap_or_else(Bureau::lire)
}

/// Change un réglage : enregistré et visible aussitôt.
pub fn modifier(f: impl FnOnce(&mut Bureau)) {
    vue(|v| {
        f(&mut v.cfg);
        v.cfg.enregistrer();
    });
    appliquer();
}

/// Crée, met à jour ou retire la fenêtre selon les réglages.
pub fn appliquer() {
    let Some((h, c)) = vue(|v| (v.h, v.cfg.clone())) else { return };
    unsafe {
        if !c.actif {
            if h != 0 {
                vue(|v| v.h = 0);
                DestroyWindow(h);
            }
            return;
        }
        let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | if c.verrou { WS_EX_TRANSPARENT } else { 0 };
        let h = if h != 0 {
            let topmost = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST;
            SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | topmost) as isize);
            h
        } else {
            let h = CreateWindowExW(ex, w(CLASSE).as_ptr(), w("HorloSync, horloge du bureau").as_ptr(), WS_POPUP, 0, 0, 10, 10, 0, 0, crate::ihm::instance(), null());
            if h == 0 {
                return;
            }
            vue(|v| v.h = h);
            h
        };
        let place = if c.avant_plan { HWND_TOPMOST } else { HWND_NOTOPMOST };
        SetWindowPos(h, place, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        vue(|v| {
            v.seconde = 99;
            v.cachee = true; // l'affichage est décidé juste après, dans battre()
            v.premier = 0;
        });
        battre(h);
    }
}

/// Position à l'écran : celle de l'utilisateur, ramenée dans un écran présent.
fn position(c: &Bureau, l: i32, h: i32, k: f32) -> POINT {
    let marge = (24.0 * k) as i32;
    match c.place {
        Some((cx, y)) => {
            let z = crate::ihm::ecran_de(POINT { x: cx, y: y + h / 2 }, c.avant_plan);
            POINT { x: (cx - l / 2).min(z.right - l).max(z.left), y: y.min(z.bottom - h).max(z.top) }
        }
        None => {
            let z = crate::ihm::ecran_de(POINT { x: 0, y: 0 }, false);
            POINT { x: z.right - l - marge, y: z.top + marge }
        }
    }
}

/// Appelée plusieurs fois par seconde : redessine à chaque nouvelle seconde.
fn battre(h: HWND) {
    let d = maintenant();
    // Prochain réveil juste après le changement de seconde, 250 ms au plus.
    unsafe { SetTimer(h, 1, (1010 - d.wMilliseconds.min(999) as u32).min(250), None) };
    let Some((c, seconde, deplacement, cachee)) = vue(|v| (v.cfg.clone(), v.seconde, v.deplacement, v.cachee)) else { return };
    unsafe {
        if c.masquer_plein_ecran && !deplacement && plein_ecran(h, &c) {
            if !cachee {
                vue(|v| v.cachee = true);
                ShowWindow(h, SW_HIDE);
            }
            return;
        }
        if seconde != d.wSecond || cachee {
            let k = crate::ihm::dpi_de(h);
            vue(|v| {
                v.seconde = d.wSecond;
                v.echelle = k;
            });
            if let Some(i) = rendre(&c, &d, k, !c.verrou) {
                let p = position(&c, i.l, i.h, k);
                let t = SIZE { cx: i.l, cy: i.h };
                let zero = POINT { x: 0, y: 0 };
                // Déverrouillée, elle reste assez visible pour être retrouvée.
                let op = if c.verrou { c.opacite } else { c.opacite.max(40) };
                let b = melange(op);
                UpdateLayeredWindow(h, 0, if deplacement { null() } else { &p }, &t, i.dc, &zero, 0, &b, ULW_ALPHA);
            }
        }
        if seconde != d.wSecond {
            crate::ihm::redessiner(); // l'aperçu et la fenêtre changent à la même seconde
        }
        if cachee {
            vue(|v| v.cachee = false);
            ShowWindow(h, SW_SHOWNOACTIVATE);
        }
        if deplacement {
            return;
        }
        if c.avant_plan {
            // Repasse devant quand une autre application prend la main, sans
            // jamais recouvrir en boucle un menu ouvert.
            let p = GetForegroundWindow();
            if vue(|v| std::mem::replace(&mut v.premier, p) != p) == Some(true) {
                SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        } else {
            ranger(h);
        }
    }
}

pub fn melange(opacite: u32) -> BLENDFUNCTION {
    BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (opacite.min(100) * 255 / 100) as u8, AlphaFormat: AC_SRC_ALPHA as u8 }
}

fn nom_classe(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, b.as_mut_ptr(), 64) }.max(0) as usize;
    String::from_utf16_lossy(&b[..n])
}

/// Une application occupe-t-elle tout l'écran où se trouve l'horloge ?
unsafe fn plein_ecran(h: HWND, c: &Bureau) -> bool {
    let p = GetForegroundWindow();
    if p == 0 || p == h || p == GetDesktopWindow() || matches!(nom_classe(p).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
        return false;
    }
    if GetWindowLongPtrW(p, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION {
        return false; // simple fenêtre agrandie
    }
    let (mut a, mut b): (RECT, RECT) = (std::mem::zeroed(), std::mem::zeroed());
    GetWindowRect(p, &mut a);
    GetWindowRect(h, &mut b);
    let m = match c.place {
        Some((x, y)) => MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST),
        None => MonitorFromRect(&b, MONITOR_DEFAULTTONEAREST),
    };
    let mut i: MONITORINFO = std::mem::zeroed();
    i.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(m, &mut i) == 0 {
        return false;
    }
    let e = i.rcMonitor;
    a.left <= e.left && a.top <= e.top && a.right >= e.right && a.bottom >= e.bottom
}

/// La fenêtre de Windows qui porte les icônes du bureau.
unsafe fn fond_du_bureau() -> HWND {
    let vue_icones = w("SHELLDLL_DefView");
    let p = FindWindowW(w("Progman").as_ptr(), null());
    if p != 0 && FindWindowExW(p, 0, vue_icones.as_ptr(), null()) != 0 {
        return p;
    }
    let mut x = 0;
    for _ in 0..64 {
        x = FindWindowExW(0, x, w("WorkerW").as_ptr(), null());
        if x == 0 {
            break;
        }
        if FindWindowExW(x, 0, vue_icones.as_ptr(), null()) != 0 {
            return x;
        }
    }
    p
}

/// « Uniquement sur le bureau » : juste au-dessus du bureau, sous toutes les
/// applications, y compris après « Afficher le bureau » (Windows + D).
unsafe fn ranger(h: HWND) {
    const SANS: SET_WINDOW_POS_FLAGS = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    let fond = fond_du_bureau();
    if fond != 0 {
        let mut x = GetWindow(h, GW_HWNDPREV);
        for _ in 0..2000 {
            if x == 0 {
                break;
            }
            if x == fond {
                // Le bureau nous recouvre : on se place juste devant lui.
                let devant = GetWindow(fond, GW_HWNDPREV);
                let topmost = devant != 0 && GetWindowLongPtrW(devant, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
                SetWindowPos(h, if devant == 0 || topmost { HWND_TOP } else { devant }, 0, 0, 0, 0, SANS);
                return;
            }
            x = GetWindow(x, GW_HWNDPREV);
        }
    }
    // Une application visible se trouve-t-elle derrière nous ? Alors on descend.
    let mut nous: RECT = std::mem::zeroed();
    GetWindowRect(h, &mut nous);
    let mut x = GetWindow(h, GW_HWNDNEXT);
    for _ in 0..2000 {
        if x == 0 || x == fond {
            return;
        }
        let (mut z, mut commun): (RECT, RECT) = (std::mem::zeroed(), std::mem::zeroed());
        if IsWindowVisible(x) != 0 && IsIconic(x) == 0 && x != GetDesktopWindow() && nom_classe(x) != "WorkerW" {
            let mut voilee = 0u32;
            DwmGetWindowAttribute(x, 14, &mut voilee as *mut _ as *mut _, 4);
            GetWindowRect(x, &mut z);
            if voilee == 0 && IntersectRect(&mut commun, &nous, &z) != 0 {
                SetWindowPos(h, HWND_BOTTOM, 0, 0, 0, 0, SANS);
                return;
            }
        }
        x = GetWindow(x, GW_HWNDNEXT);
    }
}

pub unsafe extern "system" fn procedure(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_TIMER => {
            battre(h);
            return 0;
        }
        // Déverrouillée, toute la surface sert de poignée.
        WM_NCHITTEST => return HTCAPTION as LRESULT,
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(0, IDC_SIZEALL));
            return 1;
        }
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_NCRBUTTONUP | WM_NCLBUTTONDBLCLK | WM_CLOSE => return 0,
        WM_ENTERSIZEMOVE => {
            vue(|v| v.deplacement = true);
            return 0;
        }
        WM_EXITSIZEMOVE => {
            let mut z: RECT = std::mem::zeroed();
            GetWindowRect(h, &mut z);
            vue(|v| {
                v.deplacement = false;
                v.cfg.place = Some(((z.left + z.right) / 2, z.top));
                v.cfg.enregistrer();
                v.seconde = 99;
            });
            battre(h);
            return 0;
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_TIMECHANGE | WM_SETTINGCHANGE => {
            vue(|v| v.seconde = 99);
            battre(h);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(h, m, wp, l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(texte_date(0, 2, 22, 12, 2026), "mar. 22-12-2026");
        assert_eq!(texte_date(1, 5, 1, 1, 2027), "01-01-2027");
        assert_eq!(texte_date(2, 5, 1, 1, 2027), "vendredi 1er janvier 2027");
        assert_eq!(texte_date(3, 2, 22, 12, 2026), "");
        let courts: Vec<String> = (0..7).map(|j| texte_date(0, j, 3, 2, 2027)[..4].to_string()).collect();
        assert_eq!(courts, ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."]);
    }

    #[test]
    fn opacites() {
        for (a, b) in [(-3, 5), (0, 5), (5, 5), (7, 5), (8, 10), (52, 50), (95, 95), (100, 95)] {
            assert_eq!(borner_opacite(a), b, "{a}");
        }
    }
}
