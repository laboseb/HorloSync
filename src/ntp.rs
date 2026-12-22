//! Client SNTP (RFC 4330) : mesure l'écart entre l'horloge du PC et un serveur.
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const EPOQUE_NTP: i64 = 2_208_988_800; // secondes entre 1900 et 1970
const MILLIARD: i64 = 1_000_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Mesure {
    /// Heure du PC moins heure du serveur, en ms : positif = le PC avance.
    pub ecart_ms: i64,
    pub delai_ms: i64,
    pub strate: u8,
}

fn maintenant_ns() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i64,
        Err(e) => -(e.duration().as_nanos() as i64),
    }
}

fn vers_ntp(ns: i64) -> u64 {
    let s = ns.div_euclid(MILLIARD) + EPOQUE_NTP;
    let f = ns.rem_euclid(MILLIARD) as u64;
    ((s as u32 as u64) << 32) | ((f << 32) / MILLIARD as u64)
}

fn depuis_ntp(t: u64) -> i64 {
    let mut s = (t >> 32) as i64;
    if s < 0x8000_0000 {
        s += 1 << 32; // après février 2036, le compteur NTP repart de zéro
    }
    let f = (((t & 0xFFFF_FFFF) * MILLIARD as u64) >> 32) as i64;
    (s - EPOQUE_NTP) * MILLIARD + f
}

fn lire64(b: &[u8]) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[..8]);
    u64::from_be_bytes(a)
}

/// Contrôle la réponse et calcule (écart, délai, strate) en nanosecondes.
fn analyser(rep: &[u8], envoye: u64, t1: i64, t4: i64) -> Result<(i64, i64, u8), String> {
    if rep.len() < 48 {
        return Err("réponse incomplète".into());
    }
    if rep[0] & 7 != 4 {
        return Err("réponse inattendue".into());
    }
    if lire64(&rep[24..]) != envoye {
        return Err("réponse sans rapport avec la question".into());
    }
    let strate = rep[1];
    if rep[0] >> 6 == 3 || strate == 0 || strate > 15 {
        return Err("serveur non synchronisé".into());
    }
    let (r2, r3) = (lire64(&rep[32..]), lire64(&rep[40..]));
    if r2 == 0 || r3 == 0 {
        return Err("serveur sans heure valable".into());
    }
    let (t2, t3) = (depuis_ntp(r2), depuis_ntp(r3));
    let decalage = ((t2 - t1) as i128 + (t3 - t4) as i128) / 2;
    let delai = (t4 - t1) - (t3 - t2);
    Ok((-(decalage as i64), delai.max(0), strate))
}

/// Accepte « hote », « hote:port », une IPv4, ou une IPv6 seule ou entre crochets.
fn adresses(serveur: &str) -> Result<Vec<SocketAddr>, String> {
    let introuvable = |_| "nom introuvable (DNS)".to_string();
    let v: Vec<SocketAddr> = if let Ok(ip) = serveur.parse::<std::net::IpAddr>() {
        vec![SocketAddr::new(ip, 123)]
    } else if serveur.contains(':') {
        serveur.to_socket_addrs().map_err(introuvable)?.collect()
    } else {
        (serveur, 123u16).to_socket_addrs().map_err(introuvable)?.collect()
    };
    // IPv4 d'abord : c'est la plus souvent ouverte sur les réseaux d'établissement.
    let mut tri = v;
    tri.sort_by_key(|a| a.is_ipv6());
    tri.truncate(2);
    if tri.is_empty() { Err("nom introuvable (DNS)".into()) } else { Ok(tri) }
}

fn une_question(s: &UdpSocket) -> Result<(i64, i64, u8), String> {
    let mut q = [0u8; 48];
    q[0] = 0x23; // version 4, mode client
    let t1 = maintenant_ns();
    let marque = vers_ntp(t1);
    q[40..48].copy_from_slice(&marque.to_be_bytes());
    s.send(&q).map_err(|_| "réseau indisponible".to_string())?;
    let mut rep = [0u8; 256];
    let limite = std::time::Instant::now() + Duration::from_millis(1500);
    let mut derniere = "pas de réponse (UDP 123)".to_string();
    loop {
        let reste = limite.saturating_duration_since(std::time::Instant::now());
        if reste < Duration::from_millis(2) {
            return Err(derniere);
        }
        s.set_read_timeout(Some(reste)).map_err(|e| e.to_string())?;
        match s.recv(&mut rep) {
            Ok(n) => {
                let t4 = maintenant_ns();
                match analyser(&rep[..n], marque, t1, t4) {
                    Ok(r) => return Ok(r),
                    // Réponse bien destinée à notre question, mais inutilisable : inutile d'attendre.
                    Err(e) if n >= 48 && lire64(&rep[24..]) == marque => return Err(e),
                    Err(e) => derniere = e,
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {
                return Err("service NTP absent".into())
            }
            Err(_) => return Err(derniere),
        }
    }
}

/// Interroge le serveur jusqu'à 4 fois et garde la réponse la plus rapide.
pub fn mesurer(serveur: &str) -> Result<Mesure, String> {
    let mut derniere = String::from("pas de réponse (UDP 123)");
    for adr in adresses(serveur)? {
        let local = if adr.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" };
        let s = match UdpSocket::bind(local).and_then(|s| s.connect(adr).map(|_| s)) {
            Ok(s) => s,
            Err(_) => {
                derniere = "réseau indisponible".into();
                continue;
            }
        };
        let mut mieux: Option<(i64, i64, u8)> = None;
        let mut echecs = 0;
        for i in 0..4 {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(60));
            }
            match une_question(&s) {
                Ok(r) => {
                    if mieux.map_or(true, |m| r.1 < m.1) {
                        mieux = Some(r);
                    }
                }
                Err(e) => {
                    derniere = e;
                    echecs += 1;
                    if echecs == 2 {
                        break;
                    }
                }
            }
        }
        if let Some((ecart, delai, strate)) = mieux {
            let arrondi = |v: i64| (v + if v < 0 { -500_000 } else { 500_000 }) / 1_000_000;
            return Ok(Mesure { ecart_ms: arrondi(ecart), delai_ms: arrondi(delai), strate });
        }
    }
    Err(derniere)
}

/// Nom de serveur acceptable (évite toute saisie farfelue).
pub fn nom_valide(s: &str) -> bool {
    if s.is_empty() || s.len() > 253 || s.starts_with(['-', '.']) {
        return false;
    }
    if s.parse::<std::net::IpAddr>().is_ok() || s.parse::<SocketAddr>().is_ok() {
        return true;
    }
    let (hote, port) = match s.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (s, None),
    };
    !hote.is_empty()
        && !hote.contains("..")
        && hote.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        && port.map_or(true, |p| p.parse::<u16>().map_or(false, |v| v > 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reponse(marque: u64, t2: i64, t3: i64, entete: u8, strate: u8) -> Vec<u8> {
        let mut r = vec![0u8; 48];
        r[0] = entete;
        r[1] = strate;
        r[24..32].copy_from_slice(&marque.to_be_bytes());
        r[32..40].copy_from_slice(&vers_ntp(t2).to_be_bytes());
        r[40..48].copy_from_slice(&vers_ntp(t3).to_be_bytes());
        r
    }

    #[test]
    fn conversions() {
        for ns in [1_797_935_000_123_456_789i64, 2_100_000_000_000_000_000, 2_085_978_497_000_000_000] {
            assert!((depuis_ntp(vers_ntp(ns)) - ns).abs() < 2, "{ns}");
        }
    }

    #[test]
    fn ecart_et_signe() {
        let t1 = 1_797_935_000_000_000_000i64;
        // le serveur est 2 s devant : le PC retarde, écart négatif
        let r = reponse(7, t1 + 2 * MILLIARD + 10_000_000, t1 + 2 * MILLIARD + 11_000_000, 0x24, 2);
        let (e, d, s) = analyser(&r, 7, t1, t1 + 21_000_000).unwrap();
        assert!((e + 2 * MILLIARD).abs() < 10, "{e}");
        assert!((d - 20_000_000).abs() < 10);
        assert_eq!(s, 2);
    }

    #[test]
    fn reponses_refusees() {
        let t = 1_797_935_000_000_000_000i64;
        assert!(analyser(&reponse(8, t, t, 0x24, 2), 7, t, t).is_err()); // mauvaise marque
        assert!(analyser(&reponse(7, t, t, 0xE4, 2), 7, t, t).is_err()); // non synchronisé
        assert!(analyser(&reponse(7, t, t, 0x24, 0), 7, t, t).is_err()); // refus du serveur
        assert!(analyser(&reponse(7, t, t, 0x23, 2), 7, t, t).is_err()); // pas une réponse serveur
        assert!(analyser(&[0u8; 20], 7, t, t).is_err());
    }

    #[test]
    fn noms() {
        for s in ["fr.pool.ntp.org", "SRV1-DC.EXEMPLE.LAN", "10.0.0.1", "10.0.0.1:1123", "fe80::1", "[fe80::1]:123"] {
            assert!(nom_valide(s), "{s}");
        }
        for s in ["", "a b", "x;y", "http://x", "x:0", "x:99999", "-x", "a..b"] {
            assert!(!nom_valide(s), "{s}");
        }
    }
}
