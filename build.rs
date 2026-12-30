//! Icône et fiche d'identité du programme Windows.
fn main() {
    println!("cargo:rerun-if-env-changed=PSYWAVE_PAQUET");
    println!("cargo:rerun-if-changed=packaging/windows");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("packaging/windows/psywave.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("ressources Windows");
    }
}
