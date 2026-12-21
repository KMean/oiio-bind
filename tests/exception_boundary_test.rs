//! An exception thrown inside a shim comes back as a failure instead of
//! ending the process.
//!
//! The exceptions are real ones. Each child process limits its own memory and
//! then makes a call whose shim, or OpenImageIO behind it, has to allocate
//! more than is left.

mod common;

use std::path::Path;

use common::child::{is_alone, limit_memory, run_alone};
use oiio::{ColorConfig, Error};

const MIB: usize = 1 << 20;

/// `colorconfig_from_file` copies the name into a `std::string`.
#[test]
fn child_colour_configuration() {
    if !is_alone() {
        return;
    }
    let name = "a".repeat(256 * MIB);
    if !limit_memory(64 * MIB) {
        eprintln!("skipping: this system does not limit a process's memory");
        return;
    }
    let result = ColorConfig::from_path(Path::new(&name));
    drop(name);
    let error = result.expect_err("a name with no room for a copy was opened");
    assert!(
        matches!(&error, Error::Operation { message, .. } if message.contains("no configuration")),
        "{error}"
    );

    // The process goes on, and so does the library.
    let config = ColorConfig::new().unwrap();
    assert!(!config.color_space_names().is_empty());
}

#[test]
fn a_colour_configuration_that_cannot_be_allocated_is_an_error() {
    if !is_alone() {
        run_alone("child_colour_configuration");
    }
}
