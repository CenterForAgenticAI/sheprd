//! Credential storage depends on the signing policy, never the release number.
fn main() -> Result<(), std::env::VarError> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-check-cfg=cfg(sheprd_release_build)");
    if std::env::var_os("CARGO_CFG_SHEPRD_LINKED_RELEASE").is_some() {
        // Every linked executable requires env!("HERDR_RELEASE_VERSION").
        // Watching its value here would invalidate all credential consumers.
        std::env::var("HERDR_RELEASE_VERSION")?;
    } else {
        // Local builds may switch between dev and a stamped build without
        // changing compiler flags. Cargo has to watch the variable there.
        println!("cargo:rerun-if-env-changed=HERDR_RELEASE_VERSION");
        if std::env::var("HERDR_RELEASE_VERSION").is_err() {
            return Ok(());
        }
    }
    println!("cargo:rustc-cfg=sheprd_release_build");
    Ok(())
}
