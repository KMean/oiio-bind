//! An exception thrown inside a shim comes back as a failure instead of
//! ending the process.
//!
//! The exceptions are real ones. Each child process limits its own memory and
//! then makes a call whose shim, or OpenImageIO behind it, has to allocate
//! more than is left.

mod common;

use std::path::Path;

use common::child::{is_alone, limit_memory, run_alone};
use common::ScratchDir;
use oiio::{ColorConfig, Error, ImageBuf, ImageOutput, ImageSpec, PixelFormat};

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

/// `imagebuf_setpixel` returns nothing, and triggers the deferred file read.
/// The image is one tile it does not fill, so that OpenImageIO needs a buffer
/// of its own for it, besides the pixels.
#[test]
fn child_pixel_write() {
    if !is_alone() {
        return;
    }
    let scratch = ScratchDir::new("exceptionwrite");
    let path = scratch.file("large.tif");
    let spec = ImageSpec::new(4096, 4096, 4, PixelFormat::U8)
        .and_then(|spec| spec.with_tile_size([4112, 4112, 1]))
        .unwrap();
    let mut output = ImageOutput::create(&path, &spec).unwrap();
    output.write_image(&vec![200_u8; 64 * MIB]).unwrap();
    output.close().unwrap();
    let mut image = ImageBuf::from_path(&path).unwrap();

    if !limit_memory(16 * MIB) {
        eprintln!("skipping: this system does not limit a process's memory");
        return;
    }
    let error = image
        .set_pixel_at(3, 3, &[1.0; 4])
        .expect_err("a write to pixels with no room to be read succeeded");
    assert!(
        error.to_string().contains("store pixel: "),
        "the exception's reason is missing: {error}"
    );

    let mut small = ImageBuf::new(&ImageSpec::new(4, 4, 1, PixelFormat::F32).unwrap()).unwrap();
    small.set_pixel_at(1, 1, &[0.5]).unwrap();
}

#[test]
fn a_pixel_write_whose_file_cannot_be_read_is_an_error() {
    if !is_alone() {
        run_alone("child_pixel_write");
    }
}
