//! The check build.rs makes on the version of the OpenImageIO it found.

#[path = "../build_version.rs"]
mod build_version;

use build_version::{check, from_header, from_pkg_config, Version, MINIMUM};

const HEADER: &str = "\
#define OIIO_VERSION_MAJOR 3
#define OIIO_VERSION_MINOR 1
#define OIIO_VERSION_PATCH 12
#define OIIO_VERSION_TWEAK 0
#define OIIO_VERSION_RELEASE_TYPE \n\
#define OIIO_VERSION OIIO_MAKE_VERSION(OIIO_VERSION_MAJOR, \\
";

#[test]
fn the_header_gives_the_version() {
    assert_eq!(from_header(HEADER), Some(Version(3, 1, 12)));
    let windows = HEADER.replace('\n', "\r\n");
    assert_eq!(from_header(&windows), Some(Version(3, 1, 12)));
    assert_eq!(from_header("#define OIIO_VERSION_MAJOR 3\n"), None);
    assert_eq!(from_header("#define OIIO_VERSION_MAJOR @MAJOR@\n"), None);
}

#[test]
fn pkg_config_gives_the_version() {
    assert_eq!(from_pkg_config("3.1.14.1\n"), Some(Version(3, 1, 14)));
    assert_eq!(from_pkg_config("3.2.3"), Some(Version(3, 2, 3)));
    assert_eq!(from_pkg_config("3.2"), None);
    assert_eq!(from_pkg_config("dev"), None);
}

#[test]
fn a_version_below_the_minimum_is_an_error_that_names_both() {
    for old in [Version(2, 5, 20), Version(3, 0, 99), Version(3, 1, 13)] {
        let message = check(old, "/opt/oiio").unwrap_err();
        for part in [&old.to_string(), &MINIMUM.to_string(), "/opt/oiio"] {
            assert!(message.contains(part), "{part} is not in: {message}");
        }
    }
    for supported in [MINIMUM, Version(3, 2, 0), Version(4, 0, 0)] {
        assert_eq!(check(supported, "/opt/oiio"), Ok(()));
    }
}

/// The C++ compiler checks the same minimum, against the header it finds.
#[test]
fn the_shims_ask_for_the_same_minimum() {
    let Version(major, minor, patch) = MINIMUM;
    let shim = include_str!("../src/ffi_pixel.h");
    assert!(shim.contains(&format!(
        "OIIO_VERSION < OIIO_MAKE_VERSION({major}, {minor}, {patch})"
    )));
}
