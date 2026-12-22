//! HorloSync - synchronisation de l'heure du PC
//! © S.BAILLEUL - Dec 2026 - Freeware
#![windows_subsystem = "windows"]
#![allow(non_snake_case)] // le nom de l'exe : HorloSync

mod aide;
mod bureau;
mod config;
mod dessin;
mod ihm;
mod journal;
mod moteur;
mod ntp;
mod secret;
mod service;
mod win;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let premier = args.first().map(|s| s.as_str()).unwrap_or("");
    let code = match premier {
        "--service" => service::executer(),
        "--installer-service" => match service::installer() {
            Ok(()) => 0,
            Err((etape, e)) => {
                // Relu par le setup pour afficher une explication claire.
                let _ = win::ecrire_texte(win::CLE, "DerniereErreur", &format!("{etape} (code Windows {e})"));
                1
            }
        },
        "--desinstaller-service" => service::desinstaller().map_or(1, |_| 0),
        "--arreter-service" => service::arreter().map_or(1, |_| 0),
        "--commande" => args.get(1).and_then(|s| s.parse().ok()).filter(|c| (128..=130).contains(c)).map_or(1, |c| win::commander(c).map_or(1, |_| 0)),
        "--icone" => ihm::executer(ihm::Lancement::Icone),
        "--reglages" => ihm::executer(ihm::Lancement::Reglages),
        _ => ihm::executer(ihm::Lancement::Fenetre),
    };
    std::process::exit(code);
}
