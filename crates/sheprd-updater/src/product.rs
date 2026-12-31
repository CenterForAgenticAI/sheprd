//! Which app a build updates. Both are signed by the same key, so every place
//! that names an app (its bundle, code signature, release tag, and manifest)
//! asks the product: a release of one must never install over the other.
use super::release::Format;
use std::{path::Path, time::Duration};

pub(crate) const MINUTE: Duration = Duration::from_secs(60);
pub(crate) const HOUR: Duration = Duration::from_secs(60 * 60);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Product {
    #[default]
    Sheprd,
    /// The standalone `Sheprd VM.app`. The copy inside `Sheprd.app` is updated
    /// with it, and so never by itself ([`Placement`]).
    Vm,
}

/// What `CFBundleIdentifier` and the code signature of Sheprd VM say.
const VM_ID: &str = "so.pen.sheprd.vm-menubar";
const VM_BUNDLE: &str = "Sheprd VM.app";

impl Product {
    /// Whether the app's argument `name` is followed by a path.
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) fn takes_path(self, name: &std::ffi::OsStr) -> bool {
        name == "--socket" || (self == Self::Vm && (name == "--tokens" || name == "--broker-bin"))
    }

    /// What an error calls the app that should have been there.
    pub(crate) fn expected_app(self) -> &'static str {
        match self {
            Self::Sheprd => "Sheprd or legacy Herdr app",
            Self::Vm => "Sheprd VM app, which updates only under the name Sheprd VM.app",
        }
    }

    pub(crate) fn bundle_id(self) -> &'static str {
        match self {
            Self::Sheprd => super::APP_ID,
            Self::Vm => VM_ID,
        }
    }

    /// The names its bundle may have, on disk and in a release archive.
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) fn roots(self) -> &'static [&'static str] {
        match self {
            Self::Sheprd => &["Herdr.app", "Sheprd.app"],
            Self::Vm => &[VM_BUNDLE],
        }
    }

    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) fn executables(self) -> &'static [&'static str] {
        match self {
            Self::Sheprd => &["Herdr", "sheprd"],
            Self::Vm => &["sheprd-vm-menubar"],
        }
    }

    /// What its release tags start with, before the calendar version.
    pub(crate) fn tag_prefix(self) -> &'static str {
        match self {
            Self::Sheprd => "v",
            Self::Vm => "vm-menubar-v",
        }
    }

    /// The product a signed manifest's schema belongs to.
    pub(crate) fn of_schema(schema: u32) -> Self {
        if schema == Format::Vm.schema() {
            Self::Vm
        } else {
            Self::Sheprd
        }
    }

    /// Sheprd VM is released with nearly every change to it, often several
    /// times a day, so a daily look is as often as anyone wants to hear of it.
    pub(crate) fn check_interval(self) -> Duration {
        match self {
            Self::Sheprd => HOUR,
            Self::Vm => HOUR * 24,
        }
    }
}

/// Where a copy of Sheprd VM runs from, which decides how it is updated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// An app of its own, which updates itself.
    Standalone,
    /// Inside `Sheprd.app`, whose updates bring its own.
    Bundled,
    /// A disk image, or the read-only copy macOS runs an app from until it is
    /// moved out of Downloads. Nothing there can be replaced.
    ReadOnly,
    /// Not an app bundle, as a local build is not.
    Unpackaged,
}

impl Placement {
    pub fn of(executable: &Path) -> Self {
        let Some(bundle) = executable.ancestors().nth(3) else {
            return Self::Unpackaged;
        };
        if executable.parent() != Some(bundle.join("Contents/MacOS").as_path()) {
            return Self::Unpackaged;
        }
        let inside_another = bundle
            .ancestors()
            .skip(1)
            .any(|parent| parent.extension().is_some_and(|kind| kind == "app"));
        if inside_another {
            Self::Bundled
        } else if executable.starts_with("/Volumes")
            || executable
                .components()
                .any(|part| part.as_os_str() == "AppTranslocation")
        {
            Self::ReadOnly
        } else {
            Self::Standalone
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_name_the_app_they_are_about() {
        for error in [
            crate::Error::NotAppBundle(Product::Vm),
            crate::Error::BundleIdentifier(Product::Vm),
        ] {
            let said = error.to_string();
            assert!(!said.contains("erdr"), "{said}");
        }
        assert_eq!(
            crate::Error::NotAppBundle(Product::Sheprd).to_string(),
            "Not an installed Sheprd or legacy Herdr app"
        );
    }

    #[test]
    fn only_an_app_of_its_own_updates_itself() {
        let program = "Contents/MacOS/sheprd-vm-menubar";
        for (folder, expected) in [
            ("/Applications/Sheprd VM.app", Placement::Standalone),
            (
                "/Applications/Sheprd.app/Contents/Helpers/SheprdVMMenuBar.app",
                Placement::Bundled,
            ),
            ("/Volumes/Sheprd VM/Sheprd VM.app", Placement::ReadOnly),
            (
                "/private/var/folders/x/AppTranslocation/1-2/d/Sheprd VM.app",
                Placement::ReadOnly,
            ),
        ] {
            assert_eq!(Placement::of(&Path::new(folder).join(program)), expected);
        }
        assert_eq!(
            Placement::of(Path::new("/src/target/debug/sheprd-vm-menubar")),
            Placement::Unpackaged
        );
    }
}
