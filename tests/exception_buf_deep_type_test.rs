//! Exceptions thrown inside the image buffer and deep data shims.
//!
//! As in `exception_boundary_test.rs`, each child process limits its own
//! memory and then makes a call that needs more than is left.

mod common;

use std::path::PathBuf;

use common::child::{is_alone, limit_memory, run_alone};
use common::ScratchDir;
use oiio::{DeepImage, ImageBuf, ImageOutput, ImageSpec, PixelFormat, Wrap};

const MIB: usize = 1 << 20;

/// An image whose pixels take 64 MiB and are all 200. It is one tile the
/// pixels do not fill, so reading it takes a buffer for the tile as well, and
/// more than twice the pixels in all.
fn one_tile_image(scratch: &ScratchDir) -> PathBuf {
    let path = scratch.file("large.tif");
    let spec = ImageSpec::new(4096, 4096, 4, PixelFormat::U8)
        .and_then(|spec| spec.with_tile_size([4112, 4112, 1]))
        .unwrap();
    let mut output = ImageOutput::create(&path, &spec).unwrap();
    output.write_image(&vec![200_u8; 64 * MIB]).unwrap();
    output.close().unwrap();
    path
}

/// Whether the memory is limited now. The test has nothing to check if not.
fn leaves_only(headroom: usize) -> bool {
    let limited = limit_memory(headroom);
    if !limited {
        eprintln!("skipping: this system does not limit a process's memory");
    }
    limited
}

/// There is room for the pixels, and not for the tile they come from.
#[test]
fn child_explicit_read() {
    if !is_alone() {
        return;
    }
    let scratch = ScratchDir::new("exceptionread");
    let mut image = ImageBuf::from_path(&one_tile_image(&scratch)).unwrap();
    if !leaves_only(96 * MIB) {
        return;
    }
    let error = image
        .read()
        .expect_err("a file with no room to be read was read");
    assert!(
        error.to_string().contains("read pixels: "),
        "the exception's reason is missing: {error}"
    );

    // The pixels were allocated and never filled.
    assert!(!image.pixels_valid());
    assert!(image.pixels::<u8>().is_err());
    let mut small = ImageBuf::new(&ImageSpec::new(4, 4, 1, PixelFormat::F32).unwrap()).unwrap();
    small.set_pixel_at(1, 1, &[0.5]).unwrap();
}

#[test]
fn a_file_that_cannot_be_read_is_an_error() {
    if !is_alone() {
        run_alone("child_explicit_read");
    }
}

/// The same through a pixel access, which reads the file on the way.
#[test]
fn child_deferred_read() {
    if !is_alone() {
        return;
    }
    let scratch = ScratchDir::new("exceptiondeferred");
    let image = ImageBuf::from_path(&one_tile_image(&scratch)).unwrap();
    if !leaves_only(96 * MIB) {
        return;
    }
    // Twice, because the second finds what the first left behind.
    for _ in 0..2 {
        let error = image
            .channel_at(5, 5, 1, Wrap::Black)
            .expect_err("a value came out of pixels that were never read");
        assert!(
            error.to_string().contains("read pixel: "),
            "the exception's reason is missing: {error}"
        );
        assert!(!image.pixels_valid());
        assert!(image.pixels::<u8>().is_err());
    }
}

#[test]
fn a_deferred_read_that_fails_leaves_no_pixels() {
    if !is_alone() {
        run_alone("child_deferred_read");
    }
}

/// Reading the pixels again in another format replaces them. The new ones take
/// 128 MiB, of which the old ones give back 64.
fn read_again_with(headroom: usize) {
    let scratch = ScratchDir::new("exceptionreread");
    let mut image = ImageBuf::from_path(&one_tile_image(&scratch)).unwrap();
    image.read().unwrap();
    assert_eq!(image.pixels::<u8>().unwrap()[0], 200);
    if !leaves_only(headroom) {
        return;
    }
    let error = image
        .read_at(0, 0, Some(PixelFormat::U16))
        .expect_err("a file with no room to be read was read");
    assert!(
        error.to_string().contains("read pixels: "),
        "the exception's reason is missing: {error}"
    );

    assert!(!image.pixels_valid());
    assert!(image.pixels::<u16>().is_err());
    // It reads the file again, in the file's own format, if there is room.
    if let Ok(value) = image.channel_at(5, 5, 1, Wrap::Black) {
        assert_eq!(value, 200.0 / 255.0);
    }
}

#[test]
fn child_second_read_without_a_tile() {
    if is_alone() {
        read_again_with(96 * MIB);
    }
}

#[test]
fn child_second_read_without_pixels() {
    if is_alone() {
        read_again_with(8 * MIB);
    }
}

#[test]
fn a_second_read_that_fails_leaves_no_pixels() {
    if !is_alone() {
        run_alone("child_second_read_without_a_tile");
    }
}

#[test]
fn a_second_read_whose_pixels_cannot_be_allocated_leaves_none() {
    if !is_alone() {
        run_alone("child_second_read_without_pixels");
    }
}

/// The samples of the whole image are allocated by the first call that needs
/// one of them, which here is a merge.
#[test]
fn child_deep_merge() {
    if !is_alone() {
        return;
    }
    let spec = ImageSpec::new(2, 1, 2, PixelFormat::F32)
        .and_then(|spec| spec.with_channel_names(["Z", "A"]))
        .unwrap()
        .as_deep();
    let mut deep = DeepImage::new(&spec).unwrap();
    deep.set_sample_count(0, 0, 2).unwrap();
    deep.set_sample_count(1, 0, 16 << 20).unwrap();
    if !leaves_only(32 * MIB) {
        return;
    }
    // The shim returns nothing, so what this returns is not the point.
    let _ = deep.merge_overlap_samples(0, 0);

    // The samples are as they were, and still have no room.
    assert_eq!(deep.sample_count(0, 0).unwrap(), 2);
    let error = deep
        .set_value(0, 0, 0, 0, 1.0)
        .expect_err("samples with no room for them were written");
    assert!(
        error.to_string().contains("store deep sample: "),
        "the exception's reason is missing: {error}"
    );

    let mut small = DeepImage::new(&spec).unwrap();
    small.set_sample_count(0, 0, 2).unwrap();
    small.set_value(0, 0, 0, 1, 1.0).unwrap();
    assert_eq!(small.value(0, 0, 0, 1).unwrap(), 1.0);
}

#[test]
fn a_deep_merge_that_cannot_allocate_does_not_end_the_process() {
    if !is_alone() {
        run_alone("child_deep_merge");
    }
}
