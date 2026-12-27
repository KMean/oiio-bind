// The version check of build.rs, in a file of its own so that
// tests/minimum_version_test.rs can include it.

/// The oldest OpenImageIO this crate supports, which is the oldest one the test
/// suite runs against in CI. `ffi_pixel.h` repeats it for the C++ compiler.
pub const MINIMUM: Version = Version(3, 1, 14);

/// Major, minor and patch. OpenImageIO has a fourth number, which its own
/// version checks leave out, and so does this one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// The version `oiioversion.h` declares.
pub fn from_header(header: &str) -> Option<Version> {
    let number = |name: &str| {
        header.lines().find_map(|line| {
            let mut words = line.split_whitespace();
            (words.next() == Some("#define") && words.next() == Some(name))
                .then(|| words.next()?.parse().ok())
                .flatten()
        })
    };
    Some(Version(
        number("OIIO_VERSION_MAJOR")?,
        number("OIIO_VERSION_MINOR")?,
        number("OIIO_VERSION_PATCH")?,
    ))
}

/// The version `pkg-config --modversion` prints, such as `3.1.14.1`.
pub fn from_pkg_config(version: &str) -> Option<Version> {
    let mut numbers = version.trim().split('.').map(|part| part.parse().ok());
    Some(Version(
        numbers.next()??,
        numbers.next()??,
        numbers.next()??,
    ))
}

/// The error for a version that is too old. `place` is where it was found.
pub fn check(found: Version, place: &str) -> Result<(), String> {
    if found >= MINIMUM {
        return Ok(());
    }
    Err(format!(
        "oiio-sys needs OpenImageIO {MINIMUM} or newer, and found {found} in {place}. \
         Upgrade it, or set OIIO_ROOT to the folder of a newer one."
    ))
}
