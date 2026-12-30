//! The macOS code signature checks: a bundle must satisfy its product's designated
//! requirement, carry the expected version, and keep its signing identity.
use super::output;
use crate::{
    Product,
    error::{Error, Result},
};
use std::{path::Path, sync::atomic::AtomicBool};

// codesign and csreq read a bare `-R` argument as the path of a compiled
// requirement file; the leading `=` is what marks the rest as source text.
// Without it every verification exits 1 with "invalid requirement
// specification", which fails closed but blocks all updates.
pub(super) fn requirement(product: Product) -> String {
    format!(
        "=anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and identifier \"{}\"",
        product.bundle_id()
    )
}

pub(super) fn identity(
    product: Product,
    bundle: &Path,
    version: &str,
    cancel: &AtomicBool,
) -> Result<(String, String)> {
    output(
        sheprd_client::new_command("/usr/bin/codesign")
            .args([
                "--verify",
                "--deep",
                "--strict",
                "-R",
                &requirement(product),
            ])
            .arg(bundle),
        cancel,
    )?;
    let text = output(
        sheprd_client::new_command("/usr/bin/codesign")
            .args(["--display", "--verbose=4"])
            .arg(bundle),
        cancel,
    )?;
    let identity = signing_identity(product, &text)?;
    let executable = output(
        sheprd_client::new_command("/usr/bin/plutil")
            .args(["-extract", "CFBundleExecutable", "raw", "-o", "-"])
            .arg(bundle.join("Contents/Info.plist")),
        cancel,
    )?;
    if !product.executables().contains(&executable.trim())
        || super::bundle::executable(product, bundle)?.file_name()
            != Some(executable.trim().as_ref())
    {
        return Err(Error::BundleNotExecutable);
    }
    for key in ["CFBundleShortVersionString", "CFBundleVersion"] {
        let actual = output(
            sheprd_client::new_command("/usr/bin/plutil")
                .args(["-extract", key, "raw", "-o", "-"])
                .arg(bundle.join("Contents/Info.plist")),
            cancel,
        )?;
        if actual.trim() != version {
            return Err(Error::BundleVersion);
        }
    }
    Ok(identity)
}

pub(super) fn signing_identity(product: Product, text: &str) -> Result<(String, String)> {
    let field = |prefix: &'static str| {
        text.lines()
            .find_map(|line| line.strip_prefix(prefix))
            .filter(|value| !value.is_empty() && *value != "not set")
            .map(str::to_owned)
            .ok_or(Error::MissingSignatureField(prefix))
    };
    let team = field("TeamIdentifier=")?;
    let identifier = field("Identifier=")?;
    if identifier != product.bundle_id() {
        return Err(Error::BundleIdentifier(product));
    }
    Ok((team, identifier))
}
