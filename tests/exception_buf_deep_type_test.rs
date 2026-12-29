//! Exceptions thrown inside the image buffer and deep data shims.
//!
//! As in `exception_boundary_test.rs`, each child process limits its own
//! memory and then makes a call that needs more than is left.

mod common;

use std::path::{Path, PathBuf};

use common::child::{is_alone, limit_memory, run_alone};
use common::ScratchDir;
use oiio::{
    algo, config, DeepImage, ImageBuf, ImageInput, ImageOutput, ImageSpec, PixelFormat, Result,
    WrapMode,
};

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

/// There is room for the pixels, and not for the tile they come from.
#[test]
fn child_explicit_read() {
    if !is_alone() {
        return;
    }
    let scratch = ScratchDir::new("exceptionread");
    let mut image = ImageBuf::from_path(one_tile_image(&scratch)).unwrap();
    if !limit_memory(96 * MIB) {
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
    let image = ImageBuf::from_path(one_tile_image(&scratch)).unwrap();
    if !limit_memory(96 * MIB) {
        return;
    }
    // Twice, because the second finds what the first left behind.
    for _ in 0..2 {
        let error = image
            .channel_at(5, 5, 1, WrapMode::Black)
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
    let mut image = ImageBuf::from_path(one_tile_image(&scratch)).unwrap();
    image.read().unwrap();
    assert_eq!(image.pixels::<u8>().unwrap()[0], 200);
    if !limit_memory(headroom) {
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
    if let Ok(value) = image.channel_at(5, 5, 1, WrapMode::Black) {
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
    if !limit_memory(32 * MIB) {
        return;
    }
    let error = deep
        .merge_overlap_samples(0, 0)
        .expect_err("samples with no room for them were merged");
    assert!(error.to_string().contains("alloc"), "{error}");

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

/// Splitting a pixel moves the samples of every pixel after it, here 8 million
/// of 12 bytes, into an allocation of its own.
#[test]
fn child_deep_split() {
    if !is_alone() {
        return;
    }
    let spec = ImageSpec::new(2, 1, 3, PixelFormat::F32)
        .and_then(|spec| spec.with_channel_names(["A", "Z", "Zback"]))
        .unwrap()
        .as_deep();
    let mut deep = DeepImage::new(&spec).unwrap();
    deep.set_sample_count(0, 0, 1).unwrap();
    deep.set_sample_count(1, 0, 8 << 20).unwrap();
    for (channel, value) in [(0, 0.5), (1, 1.0), (2, 3.0)] {
        deep.set_value(0, 0, channel, 0, value).unwrap();
    }
    if !limit_memory(32 * MIB) {
        return;
    }
    let error = deep
        .split_samples(0, 0, 2.0)
        .expect_err("a sample was split with no room for the new one");
    assert!(error.to_string().contains("alloc"), "{error}");
    assert_eq!(deep.sample_count(0, 0).unwrap(), 1);
    assert_eq!(deep.value(0, 0, 2, 0).unwrap(), 3.0);
    // Nothing spans this depth, so nothing is needed.
    assert!(!deep.split_samples(0, 0, 5.0).unwrap());
}

#[test]
fn a_deep_split_that_cannot_allocate_is_an_error() {
    if !is_alone() {
        run_alone("child_deep_split");
    }
}

/// OpenImageIO drops the old thumbnail and then copies the new one.
#[test]
fn child_thumbnail_copy() {
    if !is_alone() {
        return;
    }
    let flat = ImageSpec::new(4, 4, 1, PixelFormat::F32).unwrap();
    let small = ImageBuf::new(&flat).unwrap();
    let mut image = ImageBuf::new(&flat).unwrap();
    image.set_thumbnail(&small).unwrap();
    let spec = ImageSpec::new(1, 1, 2, PixelFormat::F32)
        .and_then(|spec| spec.with_channel_names(["Z", "A"]))
        .unwrap()
        .as_deep();
    let mut large = ImageBuf::new(&spec).unwrap();
    large.set_deep_sample_count(0, 0, 8 << 20).unwrap();
    large.set_deep_value(0, 0, 0, 0, 1.0).unwrap();
    if !limit_memory(32 * MIB) {
        return;
    }
    let error = image
        .set_thumbnail(&large)
        .expect_err("a thumbnail with no room for a copy was stored");
    assert!(error.to_string().contains("alloc"), "{error}");
    assert!(!image.has_thumbnail());
    image.set_thumbnail(&small).unwrap();
}

#[test]
fn a_thumbnail_that_cannot_be_copied_is_an_error() {
    if !is_alone() {
        run_alone("child_thumbnail_copy");
    }
}

/// OpenImageIO marks a copy of an unread deep image as read, so what an
/// exception left in it looked like samples.
fn copy_of_an_unread_deep_file(headroom: usize) {
    let mut deep = DeepImage::new(&large_deep_spec()).unwrap();
    deep.set_sample_count(1, 1, 2).unwrap();
    let scratch = ScratchDir::new("exceptiondeepcopy");
    let path = scratch.file("deep.exr");
    let mut output = ImageOutput::create(&path, &large_deep_spec()).unwrap();
    output.write_deep_image(&deep).unwrap();
    output.close().unwrap();
    drop(deep);
    let mut copy = ImageBuf::from_path(&path).unwrap().try_clone().unwrap();
    if !limit_memory(headroom) {
        return;
    }
    // The last pixel has the furthest to go past the end of a short array.
    assert_eq!(copy.deep_sample_count(4095, 4095), 0);
    assert!(copy.set_deep_sample_count(4095, 4095, 3).is_err());
    assert_eq!(copy.deep_sample_count(4095, 4095), 0);
    assert!(copy.deep_value(1, 1, 0, 0).is_err());
}

#[test]
fn child_deep_copy_without_the_first_array() {
    if is_alone() {
        copy_of_an_unread_deep_file(SOME_ARRAYS[0]);
    }
}

#[test]
fn child_deep_copy_without_the_second_array() {
    if is_alone() {
        copy_of_an_unread_deep_file(SOME_ARRAYS[1]);
    }
}

#[test]
fn a_copy_of_an_unread_deep_file_that_cannot_be_read_has_no_samples() {
    if !is_alone() {
        run_alone("child_deep_copy_without_the_first_array");
        run_alone("child_deep_copy_without_the_second_array");
    }
}

/// Most strings OpenImageIO is given are copied, and the copy of this one does
/// not fit. A setter that lost it, or a query that answered without looking,
/// says so.
#[test]
fn child_long_strings() {
    if !is_alone() {
        return;
    }
    let scratch = ScratchDir::new("exceptionstrings");
    let path = scratch.file("small.tif");
    let spec = ImageSpec::new(4, 4, 1, PixelFormat::U8).unwrap();
    common::write_image(&path, &spec, &[200_u8; 16]).unwrap();
    let input = ImageInput::from_path(&path).unwrap();
    let long = "a".repeat(256 * MIB);
    let named = ImageSpec::new(4, 4, 1, PixelFormat::U8)
        .and_then(|spec| spec.with_channel_names([long.clone()]))
        .unwrap();
    if !limit_memory(64 * MIB) {
        return;
    }
    let results = [
        (
            "probe image file: ",
            input.is_valid_file(Path::new(&long)).map(drop),
        ),
        (
            "store setting: ",
            config::set_attribute_string("plugin_searchpath", &long),
        ),
        ("could not store", ImageBuf::new(&named).map(drop)),
    ];
    drop(long);
    drop(named);
    for (reason, result) in results {
        let error = result.expect_err(reason);
        assert!(error.to_string().contains(reason), "{reason}: {error}");
    }
    assert!(input.is_valid_file(&path).unwrap());
    assert!(!input.is_valid_file(scratch.file("none.tif")).unwrap());
}

#[test]
fn a_string_that_cannot_be_copied_is_an_error() {
    if !is_alone() {
        run_alone("child_long_strings");
    }
}

/// 4096 by 4096 pixels, which take three arrays of 64 MiB to count samples in.
fn large_deep_spec() -> ImageSpec {
    ImageSpec::new(4096, 4096, 2, PixelFormat::F32)
        .and_then(|spec| spec.with_channel_names(["Z", "A"]))
        .unwrap()
        .as_deep()
}

/// The first array fits or does not, and so on: OpenImageIO stores the number
/// of pixels before it makes any of them.
const SOME_ARRAYS: [usize; 3] = [20 * MIB, 84 * MIB, 148 * MIB];

/// A deep operation makes its empty destination deep before the arrays have
/// their length. An access to one that kept them would go past their end.
fn deep_destinations(headroom: usize) {
    let mut source = ImageBuf::new(&large_deep_spec()).unwrap();
    source.set_deep_sample_count(1, 1, 2).unwrap();
    source.set_deep_value(1, 1, 0, 1, 2.0).unwrap();
    let flat = ImageBuf::new(&ImageSpec::new(4096, 4096, 1, PixelFormat::U8).unwrap()).unwrap();
    type Call = fn(&mut ImageBuf, &ImageBuf, &ImageBuf) -> Result<()>;
    let calls: [(&str, Call); 7] = [
        ("paste failed: ", |d, s, _| {
            algo::paste(d, [0, 0, 0], 0, s, None)
        }),
        ("copy failed: ", |d, s, _| algo::copy(d, s, None, None)),
        ("crop failed: ", |d, s, _| algo::crop(d, s, None)),
        ("deep_merge failed: ", |d, s, _| {
            algo::deep_merge(d, s, s, false, None)
        }),
        ("deep_holdout failed: ", |d, s, _| {
            algo::deep_holdout(d, s, s, None)
        }),
        ("deepen failed: ", |d, s, _| algo::deepen(d, s, 1.0, None)),
        ("deepen failed: ", |d, _, f| algo::deepen(d, f, 1.0, None)),
    ];
    let mut results: Vec<ImageBuf> = calls.iter().map(|_| ImageBuf::empty().unwrap()).collect();
    // Crop drops the image its destination has before it makes the new one.
    let small = large_deep_spec().with_origin([5, 5, 0]);
    let mut replaced = ImageBuf::new(&small).unwrap();
    if !limit_memory(headroom) {
        return;
    }
    for ((reason, call), result) in calls.iter().zip(&mut results) {
        let error = call(result, &source, &flat).expect_err(reason);
        assert!(error.to_string().contains(reason), "{error}");
        assert_eq!(result.deep_sample_count(1, 1), 0, "{reason}");
        assert!(!result.is_deep(), "{reason}");
        assert!(result.set_deep_sample_count(1, 1, 3).is_err(), "{reason}");
        assert!(result.deep_value(1, 1, 0, 0).is_err(), "{reason}");
    }
    // The room the old image gives back may be enough for the new one.
    if algo::crop(&mut replaced, &source, None).is_err() {
        assert_eq!(replaced.deep_sample_count(1, 1), 0);
        assert!(!replaced.is_deep());
    } else {
        assert_eq!(replaced.deep_sample_count(1, 1), 2);
    }

    // The source is the image it was.
    assert_eq!(source.deep_sample_count(1, 1), 2);
    assert_eq!(source.deep_value(1, 1, 0, 1).unwrap(), 2.0);
}

#[test]
fn child_deep_destination_without_the_first_array() {
    if is_alone() {
        deep_destinations(SOME_ARRAYS[0]);
    }
}

#[test]
fn child_deep_destination_without_the_second_array() {
    if is_alone() {
        deep_destinations(SOME_ARRAYS[1]);
    }
}

#[test]
fn child_deep_destination_without_the_third_array() {
    if is_alone() {
        deep_destinations(SOME_ARRAYS[2]);
    }
}

#[test]
fn a_deep_destination_that_cannot_be_allocated_is_empty() {
    if !is_alone() {
        run_alone("child_deep_destination_without_the_first_array");
        run_alone("child_deep_destination_without_the_second_array");
        run_alone("child_deep_destination_without_the_third_array");
    }
}

/// A deep file whose samples have no room leaves nothing behind for the next
/// read to find, which here cannot open the file either. OpenEXR's older
/// reader, in use without `core`, reports the exception as a failure instead.
fn deep_file(core: bool, headroom: usize) {
    let mut deep = DeepImage::new(&large_deep_spec()).unwrap();
    deep.set_sample_count(1, 1, 2).unwrap();
    deep.set_value(1, 1, 0, 1, 2.0).unwrap();
    unreadable_deep_file(deep, &large_deep_spec(), core, headroom);
}

fn unreadable_deep_file(deep: DeepImage, spec: &ImageSpec, core: bool, headroom: usize) {
    let samples = deep.sample_count(1, 1).unwrap();
    let scratch = ScratchDir::new("exceptiondeepfile");
    let path = scratch.file("deep.exr");
    let mut output = ImageOutput::create(&path, spec).unwrap();
    output.write_deep_image(&deep).unwrap();
    output.close().unwrap();
    drop(deep);

    config::set_attribute_int("openexr:core", core.into()).unwrap();
    let counted = ImageBuf::from_path(&path).unwrap();
    let flattened = ImageBuf::from_path(&path).unwrap();
    let mut sorted = ImageBuf::from_path(&path).unwrap();
    let mut read = ImageBuf::from_path(&path).unwrap();
    let mut reread = ImageBuf::from_path(&path).unwrap();
    reread.read().unwrap();
    assert_eq!(reread.deep_sample_count(1, 1), samples);
    let mut result = ImageBuf::empty().unwrap();
    let copy = scratch.file("copy.exr");
    if !limit_memory(headroom) {
        return;
    }

    assert_eq!(counted.deep_sample_count(1, 1), 0);
    assert!(!counted.pixels_valid());
    let error = algo::flatten(&mut result, &flattened, None).unwrap_err();
    assert!(error.to_string().contains("flatten failed: "), "{error}");
    let error = sorted.sort_deep_samples(1, 1).unwrap_err();
    assert!(error.to_string().contains("alloc"), "{error}");
    let error = read.read().unwrap_err();
    assert!(error.to_string().contains("alloc"), "{error}");
    assert_eq!(read.deep_sample_count(1, 1), 0);
    assert!(read.write(&copy).is_err());

    // The image that was read before gives its own memory back for this one.
    if reread.read().is_err() {
        assert!(!reread.pixels_valid());
    }
    std::fs::remove_file(&path).unwrap();
    for image in [&counted, &flattened, &sorted, &read] {
        assert_eq!(image.deep_sample_count(1, 1), 0);
        assert!(image.deep_value(1, 1, 0, 0).is_err());
        assert!(algo::flatten(&mut result, image, None).is_err());
        assert!(!image.pixels_valid());
    }
}

#[test]
fn child_deep_file_without_the_first_array() {
    if is_alone() {
        deep_file(true, SOME_ARRAYS[0]);
    }
}

#[test]
fn child_deep_file_without_the_second_array() {
    if is_alone() {
        deep_file(true, SOME_ARRAYS[1]);
    }
}

/// The arrays with an entry for each pixel fit, and the 128 MiB of samples do
/// not. A reader that stopped there has the counts already.
#[test]
fn child_deep_file_without_its_samples() {
    if !is_alone() {
        return;
    }
    let spec = ImageSpec::new(256, 256, 2, PixelFormat::F32)
        .and_then(|spec| spec.with_channel_names(["Z", "A"]))
        .unwrap()
        .as_deep();
    let mut deep = DeepImage::new(&spec).unwrap();
    for y in 0..256 {
        for x in 0..256 {
            deep.set_sample_count(x, y, 256).unwrap();
        }
    }
    unreadable_deep_file(deep, &spec, true, 40 * MIB);
}

#[test]
fn child_deep_file_in_the_older_reader() {
    if is_alone() {
        deep_file(false, SOME_ARRAYS[1]);
    }
}

#[test]
fn a_deep_file_that_cannot_be_read_leaves_no_samples() {
    if !is_alone() {
        run_alone("child_deep_file_without_the_first_array");
        run_alone("child_deep_file_without_the_second_array");
        run_alone("child_deep_file_without_its_samples");
        run_alone("child_deep_file_in_the_older_reader");
    }
}

/// `ImageBuf::copy_pixels` hands both images to the thread pool. There is room
/// for the pixels of the source and not for the tile they come from.
#[test]
fn child_copy_pixels() {
    use oiio_sys::imagebuf::{
        imagebuf_copy_pixels, imagebuf_getchannel, imagebuf_geterror, imagebuf_new_from_file,
        imagebuf_new_from_spec, imagebuf_pixels_valid, InitializePixels, WrapMode,
    };
    use oiio_sys::typedesc::{typedesc_from_basetype_arraylen, BaseType};

    if !is_alone() {
        return;
    }
    let scratch = ScratchDir::new("exceptioncopypixels");
    let path = one_tile_image(&scratch);
    // SAFETY: null pointers ask for no configuration and no proxy.
    let source = unsafe {
        imagebuf_new_from_file(
            path.to_str().unwrap(),
            0,
            0,
            cxx::SharedPtr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
        )
    };
    let bytes = typedesc_from_basetype_arraylen(BaseType::UInt8, 0);
    let spec = oiio_sys::imageio::imagespec_new(4096, 4096, 4, bytes);
    // SAFETY: the spec is a plain one whose pixels fit in memory.
    let mut destination = unsafe { imagebuf_new_from_spec(&spec, InitializePixels::Yes) };
    if !limit_memory(96 * MIB) {
        return;
    }
    assert!(!imagebuf_copy_pixels(destination.pin_mut(), &source));
    let message = imagebuf_geterror(&destination, true);
    assert!(message.contains("copy pixels: "), "{message:?}");
    assert!(!imagebuf_pixels_valid(&source));
    assert!(imagebuf_pixels_valid(&destination));
    // SAFETY: the image is flat and holds numbers.
    let value = unsafe { imagebuf_getchannel(&destination, 5, 5, 0, 1, WrapMode::WrapBlack) };
    assert_eq!(value, 0.0);
}

#[test]
fn pixels_copied_from_a_file_that_cannot_be_read_are_an_error() {
    if !is_alone() {
        run_alone("child_copy_pixels");
    }
}
