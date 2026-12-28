//! What an error comes down to: `Error::kind`, and the marks the shims put in
//! the messages they write themselves.

mod common;

use std::path::Path;

use common::ScratchDir;
use oiio::{
    algo, Derivatives, Error, ErrorKind, ImageBuf, ImageCache, ImageInput, ImageOutput, ImageSpec,
    PixelFormat, Roi, TextureOptions, TextureSystem,
};

fn small_spec() -> ImageSpec {
    ImageSpec::new(8, 8, 3, PixelFormat::F32).unwrap()
}

fn write_small(path: &Path) {
    let mut output = ImageOutput::create(path, &small_spec()).unwrap();
    output.write_image(&vec![0.5_f32; 8 * 8 * 3]).unwrap();
    output.close().unwrap();
}

/// Every way of reading `path`, by the name of the call.
fn read_every_way(path: &Path) -> Vec<(&'static str, Error)> {
    let cache = ImageCache::new().unwrap();
    let textures = TextureSystem::new().unwrap();
    let roi = Roi::new(0..8, 0..8, 0..1, 0..3).unwrap();
    let mut pixels = vec![0.0_f32; 8 * 8 * 3];
    let mut sample = [0.0_f32; 3];
    vec![
        ("ImageInput", ImageInput::from_path(path).map(drop)),
        (
            "ImageBuf",
            ImageBuf::from_path(path).and_then(|mut image| image.read()),
        ),
        ("cache handle", cache.handle(path).map(drop)),
        ("cache spec", cache.image_spec(path).map(drop)),
        (
            "cache pixels",
            cache.get_pixels_into(path, roi, &mut pixels),
        ),
        ("cache count", cache.subimage_count(path).map(drop)),
        ("cache format", cache.file_format(path).map(drop)),
        ("texture handle", textures.handle(path).map(drop)),
        ("texture size", textures.resolution(path).map(drop)),
        (
            "texture",
            textures.texture(
                path,
                &TextureOptions::default(),
                0.5,
                0.5,
                Derivatives::point(),
                &mut sample,
            ),
        ),
    ]
    .into_iter()
    .map(|(call, result)| (call, result.expect_err(call)))
    .collect()
}

fn assert_every_kind(path: &Path, kind: ErrorKind) {
    for (call, error) in read_every_way(path) {
        assert_eq!(error.kind(), kind, "{call}: {error:?}");
    }
}

#[test]
fn a_missing_file_is_not_found_whoever_reads_it() {
    let scratch = ScratchDir::new("kindmissing");
    assert_every_kind(&scratch.file("missing.exr"), ErrorKind::NotFound);
    assert_every_kind(
        &scratch.file("no-such-folder").join("missing.tif"),
        ErrorKind::NotFound,
    );
}

/// A UDIM pattern names files of other names, so nothing is known from there
/// being no file of its own.
#[test]
fn a_udim_pattern_is_not_reported_as_a_missing_file() {
    let scratch = ScratchDir::new("kindudim");
    let error = ImageInput::from_path(&scratch.file("tile.<UDIM>.exr"))
        .map(drop)
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Other, "{error:?}");
}

#[test]
fn a_folder_cannot_be_read_as_a_file() {
    let scratch = ScratchDir::new("kindfolder");
    let folder = scratch.file("folder.exr");
    std::fs::create_dir(&folder).unwrap();
    assert_every_kind(&folder, ErrorKind::Io);
}

#[test]
fn a_damaged_file_holds_invalid_data() {
    let scratch = ScratchDir::new("kinddamaged");
    let whole = scratch.file("whole.exr");
    write_small(&whole);
    let bytes = std::fs::read(&whole).unwrap();

    let garbage = scratch.file("garbage.tif");
    std::fs::write(&garbage, b"this is not a picture of anything at all").unwrap();
    assert_every_kind(&garbage, ErrorKind::InvalidData);

    // The header is whole, so it opens; the pixels are not there.
    let cut = scratch.file("cut.exr");
    std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
    let mut pixels = vec![0.0_f32; 8 * 8 * 3];
    let error = ImageInput::from_path(&cut)
        .and_then(|mut input| input.read_image_into(&mut pixels))
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error:?}");

    let error = ImageInput::from_memory("garbage.exr", vec![7; 64])
        .map(drop)
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error:?}");
}

#[test]
fn a_format_nobody_reads_or_writes_is_unsupported() {
    let scratch = ScratchDir::new("kindunsupported");
    let unknown = scratch.file("notes.nosuchformat");
    std::fs::write(&unknown, b"some notes").unwrap();
    let error = ImageInput::from_path(&unknown).map(drop).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Unsupported, "{error:?}");

    let error = ImageOutput::create(&unknown, &small_spec())
        .map(drop)
        .unwrap_err();
    assert!(matches!(error, Error::CreateImage { .. }), "{error:?}");
    assert_eq!(error.kind(), ErrorKind::Unsupported, "{error:?}");
}

#[test]
fn writing_into_a_missing_folder_is_not_found() {
    let scratch = ScratchDir::new("kindnofolder");
    let path = scratch.file("no-such-folder").join("image.exr");
    let error = ImageOutput::create(&path, &small_spec())
        .map(drop)
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotFound, "{error:?}");
}

#[test]
fn a_wrong_argument_is_named() {
    let mut image = ImageBuf::new(&small_spec()).unwrap();
    let error = image.set_orientation(9).unwrap_err();
    assert!(
        matches!(
            error,
            Error::InvalidArgument {
                name: "orientation",
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(error.kind(), ErrorKind::InvalidArgument);
}

/// What the shims refuse carries a mark that becomes the kind and is not in
/// the text.
#[test]
fn a_refusal_says_so_without_showing_its_mark() {
    // OpenImageIO keeps the whole median window on the thread's stack.
    let image = ImageBuf::new(&small_spec()).unwrap();
    let mut filtered = ImageBuf::empty().unwrap();
    let error = algo::median_filter(&mut filtered, &image, 4001, None, None).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Refused, "{error:?}");
    let text = error.to_string();
    assert!(text.starts_with("median_filter failed: "), "{text}");
    assert!(!text.contains("oiio-bind"), "{text}");
    assert!(!text.contains("median_filter: "), "{text}");

    let deep = ImageBuf::new(
        &ImageSpec::new(4, 4, 2, PixelFormat::F32)
            .unwrap()
            .with_channel_names(["A", "Z"])
            .unwrap()
            .as_deep(),
    )
    .unwrap();
    let error = algo::pixel_stats(&deep, None).map(drop).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Unsupported, "{error:?}");
    assert!(!error.to_string().contains("oiio-bind"), "{error}");
}

/// The marks are written down twice, once for each language.
#[test]
fn the_marks_are_the_same_in_both_languages() {
    let header = include_str!("../oiio-sys/src/ffi_failure.h");
    for (name, mark) in [
        ("OIIO_BIND_REFUSED", oiio_sys::failure::REFUSED),
        ("OIIO_BIND_INVALID", oiio_sys::failure::INVALID_ARGUMENT),
        ("OIIO_BIND_UNSUPPORTED", oiio_sys::failure::UNSUPPORTED),
        ("OIIO_BIND_NO_MEMORY", oiio_sys::failure::OUT_OF_MEMORY),
    ] {
        let defined = header
            .lines()
            .filter_map(|line| line.strip_prefix("#define ")?.split_once(' '))
            .find_map(|(macro_name, value)| (macro_name == name).then(|| value.trim()));
        assert_eq!(defined, Some(format!("\"{mark}\"").as_str()), "{name}");
    }
}
