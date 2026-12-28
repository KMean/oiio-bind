# oiio-sys

[oiio-sys](https://crates.io/crates/oiio-sys) is a cxx-based low-level
sys binding to the C++
[OpenImageIO](https://github.com/AcademySoftwareFoundation/OpenImageIO) API.

`oiio-sys` provides a low-level API that is used as the foundation for the
high-level [oiio](https://crates.io/crates/oiio) crate.

This is a partially modernized compatibility surface, not a safe Rust API.
Several legacy functions expose raw pointers or require callers to uphold
buffer, lifetime, and threading contracts. Those are `unsafe`, and their
documentation says what the caller has to ensure. Applications should prefer
`oiio`.

A message that comes from the bindings rather than from OpenImageIO can start
with one of the marks in `oiio_sys::failure`, which say what kind of failure it
is.

## Building

The crate targets OpenImageIO 3.1.14 or newer 3.1.x, and 3.2.x, and requires
an installed OpenImageIO development package. The build stops with an error on
an older version. Build against the same
OpenImageIO minor line you intend to run against: the library puts the minor
version in an inline namespace, so 3.1 and 3.2 builds do not interchange.

Discovery checks explicit configuration first. Set `OIIO_ROOT` for an install
prefix containing `include/OpenImageIO` and `lib`, or set both
`OIIO_INCLUDE_DIR` and `OIIO_LIBRARY_DIR` when those directories are elsewhere.
On Windows, `OIIO_DLL_DIR` can name a separate runtime DLL directory.

Windows MSVC builds otherwise use vcpkg. Set `VCPKG_ROOT` and install
`openimageio` for the target triplet. The default is the dynamic
`x64-windows`, `x86-windows`, or `arm64-windows` triplet matching the Rust
target. `OIIO_VCPKG_TRIPLET` overrides it; when that is absent, `VCPKGRS_TRIPLET`,
`VCPKG_TARGET_TRIPLET` and `VCPKG_DEFAULT_TRIPLET` are used in that order.

Other targets use `pkg-config` and look for the `OpenImageIO` package. Set
`PKG_CONFIG_PATH` when its `.pc` file is outside the standard search paths.

For Windows executables run outside Cargo, ensure `OpenImageIO.dll`,
`OpenImageIO_Util.dll`, and their dependency DLLs are beside the executable or
on `PATH`. vcpkg discovery stages the DLLs for Cargo commands. Explicit installs
stage them from `OIIO_DLL_DIR`, or from `OIIO_ROOT/bin` when present.

If discovery fails, check that the selected vcpkg triplet or explicit library
directory matches the Rust target architecture and MSVC ABI.


## Links

- [source repository](https://github.com/KMean/oiio-bind)
- [oiio-sys on crates.io](https://crates.io/crates/oiio-sys/latest)
- [oiio-sys documentation](https://docs.rs/crate/oiio-sys/latest)
- [OpenImageIO C++ documentation](https://openimageio.readthedocs.io/en/latest/)
