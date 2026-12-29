//! Files that open and then cannot be read, because they are cut short or were
//! deleted in the meantime.
//!
//! OpenImageIO records such a failure on the `ImageBuf` and carries on with
//! whatever its allocation held, so each operation has to ask.

mod common;

use std::path::{Path, PathBuf};

use common::{write_image, ScratchDir};
use oiio::algo::{self, ChannelSource};
use oiio::{
    make_texture_from_buffer, AttributeValue, DeepImage, ImageBuf, ImageCache, ImageOutput,
    ImageSpec, PixelFormat, Result, Roi, TextureConfig, TextureMode, WrapMode,
};

/// Keep the first part of a file, header included.
fn cut_short(path: &Path) {
    let bytes = std::fs::read(path).unwrap();
    std::fs::write(path, &bytes[..bytes.len() * 2 / 3]).unwrap();
}

/// An uncompressed 64 by 64 float image of one channel, 0.5 all over.
fn flat_file(scratch: &ScratchDir, name: &str) -> PathBuf {
    let path = scratch.file(name);
    let spec = ImageSpec::new(64, 64, 1, PixelFormat::F32)
        .unwrap()
        .with_attribute("compression", "none");
    write_image(&path, &spec, &[0.5_f32; 64 * 64]).unwrap();
    path
}

fn deep_spec() -> ImageSpec {
    ImageSpec::new(32, 32, 3, PixelFormat::F32)
        .and_then(|spec| spec.with_channel_names(["R", "A", "Z"]))
        .unwrap()
        .as_deep()
}

/// Two samples in every pixel, 1.0 and 2.0 deep.
fn deep_file(scratch: &ScratchDir, name: &str) -> PathBuf {
    let mut deep = DeepImage::new(&deep_spec()).unwrap();
    for y in 0..32 {
        for x in 0..32 {
            deep.set_sample_count(x, y, 2).unwrap();
        }
    }
    for y in 0..32 {
        for x in 0..32 {
            for sample in 0..2 {
                // Varied, so that the file has something to be cut out of.
                let red = (x * 37 + y * 101 + sample as i32) as f32 / 977.0;
                deep.set_value(x, y, 0, sample, red).unwrap();
                deep.set_value(x, y, 1, sample, 0.25).unwrap();
                deep.set_value(x, y, 2, sample, 1.0 + sample as f32)
                    .unwrap();
            }
        }
    }
    let path = scratch.file(name);
    let mut output = ImageOutput::create(&path, &deep_spec()).unwrap();
    output.write_deep_image(&deep).unwrap();
    output.close().unwrap();
    path
}

type Call = (&'static str, fn(&mut ImageBuf, &ImageBuf) -> Result<()>);

#[test]
fn an_operation_on_a_file_that_is_cut_short_is_an_error() {
    let scratch = ScratchDir::new("cutshort");
    let flat = flat_file(&scratch, "flat.exr");
    let deep = deep_file(&scratch, "deep.exr");
    cut_short(&flat);
    cut_short(&deep);
    const FLAT: &[Call] = &[
        ("flip", |d, s| algo::flip(d, s, None)),
        ("copy", |d, s| algo::copy(d, s, None, None)),
        ("crop", |d, s| algo::crop(d, s, None)),
        ("cut", |d, s| algo::cut(d, s, None)),
        ("add_constant", |d, s| {
            algo::add_constant(d, s, &[1.0], None)
        }),
        ("resize", |d, s| algo::resize(d, s, None, None, None)),
        ("pixel_stats", |_, s| algo::pixel_stats(s, None).map(drop)),
        ("constant_color", |_, s| {
            algo::constant_color(s, 0.0, None).map(drop)
        }),
    ];
    const DEEP: &[Call] = &[
        ("flatten", |d, s| algo::flatten(d, s, None)),
        ("deep_merge", |d, s| algo::deep_merge(d, s, s, false, None)),
        ("copy", |d, s| algo::copy(d, s, None, None)),
        ("crop", |d, s| algo::crop(d, s, None)),
        ("nonzero_region", |_, s| {
            algo::nonzero_region(s, None).map(drop)
        }),
    ];
    for (path, calls) in [(&flat, FLAT), (&deep, DEEP)] {
        for (name, call) in calls {
            let source = ImageBuf::from_path(path).unwrap();
            let mut result = ImageBuf::empty().unwrap();
            // Twice, because the second finds what the first left behind.
            for _ in 0..2 {
                let error = call(&mut result, &source).expect_err(name);
                assert!(
                    error.to_string().contains("could not be read"),
                    "{name}: {error}"
                );
            }
        }
        let mut source = ImageBuf::from_path(path).unwrap();
        assert!(source.write(scratch.file("copy.exr")).is_err());
        let mut source = ImageBuf::from_path(path).unwrap();
        let written = source.write_as(scratch.file("copy.exr"), Some(PixelFormat::F16));
        assert!(written.is_err());
    }
    let source = ImageBuf::from_path(&flat).unwrap();
    let texture = make_texture_from_buffer(
        TextureMode::Texture,
        &source,
        scratch.file("flat.tx"),
        &TextureConfig::default(),
    );
    assert!(texture.is_err());
}

#[test]
fn pixels_stored_over_a_file_that_is_cut_short_are_an_error() {
    let scratch = ScratchDir::new("cutshortstore");
    let path = flat_file(&scratch, "flat.exr");
    cut_short(&path);
    let mut image = ImageBuf::from_path(&path).unwrap();
    let roi = Roi::new(0..2, 0..2, 0..1, 0..1).unwrap();
    assert!(image.set_pixels(roi, &[0.25_f32; 4]).is_err());

    let path = deep_file(&scratch, "deep.exr");
    cut_short(&path);
    let mut image = ImageBuf::from_path(&path).unwrap();
    assert!(image.set_deep_sample_count(1, 1, 5).is_err());
    assert!(image.set_deep_value(1, 1, 0, 0, 1.0).is_err());
}

/// The first access reads the file, which replaced what had just been stored.
#[test]
fn a_sample_count_set_before_the_file_is_read_stays() {
    let scratch = ScratchDir::new("deepcount");
    let path = deep_file(&scratch, "deep.exr");
    let mut image = ImageBuf::from_path(&path).unwrap();
    image.set_deep_sample_count(1, 1, 5).unwrap();
    assert_eq!(image.deep_sample_count(1, 1), 5);
    assert_eq!(image.deep_sample_count(2, 1), 2);
}

#[test]
fn a_second_read_that_fails_keeps_the_deep_samples() {
    let scratch = ScratchDir::new("deepreread");
    let path = deep_file(&scratch, "deep.exr");
    let mut image = ImageBuf::from_path(&path).unwrap();
    image.read().unwrap();
    image.set_deep_value(1, 1, 0, 1, 7.0).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(image.read_at(0, 0, Some(PixelFormat::F16)).is_err());
    assert_eq!(image.deep_sample_count(1, 1), 2);
    assert_eq!(image.deep_value(1, 1, 0, 1).unwrap(), 7.0);
}

/// OpenImageIO marks the copy as still to be read from the file.
#[test]
fn a_deep_copy_keeps_its_samples_when_the_file_is_gone() {
    let scratch = ScratchDir::new("deepcopy");
    let path = deep_file(&scratch, "deep.exr");
    let mut image = ImageBuf::from_path(&path).unwrap();
    image.read().unwrap();
    image.set_deep_value(1, 1, 0, 1, 7.0).unwrap();
    let mut copy = ImageBuf::empty().unwrap();
    algo::reorient(&mut copy, &image).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(copy.deep_sample_count(1, 1), 2);
    assert_eq!(copy.deep_value(1, 1, 0, 1).unwrap(), 7.0);

    let written = scratch.file("written.exr");
    copy.write(&written).unwrap();
    let written = ImageBuf::from_path(&written).unwrap();
    assert_eq!(written.deep_sample_count(1, 1), 2);
    assert_eq!(written.deep_value(1, 1, 0, 1).unwrap(), 7.0);
}

/// An unread deep image with every part of its description changed that a read
/// used to put back.
fn edited(path: &Path) -> ImageBuf {
    let mut image = ImageBuf::from_path(path).unwrap();
    image.set_orientation(3).unwrap();
    image.set_full_window([1, 2, 0], [100, 90, 1]).unwrap();
    image.set_origin([5, 6, 0]).unwrap();
    image
}

fn assert_edited(image: &ImageBuf, what: &str) {
    let spec = image.spec().unwrap();
    assert_eq!(spec.origin(), [5, 6, 0], "{what}");
    assert_eq!(spec.full_origin(), [1, 2, 0], "{what}");
    assert_eq!(spec.full_dimensions(), [100, 90, 1], "{what}");
    let orientation = spec.attribute("Orientation");
    assert_eq!(orientation, Some(&AttributeValue::Int(3)), "{what}");
}

#[test]
fn changes_to_a_deep_image_survive_the_read_of_its_file() {
    let scratch = ScratchDir::new("deepedits");
    let path = deep_file(&scratch, "deep.exr");
    const CALLS: &[Call] = &[
        ("copy", |d, s| algo::copy(d, s, None, None)),
        ("crop", |d, s| algo::crop(d, s, None)),
        ("mul_constant", |d, s| {
            algo::mul_constant(d, s, &[1.0], None)
        }),
        ("channels", |d, s| {
            let every = [0, 1, 2].map(ChannelSource::Channel);
            algo::channels(d, s, &every, None)
        }),
    ];
    for (name, call) in CALLS {
        let source = edited(&path);
        let mut result = ImageBuf::empty().unwrap();
        call(&mut result, &source).unwrap();
        assert_edited(&source, name);
        assert_edited(&result, name);
        assert_eq!(result.deep_sample_count(5, 6), 2, "{name}");
    }

    let source = edited(&path);
    let region = algo::nonzero_region(&source, None).unwrap().unwrap();
    assert_eq!((region.x().start, region.y().start), (5, 6));
    // Refused for a deep image, which changes nothing either.
    assert!(algo::histogram(&source, 0, 2, 0.0..1.0, false, None).is_err());
    assert_edited(&source, "histogram");

    let source = edited(&path);
    assert_eq!(source.deep_sample_count(5, 6), 2);
    assert_edited(&source, "deep_sample_count");
    let mut source = edited(&path);
    source.read().unwrap();
    assert_edited(&source, "read");
}

#[test]
fn a_deep_image_keeps_its_description_when_its_file_cannot_be_read() {
    let scratch = ScratchDir::new("deepheader");
    let damaged = deep_file(&scratch, "damaged.exr");
    cut_short(&damaged);
    let deleted = deep_file(&scratch, "deleted.exr");
    let mut images = [edited(&damaged), edited(&deleted)];
    std::fs::remove_file(&deleted).unwrap();
    for image in &mut images {
        assert_eq!(image.deep_sample_count(5, 6), 0);
        assert!(image.is_deep());
        assert_edited(image, "deep_sample_count");
        assert!(image.read().is_err());
        assert!(image.is_deep());
        assert_edited(image, "read");
    }
}

/// Every access tries the file again, and says the same each time.
#[test]
fn the_reason_a_file_cannot_be_read_does_not_pile_up() {
    let scratch = ScratchDir::new("deepreason");
    let path = deep_file(&scratch, "deep.exr");
    let mut image = ImageBuf::from_path(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    // These have no error to return, and leave it on the image.
    for _ in 0..4 {
        assert_eq!(image.deep_sample_count(1, 1), 0);
    }
    let mut result = ImageBuf::empty().unwrap();
    algo::flatten(&mut result, &image, None).unwrap_err();
    let error = image.write(scratch.file("copy.exr")).unwrap_err();
    let error = error.to_string();
    assert_eq!(error.matches("Could not open").count(), 1, "{error}");
}

/// These replace their destination without looking at it, so it does not matter
/// that the file it is attached to is gone.
#[test]
fn a_destination_that_is_replaced_is_not_read() {
    let scratch = ScratchDir::new("unuseddestination");
    let mut source = ImageBuf::new(&ImageSpec::new(4, 4, 3, PixelFormat::F32).unwrap()).unwrap();
    algo::fill(&mut source, &[0.5], None).unwrap();
    const CALLS: &[Call] = &[
        ("crop", |d, s| algo::crop(d, s, None)),
        ("cut", |d, s| algo::cut(d, s, None)),
        ("channels", |d, s| {
            algo::channels(d, s, &[ChannelSource::Channel(0)], None)
        }),
    ];
    for (name, call) in CALLS {
        let path = flat_file(&scratch, &format!("{name}.exr"));
        let mut result = ImageBuf::from_path(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        if let Err(error) = call(&mut result, &source) {
            panic!("{name}: {error}");
        }
        assert_eq!(
            result.channel_at(1, 1, 0, WrapMode::Black).unwrap(),
            0.5,
            "{name}"
        );
    }
}

/// `algo::normalize` has an error of its own and dropped the one OpenImageIO
/// left on the destination, which the next call then reported.
#[test]
fn a_failed_normalize_gives_the_reason_and_leaves_none_behind() {
    let source = ImageBuf::new(&ImageSpec::new(4, 4, 3, PixelFormat::F32).unwrap()).unwrap();
    let mut result = ImageBuf::empty().unwrap();
    let outside = Roi::new(50..60, 50..60, 0..1, 0..3).unwrap();
    let error = algo::normalize(&mut result, &source, 0.5, 0.5, 1.0, Some(outside))
        .unwrap_err()
        .to_string();
    let reason = error.trim_start_matches("normalize failed: ").trim();
    assert!(!reason.is_empty(), "{error:?}");
    assert_ne!(reason, "OpenImageIO did not provide an error message");

    let deep = ImageBuf::new(&deep_spec()).unwrap();
    let next = algo::flip(&mut result, &deep, None)
        .unwrap_err()
        .to_string();
    assert!(!next.contains(reason), "{next} repeats {reason}");
}

#[test]
fn a_tile_that_cannot_be_read_gives_the_reason() {
    let scratch = ScratchDir::new("cutshorttile");
    let path = scratch.file("tiles.exr");
    let spec = ImageSpec::new(64, 64, 1, PixelFormat::F32)
        .and_then(|spec| spec.with_tile_size([16, 16, 1]))
        .unwrap()
        .with_attribute("compression", "none");
    write_image(&path, &spec, &[0.5_f32; 64 * 64]).unwrap();
    cut_short(&path);
    let cache = ImageCache::new().unwrap();
    let error = cache
        .tile(&path, 0, 0, [60, 60, 0], 0..1)
        .map(drop)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("OpenImageIO returned no tile for that coordinate: "),
        "{error}"
    );
}

/// OpenImageIO reports a file it cannot open once, to the first call.
#[test]
fn a_handle_to_a_file_that_is_not_an_image_gives_the_reason() {
    let scratch = ScratchDir::new("nothandle");
    let path = scratch.file("missing.exr");
    let cache = ImageCache::new().unwrap();
    let error = cache.handle(&path).map(drop).unwrap_err().to_string();
    assert!(error.contains("Could not open"), "{error}");
}
