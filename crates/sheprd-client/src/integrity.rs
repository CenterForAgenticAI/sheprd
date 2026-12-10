//! Why Windows denied this process access to something its own user owns
//! (#357). A process below medium integrity (one started from an executable
//! with a low integrity label, or by a low integrity parent) may not write to
//! objects at the default medium label: the daemon's pipe and the settings
//! files both refuse it with `ERROR_ACCESS_DENIED`, while a shell of the same
//! user opens them. The bare error says nothing of that, so it is named here.

use std::io;

/// `SECURITY_MANDATORY_MEDIUM_RID`: an ordinary, unelevated user process.
const MEDIUM: u32 = 0x2000;

/// An access denial this process's integrity level explains.
#[derive(Debug, thiserror::Error)]
#[error(
    "Windows denied access because Sheprd runs below medium integrity (level {rid:#06x}); \
     start it normally from a folder without a low integrity label"
)]
pub(crate) struct LowIntegrity {
    rid: u32,
    #[source]
    source: io::Error,
}

/// `error`, explained when it is a denial and `rid` reports a level below
/// medium. Anything else, including a level that cannot be read, passes
/// through untouched, keeping its native code.
pub(crate) fn explain(error: io::Error, rid: impl FnOnce() -> io::Result<u32>) -> io::Error {
    if error.kind() != io::ErrorKind::PermissionDenied {
        return error;
    }
    match rid() {
        Ok(rid) if rid < MEDIUM => {
            tracing::warn!(
                integrity_rid = rid,
                raw_os_error = ?error.raw_os_error(),
                "Windows access denied below medium integrity"
            );
            io::Error::new(
                io::ErrorKind::PermissionDenied,
                LowIntegrity { rid, source: error },
            )
        }
        _ => error,
    }
}

/// [`explain`] with this process's integrity level.
#[cfg(windows)]
pub(crate) fn explain_denial(error: io::Error) -> io::Error {
    explain(error, crate::private_endpoint::integrity_rid)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// `ERROR_ACCESS_DENIED`, as the pipe open and the lock open report it.
    fn denied() -> io::Error {
        io::Error::from_raw_os_error(if cfg!(windows) { 5 } else { 13 })
    }

    fn low_integrity(error: &io::Error) -> Option<&LowIntegrity> {
        error.get_ref()?.downcast_ref::<LowIntegrity>()
    }

    #[test]
    fn a_denial_below_medium_integrity_names_the_level_and_keeps_the_cause() {
        let original = denied().raw_os_error();
        let error = explain(denied(), || Ok(0x1000));
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        let explained = low_integrity(&error).expect("explained");
        assert_eq!(explained.rid, 0x1000);
        assert_eq!(explained.source.raw_os_error(), original);
        let text = error.to_string();
        assert!(text.contains("below medium integrity"), "{text}");
        assert!(text.contains("0x1000"), "{text}");
    }

    #[test]
    fn untrusted_level_is_below_medium_too() {
        let error = explain(denied(), || Ok(0));
        assert_eq!(low_integrity(&error).map(|e| e.rid), Some(0));
    }

    #[test]
    fn medium_and_higher_levels_leave_the_denial_alone() {
        for rid in [MEDIUM, 0x2100, 0x3000, 0x4000] {
            let error = explain(denied(), || Ok(rid));
            assert!(low_integrity(&error).is_none(), "{rid:#x}");
            assert_eq!(error.raw_os_error(), denied().raw_os_error());
        }
    }

    #[test]
    fn other_errors_never_read_the_level() {
        let error = explain(io::ErrorKind::NotFound.into(), || {
            panic!("the level is only read for a denial")
        });
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn an_unreadable_level_keeps_the_native_denial() {
        let error = explain(denied(), || Err(io::ErrorKind::Other.into()));
        assert!(low_integrity(&error).is_none());
        assert_eq!(error.raw_os_error(), denied().raw_os_error());
    }

    /// The level the explanation relies on reads on a real token. Test
    /// runners are never below medium, so their denials stay as they were.
    #[cfg(windows)]
    #[test]
    fn this_process_reads_at_least_medium_integrity() {
        let rid = crate::private_endpoint::integrity_rid().unwrap();
        assert!(rid >= MEDIUM, "{rid:#x}");
    }
}
