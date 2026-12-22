// Ajoute l'icone, la version et le manifeste (res/horlosync.res) a l'executable.
fn main() {
    println!("cargo:rerun-if-changed=res/horlosync.res");
    println!("cargo:rerun-if-changed=build.rs");
    let dossier = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    // Empreinte du code administrateur : fichier privé, sinon aucun code n'est accepté.
    println!("cargo:rerun-if-changed=prive");
    println!("cargo:rerun-if-changed=prive/empreinte.rs");
    let empreinte = std::fs::read_to_string(std::path::Path::new(&dossier).join("prive").join("empreinte.rs"))
        .unwrap_or_else(|_| "const SEL: [u8; 16] = [0; 16];\nconst EMPREINTE: [u8; 32] = [0; 32];\n".into());
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("empreinte.rs"), empreinte).unwrap();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os == "windows" {
        let f = if env == "msvc" { "horlosync.res" } else { "horlosync.o" };
        let chemin = std::path::Path::new(&dossier).join("res").join(f);
        println!("cargo:rustc-link-arg-bins={}", chemin.display());
    }
}
