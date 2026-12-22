//! Code administrateur de l'application. Seule son empreinte figure ici, jamais le code.
use crate::win::w;
use windows_sys::Win32::Security::Cryptography::*;

const TOURS: u64 = 200_000;
// SEL et EMPREINTE : prive/empreinte.rs, absent du dépôt public (voir build.rs).
include!(concat!(env!("OUT_DIR"), "/empreinte.rs"));

/// Faux si le programme a été compilé sans code administrateur.
pub fn code_defini() -> bool {
    EMPREINTE != [0; 32]
}

/// PBKDF2-HMAC-SHA256, fourni par Windows.
fn empreinte(code: &str) -> Option<[u8; 32]> {
    let mut r = [0u8; 32];
    unsafe {
        let mut alg: BCRYPT_ALG_HANDLE = std::mem::zeroed();
        if BCryptOpenAlgorithmProvider(&mut alg, w("SHA256").as_ptr(), std::ptr::null(), BCRYPT_ALG_HANDLE_HMAC_FLAG) != 0 {
            return None;
        }
        let e = BCryptDeriveKeyPBKDF2(alg, code.as_ptr(), code.len() as u32, SEL.as_ptr(), 16, TOURS, r.as_mut_ptr(), 32, 0);
        BCryptCloseAlgorithmProvider(alg, 0);
        (e == 0).then_some(r)
    }
}

pub fn code_valable(code: &str) -> bool {
    code_defini() && empreinte(code).map_or(false, |r| r.iter().zip(EMPREINTE).fold(0, |a, (x, y)| a | (x ^ y)) == 0)
}
