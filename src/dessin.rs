//! Dessin de l'interface avec GDI+, présent sur toutes les versions de Windows.
use crate::win::w;
use std::ptr::null_mut;
use windows_sys::Win32::Graphics::Gdi::{GdiAlphaBlend, HDC};
use windows_sys::Win32::Graphics::GdiPlus::*;

pub const NUIT: u32 = 0xFF0F1B33;
pub const NUIT_FONCE: u32 = 0xFF0B1428;
pub const PANNEAU: u32 = 0xFF16264A;
pub const TRAIT: u32 = 0xFF2A3D69;
pub const BORD: u32 = 0xFF5B6E9C;
pub const TEXTE: u32 = 0xFFF4F6FB;
pub const DOUX: u32 = 0xFFA9B6D3;
pub const OR: u32 = 0xFFF2A93B;
pub const TURQUOISE: u32 = 0xFF2BEEC1;
pub const VERT: u32 = 0xFF8ADDB6;
pub const AMBRE: u32 = 0xFFF7C67A;
pub const CORAIL: u32 = 0xFFFFB59E;
pub const ROUGE: u32 = 0xFFFF8A65;
pub const BLANC: u32 = 0xFFFFFFFF;

#[derive(Clone, Copy, PartialEq)]
pub enum Graisse {
    Fin,
    Normal,
    Gras,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub l: f32,
    pub h: f32,
}

pub fn r(x: f32, y: f32, l: f32, h: f32) -> R {
    R { x, y, l, h }
}

impl R {
    pub fn contient(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.l && y >= self.y && y < self.y + self.h
    }
}

pub fn demarrer() -> bool {
    unsafe {
        let e = GdiplusStartupInput { GdiplusVersion: 1, DebugEventCallback: 0, SuppressBackgroundThread: 0, SuppressExternalCodecs: 0 };
        let mut j = 0usize;
        GdiplusStartup(&mut j, &e, null_mut()) == 0
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Picto {
    Pc,
    Mur,
    Serveur,
    Pile,
    Boucle,
    Globe,
    Horloge,
    Cadenas,
    SourisGauche,
    SourisDroite,
}

/// Cette police est-elle installée ?
pub fn police_existe(nom: &str) -> bool {
    unsafe {
        let mut fam = null_mut();
        let ok = GdipCreateFontFamilyFromName(w(nom).as_ptr(), null_mut(), &mut fam) == 0 && !fam.is_null();
        if ok {
            GdipDeleteFontFamily(fam);
        }
        ok
    }
}

pub struct Toile {
    g: *mut GpGraphics,
    dc: HDC,
    echelle: f32,
    /// Image sous-jacente, quand on ne dessine pas directement à l'écran.
    image: *mut GpBitmap,
    /// Police imposée, pour l'horloge du bureau.
    famille: Option<String>,
}

impl Drop for Toile {
    fn drop(&mut self) {
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            GdipDeleteGraphics(self.g);
            if !self.image.is_null() {
                GdipDisposeImage(self.image as *mut GpImage);
            }
        }
    }
}

impl Toile {
    /// Toutes les coordonnées sont données à 100 % ; `echelle` fait le reste.
    pub fn nouvelle(dc: HDC, echelle: f32) -> Option<Toile> {
        unsafe {
            let mut g = null_mut();
            if GdipCreateFromHDC(dc, &mut g) != 0 {
                return None;
            }
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
            GdipSetTextRenderingHint(g, TextRenderingHintClearTypeGridFit);
            GdipScaleWorldTransform(g, echelle, echelle, MatrixOrderPrepend);
            Some(Toile { g, dc, echelle, image: null_mut(), famille: None })
        }
    }

    /// Dessine dans une image 32 bits avec transparence (`bits` doit vivre plus longtemps que la toile).
    pub fn sur_image(l: i32, h: i32, bits: *mut u8, echelle: f32, famille: &str) -> Option<Toile> {
        const ALPHA_PREMULTIPLIE: i32 = 0x000E_200B; // PixelFormat32bppPARGB
        unsafe {
            let mut image = null_mut();
            if GdipCreateBitmapFromScan0(l, h, l * 4, ALPHA_PREMULTIPLIE, bits, &mut image) != 0 {
                return None;
            }
            let mut g = null_mut();
            if GdipGetImageGraphicsContext(image as *mut GpImage, &mut g) != 0 {
                GdipDisposeImage(image as *mut GpImage);
                return None;
            }
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
            // ClearType suppose un fond opaque : ici, lissage simple.
            GdipSetTextRenderingHint(g, TextRenderingHintAntiAlias);
            GdipScaleWorldTransform(g, echelle, echelle, MatrixOrderPrepend);
            Some(Toile { g, dc: 0, echelle, image, famille: Some(famille.to_string()) })
        }
    }

    /// Pose une image transparente, avec une opacité globale en %.
    pub fn composer(&self, i: &crate::bureau::Image, x: f32, y: f32, opacite: u32) {
        let px = |v: f32| (v * self.echelle).round() as i32;
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            GdiAlphaBlend(self.dc, px(x), px(y), i.l, i.h, i.dc, 0, 0, i.l, i.h, crate::bureau::melange(opacite));
        }
    }

    pub fn echelle(&self) -> f32 {
        self.echelle
    }

    fn pinceau(&self, c: u32, f: impl FnOnce(*mut GpBrush)) {
        unsafe {
            let mut b = null_mut();
            if GdipCreateSolidFill(c, &mut b) == 0 {
                f(b as *mut GpBrush);
                GdipDeleteBrush(b as *mut GpBrush);
            }
        }
    }

    fn plume(&self, c: u32, ep: f32, f: impl FnOnce(*mut GpPen)) {
        unsafe {
            let mut p = null_mut();
            if GdipCreatePen1(c, ep, UnitWorld, &mut p) == 0 {
                GdipSetPenStartCap(p, LineCapRound);
                GdipSetPenEndCap(p, LineCapRound);
                f(p);
                GdipDeletePen(p);
            }
        }
    }

    pub fn plein(&self, z: R, c: u32) {
        self.pinceau(c, |b| unsafe { GdipFillRectangle(self.g, b, z.x, z.y, z.l, z.h); });
    }

    fn chemin(&self, z: R, rayon: f32, f: impl FnOnce(*mut GpPath)) {
        unsafe {
            let mut p = null_mut();
            if GdipCreatePath(FillModeAlternate, &mut p) != 0 {
                return;
            }
            let d = (rayon * 2.0).min(z.l).min(z.h);
            GdipAddPathArc(p, z.x, z.y, d, d, 180.0, 90.0);
            GdipAddPathArc(p, z.x + z.l - d, z.y, d, d, 270.0, 90.0);
            GdipAddPathArc(p, z.x + z.l - d, z.y + z.h - d, d, d, 0.0, 90.0);
            GdipAddPathArc(p, z.x, z.y + z.h - d, d, d, 90.0, 90.0);
            GdipClosePathFigure(p);
            f(p);
            GdipDeletePath(p);
        }
    }

    pub fn arrondi(&self, z: R, rayon: f32, c: u32) {
        self.pinceau(c, |b| self.chemin(z, rayon, |p| unsafe { GdipFillPath(self.g, b, p); }));
    }

    pub fn contour(&self, z: R, rayon: f32, c: u32, ep: f32) {
        self.plume(c, ep, |s| self.chemin(z, rayon, |p| unsafe { GdipDrawPath(self.g, s, p); }));
    }

    pub fn trait_(&self, x1: f32, y1: f32, x2: f32, y2: f32, c: u32, ep: f32) {
        self.plume(c, ep, |p| unsafe { GdipDrawLine(self.g, p, x1, y1, x2, y2); });
    }

    pub fn disque(&self, x: f32, y: f32, rayon: f32, c: u32) {
        self.pinceau(c, |b| unsafe { GdipFillEllipse(self.g, b, x - rayon, y - rayon, rayon * 2.0, rayon * 2.0); });
    }

    pub fn cercle(&self, x: f32, y: f32, rayon: f32, c: u32, ep: f32) {
        self.plume(c, ep, |p| unsafe { GdipDrawEllipse(self.g, p, x - rayon, y - rayon, rayon * 2.0, rayon * 2.0); });
    }

    fn police(&self, taille: f32, g: Graisse, f: impl FnOnce(*mut GpFont)) {
        let nom = match g {
            Graisse::Fin => "Segoe UI Light",
            Graisse::Normal => "Segoe UI",
            Graisse::Gras => "Segoe UI Semibold",
        };
        // La police voulue, puis Segoe UI, puis celle que Windows propose.
        let voulue = self.famille.as_deref().unwrap_or(nom);
        for n in [Some(voulue), Some("Segoe UI"), None] {
            unsafe {
                let mut fam = null_mut();
                match n {
                    Some(n) => { GdipCreateFontFamilyFromName(w(n).as_ptr(), null_mut(), &mut fam); }
                    None => { GdipGetGenericFontFamilySansSerif(&mut fam); }
                }
                if fam.is_null() {
                    continue;
                }
                let st = if n.is_none() && g == Graisse::Gras { FontStyleBold } else { FontStyleRegular };
                let mut p = null_mut();
                if GdipCreateFont(fam, taille, st, UnitWorld, &mut p) != 0 || p.is_null() {
                    GdipDeleteFontFamily(fam);
                    continue;
                }
                f(p);
                GdipDeleteFont(p);
                GdipDeleteFontFamily(fam);
                return;
            }
        }
    }

    fn format(&self, align: i32, valign: i32, une_ligne: bool, f: impl FnOnce(*mut GpStringFormat)) {
        unsafe {
            let mut base = null_mut();
            let mut s = null_mut();
            GdipStringFormatGetGenericTypographic(&mut base);
            if GdipCloneStringFormat(base, &mut s) != 0 {
                return;
            }
            GdipSetStringFormatAlign(s, align);
            GdipSetStringFormatLineAlign(s, valign);
            GdipSetStringFormatFlags(s, if une_ligne { StringFormatFlagsNoWrap } else { 0 });
            GdipSetStringFormatTrimming(s, if une_ligne { StringTrimmingEllipsisCharacter } else { StringTrimmingWord });
            f(s);
            GdipDeleteStringFormat(s);
        }
    }

    fn ecrire(&self, t: &str, z: R, taille: f32, g: Graisse, c: u32, align: i32, valign: i32, une: bool) {
        let s: Vec<u16> = t.encode_utf16().collect();
        if s.is_empty() {
            return;
        }
        let rf = RectF { X: z.x, Y: z.y, Width: z.l, Height: z.h };
        self.police(taille, g, |p| {
            self.format(align, valign, une, |f| {
                self.pinceau(c, |b| unsafe { GdipDrawString(self.g, s.as_ptr(), s.len() as i32, p, &rf, f, b); })
            })
        });
    }

    /// Une ligne, à gauche, centrée en hauteur, coupée par « … » si besoin.
    pub fn texte(&self, t: &str, z: R, taille: f32, g: Graisse, c: u32) {
        self.ecrire(t, z, taille, g, c, StringAlignmentNear, StringAlignmentCenter, true);
    }
    pub fn centre(&self, t: &str, z: R, taille: f32, g: Graisse, c: u32) {
        self.ecrire(t, z, taille, g, c, StringAlignmentCenter, StringAlignmentCenter, true);
    }
    pub fn droite(&self, t: &str, z: R, taille: f32, g: Graisse, c: u32) {
        self.ecrire(t, z, taille, g, c, StringAlignmentFar, StringAlignmentCenter, true);
    }
    /// Une ligne garantie entière : la taille diminue si la police est plus large que prévu.
    pub fn ajuste(&self, t: &str, z: R, taille: f32, mini: f32, c: u32) {
        let mut k = taille;
        while k > mini && self.mesure(t, 4000.0, k, true).Width > z.l {
            k -= 0.2;
        }
        self.ecrire(t, z, k, Graisse::Normal, c, StringAlignmentNear, StringAlignmentCenter, true);
    }
    /// Largeur et hauteur d'une ligne de texte.
    pub fn boite(&self, t: &str, taille: f32) -> (f32, f32) {
        let b = self.mesure(t, 4000.0, taille, true);
        (b.Width, b.Height)
    }
    /// Largeur d'une ligne de texte.
    pub fn largeur(&self, t: &str, taille: f32) -> f32 {
        self.mesure(t, 4000.0, taille, true).Width
    }
    /// Plusieurs lignes, avec retour automatique, depuis le haut du cadre.
    pub fn bloc(&self, t: &str, z: R, taille: f32, c: u32) {
        self.ecrire(t, z, taille, Graisse::Normal, c, StringAlignmentNear, StringAlignmentNear, false);
    }

    pub fn gras_bloc(&self, t: &str, z: R, taille: f32, c: u32) {
        self.ecrire(t, z, taille, Graisse::Gras, c, StringAlignmentNear, StringAlignmentNear, false);
    }
    /// Plusieurs lignes centrées, depuis le haut du cadre.
    pub fn centre_bloc(&self, t: &str, z: R, taille: f32, g: Graisse, c: u32) {
        self.ecrire(t, z, taille, g, c, StringAlignmentCenter, StringAlignmentNear, false);
    }

    /// Hauteur qu'occupera un `bloc` de cette largeur.
    pub fn hauteur(&self, t: &str, largeur: f32, taille: f32) -> f32 {
        self.mesure(t, largeur, taille, false).Height
    }

    fn mesure(&self, t: &str, largeur: f32, taille: f32, une: bool) -> RectF {
        let s: Vec<u16> = t.encode_utf16().collect();
        let rf = RectF { X: 0.0, Y: 0.0, Width: largeur, Height: 4000.0 };
        let mut b = RectF { X: 0.0, Y: 0.0, Width: 0.0, Height: 0.0 };
        self.police(taille, Graisse::Normal, |p| {
            self.format(StringAlignmentNear, StringAlignmentNear, une, |f| unsafe {
                GdipMeasureString(self.g, s.as_ptr(), s.len() as i32, p, &rf, f, &mut b, null_mut(), null_mut());
            })
        });
        b
    }

    /// Une vraie icône du programme, chargée à la taille exacte de l'écran.
    pub fn icone(&self, num: usize, x: f32, y: f32, cote: f32) {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let px = |v: f32| (v * self.echelle).round() as i32;
        unsafe {
            GdipFlush(self.g, FlushIntentionSync); // on passe la main à GDI pour l'icône
            let h = LoadImageW(GetModuleHandleW(std::ptr::null()), num as *const u16, IMAGE_ICON, px(cote), px(cote), LR_DEFAULTCOLOR);
            if h != 0 {
                DrawIconEx(self.dc, px(x), px(y), h, px(cote), px(cote), 0, 0, DI_NORMAL);
                DestroyIcon(h);
            }
        }
    }

    pub fn ovale(&self, z: R, c: u32, ep: f32) {
        self.plume(c, ep, |p| unsafe { GdipDrawEllipse(self.g, p, z.x, z.y, z.l, z.h); });
    }

    pub fn arc(&self, x: f32, y: f32, rayon: f32, debut: f32, angle: f32, c: u32, ep: f32) {
        self.plume(c, ep, |p| unsafe { GdipDrawArc(self.g, p, x - rayon, y - rayon, rayon * 2.0, rayon * 2.0, debut, angle); });
    }

    pub fn fleche(&self, x1: f32, x2: f32, y: f32, c: u32) {
        self.trait_(x1, y, x2, y, c, 2.0);
        self.trait_(x2 - 5.0, y - 5.0, x2, y, c, 2.0);
        self.trait_(x2 - 5.0, y + 5.0, x2, y, c, 2.0);
    }

    /// Petit dessin au trait, décrit sur une grille de 24 x 24.
    pub fn picto(&self, p: Picto, x: f32, y: f32, cote: f32, c: u32) {
        let k = cote / 24.0;
        let e = 1.8 * k;
        let l = |a: f32, b: f32, d: f32, f: f32| self.trait_(x + a * k, y + b * k, x + d * k, y + f * k, c, e);
        let b = |a: f32, b: f32, d: f32, f: f32, ra: f32| self.contour(r(x + a * k, y + b * k, d * k, f * k), ra * k, c, e);
        match p {
            Picto::Pc => {
                b(3.0, 4.0, 18.0, 12.0, 1.0);
                l(12.0, 16.0, 12.0, 20.0);
                l(8.5, 20.0, 15.5, 20.0);
            }
            Picto::Mur => {
                b(3.0, 5.0, 18.0, 14.0, 0.8);
                l(3.0, 12.0, 21.0, 12.0);
                l(12.0, 5.0, 12.0, 12.0);
                l(8.0, 12.0, 8.0, 19.0);
                l(16.0, 12.0, 16.0, 19.0);
            }
            Picto::Serveur => {
                for h in [3.5, 13.0] {
                    b(4.0, h, 16.0, 7.5, 1.0);
                    self.disque(x + 8.0 * k, y + (h + 3.75) * k, 1.2 * k, c);
                }
            }
            Picto::Pile => {
                b(7.0, 7.0, 10.0, 14.0, 1.0);
                b(10.0, 3.5, 4.0, 3.5, 0.5);
                l(10.0, 14.0, 14.0, 14.0);
            }
            Picto::Boucle => {
                self.arc(x + 12.0 * k, y + 12.0 * k, 8.0 * k, 200.0, 125.0, c, e);
                self.arc(x + 12.0 * k, y + 12.0 * k, 8.0 * k, 20.0, 125.0, c, e);
                l(19.0, 3.0, 19.0, 7.6);
                l(14.4, 7.6, 19.0, 7.6);
                l(5.0, 21.0, 5.0, 16.4);
                l(9.6, 16.4, 5.0, 16.4);
            }
            Picto::Globe => {
                self.cercle(x + 12.0 * k, y + 12.0 * k, 9.0 * k, c, e);
                self.ovale(r(x + 8.0 * k, y + 3.0 * k, 8.0 * k, 18.0 * k), c, e);
                l(3.0, 12.0, 21.0, 12.0);
            }
            Picto::Horloge => {
                self.cercle(x + 12.0 * k, y + 12.0 * k, 9.0 * k, c, e);
                l(12.0, 7.0, 12.0, 12.0);
                l(12.0, 12.0, 15.5, 14.0);
            }
            Picto::Cadenas => {
                b(5.0, 11.0, 14.0, 10.0, 1.5);
                self.arc(x + 12.0 * k, y + 8.0 * k, 4.0 * k, 180.0, 180.0, c, e);
                l(8.0, 8.0, 8.0, 11.0);
                l(16.0, 8.0, 16.0, 11.0);
            }
            Picto::SourisGauche | Picto::SourisDroite => {
                let g = if p == Picto::SourisGauche { 7.0 } else { 12.4 };
                self.arrondi(r(x + g * k, y + 3.0 * k, 4.6 * k, 6.6 * k), 2.0 * k, OR);
                self.contour(r(x + 6.0 * k, y + 2.0 * k, 12.0 * k, 20.0 * k), 6.0 * k, TEXTE, e);
                self.trait_(x + 6.0 * k, y + 10.0 * k, x + 18.0 * k, y + 10.0 * k, TEXTE, e);
                self.trait_(x + 12.0 * k, y + 2.0 * k, x + 12.0 * k, y + 10.0 * k, TEXTE, e);
            }
        }
    }

    /// La grande horloge de l'écran État.
    pub fn horloge(&self, x: f32, y: f32, ray: f32, h: u16, m: u16, s: u16) {
        let k = ray / 120.0;
        self.disque(x, y, 114.0 * k, PANNEAU);
        self.cercle(x, y, 114.0 * k, OR, 6.0 * k);
        let pt = |deg: f32, d: f32| {
            let a = (deg - 90.0).to_radians();
            (x + a.cos() * d * k, y + a.sin() * d * k)
        };
        for i in 0..60 {
            let a = i as f32 * 6.0;
            let (de, c, ep) = if i % 5 == 0 { (90.0, TEXTE, 5.0) } else { (99.0, 0xFF7F90B8, 1.6) };
            let (p, q) = (pt(a, de), pt(a, 101.0));
            self.trait_(p.0, p.1, q.0, q.1, c, ep * k);
        }
        // En fond de cadran, sous les aiguilles, à mi-chemin entre l'axe et le 6.
        self.centre("NTP", r(x - 40.0 * k, y + 34.0 * k, 80.0 * k, 32.0 * k), 21.0 * k, Graisse::Gras, 0xFF8FA0C8);
        let aiguille = |deg: f32, arriere: f32, avant: f32, c: u32, ep: f32| {
            let (p, q) = (pt(deg + 180.0, arriere), pt(deg, avant));
            self.trait_(p.0, p.1, q.0, q.1, c, ep * k);
        };
        aiguille((h % 12) as f32 * 30.0 + m as f32 / 2.0, 12.0, 58.0, BLANC, 9.0);
        aiguille(m as f32 * 6.0 + s as f32 / 10.0, 16.0, 84.0, BLANC, 6.0);
        aiguille(s as f32 * 6.0, 24.0, 90.0, OR, 2.5);
        self.disque(x, y, 7.0 * k, OR);
    }
}
