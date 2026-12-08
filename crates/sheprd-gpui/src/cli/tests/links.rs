use super::*;
use crate::link::{Error, Link};

#[test]
fn a_lone_link_is_handed_to_the_app() {
    for url in [
        "sheprd://device?id=local",
        "herdr-gpui://device?id=local",
        "SHEPRD://device?id=local",
    ] {
        let options = LaunchOptions::parse([url]).unwrap();
        assert_eq!(options.target, ConnectTarget::Local);
        assert_eq!(
            options.mode,
            LaunchMode::Link(Link::Device { id: "local".into() })
        );
    }
}

#[cfg(not(windows))]
#[test]
fn a_posix_open_link_parses_for_both_schemes_and_refuses_unsafe_paths() {
    for url in [
        "sheprd://open?path=%2Fhome%2Fme%2Frepo",
        "herdr-gpui://open?path=/home/me/repo",
    ] {
        let options = LaunchOptions::parse([url]).unwrap();
        assert_eq!(options.target, ConnectTarget::Local);
        assert_eq!(
            options.mode,
            LaunchMode::Link(Link::Open {
                path: std::path::PathBuf::from("/home/me/repo"),
            })
        );
    }
    for bad in [
        "sheprd://open?path=//server/share",
        "sheprd://open?path=/home/me/../etc",
        "sheprd://open?path=relative/repo",
    ] {
        assert_eq!(
            LaunchOptions::parse([bad]).unwrap_err(),
            CliError::Link(Error::Path),
            "{bad}"
        );
    }
}

#[test]
fn a_link_takes_no_other_argument() {
    for args in [
        &["sheprd://device?id=local", "--socket"][..],
        &["herdr-gpui://device?id=local", "--socket"],
        &["sheprd://device?id=local", "sheprd://device?id=local"],
        &[
            "herdr-gpui://device?id=local",
            "herdr-gpui://device?id=local",
        ],
    ] {
        assert_eq!(
            LaunchOptions::parse(args).unwrap_err(),
            CliError::LinkArguments
        );
    }
    // Options before it are not a link invocation at all.
    assert_eq!(
        LaunchOptions::parse(["--dev", "herdr-gpui://device?id=local"]).unwrap_err(),
        CliError::UnknownOption("herdr-gpui://device?id=local".into())
    );
    assert_eq!(
        LaunchOptions::parse(["--dev", "sheprd://device?id=local"]).unwrap_err(),
        CliError::UnknownOption("sheprd://device?id=local".into())
    );
}

#[test]
fn a_bad_link_is_reported_as_a_link() {
    assert_eq!(
        LaunchOptions::parse(["sheprd://run?command=calc"]).unwrap_err(),
        CliError::Link(Error::UnknownAction("run".into()))
    );
    assert_eq!(
        LaunchOptions::parse(["herdr-gpui://run?command=calc"]).unwrap_err(),
        CliError::Link(Error::UnknownAction("run".into()))
    );
    assert_eq!(
        LaunchOptions::parse(["HERDR-GPUI:nothing"]).unwrap_err(),
        CliError::Link(Error::UnexpectedPart)
    );
    let oversized = format!("sheprd://open?path=/{}", "a".repeat(5000));
    assert_eq!(
        LaunchOptions::parse([oversized.as_str()]).unwrap_err(),
        CliError::Link(Error::TooLong)
    );
}

#[cfg(unix)]
#[test]
fn a_non_utf8_link_argument_is_refused() {
    use std::os::unix::ffi::OsStringExt;
    let invalid = OsString::from_vec(b"sheprd://open?path=/tmp/\xff".to_vec());
    assert_eq!(
        LaunchOptions::parse([invalid.clone()]).unwrap_err(),
        CliError::InvalidEncoding(invalid)
    );
}
