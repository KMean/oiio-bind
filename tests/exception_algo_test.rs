//! An exception thrown inside an `ImageBufAlgo` shim comes back as an error
//! instead of ending the process.
//!
//! As in `exception_boundary_test.rs`, the exceptions are real ones: each
//! child process limits its own memory and then makes calls that need more
//! than is left. Most images are small enough for OpenImageIO to work on the
//! calling thread, since it drops an exception thrown in its thread pool.

mod common;

use std::path::Path;

use common::child::{is_alone, limit_memory, run_alone};
use common::{write_image, ScratchDir};
use oiio::algo::{
    self, ChannelSource, FitMode, MosaicPattern, Noise, NonFiniteFix, OcioOptions, Operand,
};
use oiio::{
    make_texture, make_texture_from_buffer, ErrorKind, ImageBuf, ImageSpec, PixelFormat, Result,
    Roi, TextureConfig, TextureMode, WrapMode,
};

const MIB: usize = 1 << 20;

fn image(width: u32, height: u32, channels: u32, value: f32) -> ImageBuf {
    let spec = ImageSpec::new(width, height, channels, PixelFormat::F32).unwrap();
    let mut image = ImageBuf::new(&spec).unwrap();
    algo::fill(&mut image, &[value], None).unwrap();
    image
}

/// The call failed, and its error names the call and says why.
fn assert_caught<T>(result: Result<T>, reason: &str) {
    let Err(error) = result else {
        panic!("a call with no room for its buffers succeeded, expected {reason:?}");
    };
    assert!(
        error.to_string().contains(reason),
        "expected {reason:?} in: {error}"
    );
    assert_eq!(error.kind(), ErrorKind::OutOfMemory, "{error}");
}

/// A result there is no room for is not left on its destination without the
/// pixels, which the next access would go looking for. Before 3.2.2 OpenImageIO
/// goes on without the pixels and crashes before the call returns.
#[test]
fn child_result_without_room() {
    if !is_alone() {
        return;
    }
    if !common::released_on_3_2_from(2) {
        eprintln!("skipping: this OpenImageIO crashes in the call");
        return;
    }
    let small = image(64, 64, 4, 0.5);
    let large = ImageBuf::new(&ImageSpec::new(4096, 4096, 1, PixelFormat::U8).unwrap()).unwrap();
    let roi = Roi::new(0..8192, 0..8192, 0..1, 0..4).unwrap();
    type Call = fn(&mut ImageBuf, &ImageBuf, &ImageBuf, Roi) -> Result<()>;
    let calls: [(&str, Call); 4] = [
        ("resample", |d, s, _, roi| {
            algo::resample(d, s, false, Some(roi))
        }),
        ("resize", |d, s, _, roi| {
            algo::resize(d, s, None, None, Some(roi))
        }),
        ("crop", |d, s, _, roi| algo::crop(d, s, Some(roi))),
        ("add", |d, _, l, _| algo::add(d, l, l, None)),
    ];
    if !limit_memory(12 * MIB) {
        return;
    }
    for (name, call) in calls {
        let mut result = ImageBuf::empty().unwrap();
        assert!(call(&mut result, &small, &large, roi).is_err(), "{name}");
        assert!(!result.is_initialized(), "{name}");
        let mut pixel = [1.0; 4];
        if result
            .pixel_at_into(3, 3, WrapMode::Black, &mut pixel)
            .is_ok()
        {
            assert_eq!(pixel, [0.0; 4], "{name}");
        }
        assert!(result.set_pixel_at(3, 3, &[1.0; 4]).is_err(), "{name}");
    }
}

#[test]
fn a_result_that_cannot_be_allocated_leaves_an_empty_image() {
    if !is_alone() {
        run_alone("child_result_without_room");
    }
}

/// These do not notice on 3.2.2 and later either, and ended the process. The shims ask for
/// the memory first, whatever the version.
#[test]
fn child_unchecked_result_without_room() {
    if !is_alone() {
        return;
    }
    let one = image(2048, 2048, 1, 0.5);
    let two = image(2048, 2048, 2, 0.5);
    type Call = fn(&mut ImageBuf, &ImageBuf, &ImageBuf) -> Result<()>;
    #[rustfmt::skip]
    let calls: [(&str, Call); 13] = [
        ("transpose", |d, s, _| algo::transpose(d, s, None)),
        ("channel_append", |d, s, _| algo::channel_append(d, s, s)),
        ("copy", |d, s, _| algo::copy(d, s, None, None)),
        ("copy to half", |d, s, _| algo::copy(d, s, Some(PixelFormat::F16), None)),
        ("premult", |d, s, _| algo::premult(d, s, None)),
        ("channels", |d, s, _| algo::channels(d, s, &[ChannelSource::Channel(0)], None)),
        ("two channels", |d, _, t| {
            let swapped = [1, 0].map(ChannelSource::Channel);
            algo::channels(d, t, &swapped, None)
        }),
        ("demosaic", |d, s, _| algo::demosaic(d, s, MosaicPattern::Bayer, "linear", "RGGB", None)),
        ("ifft", |d, _, t| algo::ifft(d, t, None)),
        ("flatten", |d, s, _| algo::flatten(d, s, None)),
        ("reorient", |d, s, _| algo::reorient(d, s)),
        ("make_kernel", |_, _, _| algo::make_kernel("gaussian", 2001.0, 2001.0, true).map(drop)),
        ("compare_yee", |_, s, t| algo::compare_yee(s, t, 100.0, 45.0, None).map(drop)),
    ];
    // These check for their result, so they are given one.
    #[rustfmt::skip]
    let given: [(&str, Call); 2] = [
        ("fillholes_pushpull", |d, _, t| algo::fillholes_pushpull(d, t)),
        ("unsharp_mask", |d, _, t| algo::unsharp_mask(d, t, "median", 3.0, 1.0, 0.0, None)),
    ];
    let spec = ImageSpec::new(2048, 2048, 2, PixelFormat::F32)
        .and_then(|spec| spec.with_alpha_channel(Some(1)))
        .unwrap();
    let mut with_alpha = [0.5, 0.25].map(|value| {
        let mut image = ImageBuf::new(&spec).unwrap();
        algo::fill(&mut image, &[value], None).unwrap();
        image
    });
    // There is room for some of the images fft makes of these, not for all.
    let plane = image(560, 560, 1, 0.5);
    let mut moved = image(512, 512, 1, 0.5);
    moved.set_origin([8, 8, 0]).unwrap();
    moved.set_full_window([8, 8, 0], [512, 512, 1]).unwrap();
    let mut replaced = image(16, 16, 1, 0.25);
    if !limit_memory(6 * MIB) {
        return;
    }
    for source in [&plane, &moved] {
        let mut result = ImageBuf::empty().unwrap();
        assert_caught(
            algo::fft(&mut result, source, None),
            "fft failed: OpenImageIO could not allocate",
        );
        assert!(!result.is_initialized());
    }
    let [source, result] = &mut with_alpha;
    for (name, call) in given {
        assert_caught(call(result, &one, source), "could not allocate");
        let kept = result.channel_at(3, 3, 0, WrapMode::Black).unwrap();
        assert_eq!(kept, 0.25, "{name}");
    }
    for (name, call) in calls {
        let mut result = ImageBuf::empty().unwrap();
        let returned = call(&mut result, &one, &two);
        assert!(returned.is_err(), "{name} succeeded");
        assert_caught(returned, "could not allocate");
        assert!(!result.is_initialized(), "{name}");
    }
    let first = [ChannelSource::Channel(0)];
    assert_caught(
        algo::channels(&mut replaced, &one, &first, None),
        "could not allocate",
    );
    let small = image(16, 16, 1, 0.75);
    algo::channels(&mut replaced, &small, &first, None).unwrap();
    assert_eq!(replaced.channel_at(3, 3, 0, WrapMode::Black).unwrap(), 0.75);
}

#[test]
fn a_result_openimageio_does_not_check_for_is_an_error() {
    if !is_alone() {
        run_alone("child_unchecked_result_without_room");
    }
}

/// 2^24 bins are 128 MiB of counts, and the reason comes back through the
/// shim's `error` parameter.
#[test]
fn child_histogram() {
    if !is_alone() {
        return;
    }
    let small = image(4, 4, 1, 0.5);
    if !limit_memory(64 * MIB) {
        return;
    }
    assert_caught(
        algo::histogram(&small, 0, 1 << 24, 0.0..1.0, false, None),
        "histogram failed: ",
    );
    let counts = algo::histogram(&small, 0, 2, 0.0..1.0, false, None).unwrap();
    assert_eq!(counts.iter().sum::<u64>(), 16);
}

#[test]
fn a_histogram_that_cannot_be_allocated_is_an_error() {
    if !is_alone() {
        run_alone("child_histogram");
    }
}

/// Reducing 2^20 columns to 512 takes some 12000 taps for each of them, about
/// 24 MiB of weights. The reason comes back on the destination.
#[test]
fn child_resize() {
    if !is_alone() {
        return;
    }
    let wide = image(1 << 20, 1, 1, 0.5);
    let mut narrow = image(512, 1, 1, 0.0);
    if !limit_memory(12 * MIB) {
        return;
    }
    assert_caught(
        algo::resize(&mut narrow, &wide, None, None, None),
        "resize failed: ",
    );
    algo::fill(&mut narrow, &[0.25], None).unwrap();
    assert_eq!(narrow.channel_at(3, 0, 0, WrapMode::Black).unwrap(), 0.25);
}

#[test]
fn a_resize_whose_filter_weights_cannot_be_allocated_is_an_error() {
    if !is_alone() {
        run_alone("child_resize");
    }
}

/// Channels of the source, the reason expected, and a call reading its second
/// argument. The first is an empty destination, the third a 16 by 16 float
/// image of 0.5 with as many channels as the source.
type Reading = (
    u32,
    &'static str,
    fn(&mut ImageBuf, &ImageBuf, &ImageBuf) -> Result<()>,
);

#[rustfmt::skip]
const READING: &[Reading] = &[
    // The reason comes back in the structure returned.
    (4, "pixel_stats", |_, s, _| algo::pixel_stats(s, None).map(drop)),
    // In the error parameter.
    (4, "histogram", |_, s, _| algo::histogram(s, 0, 2, 0.0..1.0, false, None).map(drop)),
    (4, "constant_color", |_, s, _| algo::constant_color(s, 0.0, None).map(drop)),
    (4, "is_constant_channel", |_, s, _| algo::is_constant_channel(s, 0, 0.0, 0.0, None).map(drop)),
    (4, "is_monochrome", |_, s, _| algo::is_monochrome(s, 0.0, None).map(drop)),
    (4, "nonzero_region", |_, s, _| algo::nonzero_region(s, None).map(drop)),
    (4, "pixel_hash_sha1", |_, s, _| algo::pixel_hash_sha1(s, "", None).map(drop)),
    (4, "compare", |_, s, f| algo::compare(s, f, 0.0, 0.0, None).map(drop)),
    (4, "compare_yee", |_, s, f| algo::compare_yee(s, f, 100.0, 45.0, None).map(drop)),
    (4, "color_count", |_, s, _| algo::color_count(s, &[0.5; 4], &[], None).map(drop)),
    (4, "color_range_check", |_, s, _| algo::color_range_check(s, &[0.0], &[1.0], None).map(drop)),
    (4, "circular_shift", |d, s, _| algo::circular_shift(d, s, [1, 1, 0], None)),
    (4, "normalize", |d, s, _| algo::normalize(d, s, 0.5, 0.5, 1.0, None)),
    (1, "demosaic", |d, s, _| algo::demosaic(d, s, MosaicPattern::Bayer, "linear", "RGGB", None)),
    // On the destination.
    (4, "add", |d, s, f| algo::add(d, s, f, None)),
    (4, "add_constant", |d, s, _| algo::add_constant(d, s, &[1.0], None)),
    (4, "sub", |d, s, f| algo::sub(d, s, f, None)),
    (4, "sub_constant", |d, s, _| algo::sub_constant(d, s, &[1.0], None)),
    (4, "mul", |d, s, f| algo::mul(d, s, f, None)),
    (4, "mul_constant", |d, s, _| algo::mul_constant(d, s, &[1.0], None)),
    (4, "div", |d, s, f| algo::div(d, s, f, None)),
    (4, "div_constant", |d, s, _| algo::div_constant(d, s, &[1.0], None)),
    (4, "min", |d, s, f| algo::min(d, s, Operand::Image(f), None)),
    (4, "min", |d, s, _| algo::min(d, s, Operand::Constant(&[1.0]), None)),
    (4, "max", |d, s, f| algo::max(d, s, Operand::Image(f), None)),
    (4, "max", |d, s, _| algo::max(d, s, Operand::Constant(&[1.0]), None)),
    (4, "mad", |d, s, f| algo::mad(d, s, Operand::Image(f), Operand::Image(f), None)),
    (4, "mad", |d, s, f| algo::mad(d, s, Operand::Image(f), Operand::Constant(&[1.0]), None)),
    (4, "mad", |d, s, f| algo::mad(d, s, Operand::Constant(&[1.0]), Operand::Image(f), None)),
    (4, "mad", |d, s, _| algo::mad(d, s, Operand::Constant(&[1.0]), Operand::Constant(&[1.0]), None)),
    (4, "abs", |d, s, _| algo::abs(d, s, None)),
    (4, "absdiff", |d, s, f| algo::absdiff(d, s, f, None)),
    (4, "invert", |d, s, _| algo::invert(d, s, None)),
    (4, "pow", |d, s, _| algo::pow(d, s, &[2.0], None)),
    (4, "clamp", |d, s, _| algo::clamp(d, s, &[0.0], &[1.0], false, None)),
    (4, "contrast_remap", |d, s, _| algo::contrast_remap(d, s, &Default::default(), None)),
    (4, "saturate", |d, s, _| algo::saturate(d, s, 0.5, 0, None)),
    (1, "scale", |d, s, f| algo::scale(d, s, f, None)),
    (4, "copy", |d, s, _| algo::copy(d, s, None, None)),
    (4, "crop", |d, s, _| algo::crop(d, s, None)),
    (4, "cut", |d, s, _| algo::cut(d, s, None)),
    (4, "paste", |d, s, _| algo::paste(d, [0, 0, 0], 0, s, None)),
    (4, "flip", |d, s, _| algo::flip(d, s, None)),
    (4, "flop", |d, s, _| algo::flop(d, s, None)),
    (4, "transpose", |d, s, _| algo::transpose(d, s, None)),
    (4, "rotate_90", |d, s, _| algo::rotate_90(d, s, None)),
    (4, "rotate_180", |d, s, _| algo::rotate_180(d, s, None)),
    (4, "rotate_270", |d, s, _| algo::rotate_270(d, s, None)),
    (4, "reorient", |d, s, _| algo::reorient(d, s)),
    (4, "rotate", |d, s, _| algo::rotate(d, s, 0.5, None, &Default::default(), None)),
    (4, "warp", |d, s, _| algo::warp(d, s, &IDENTITY, &Default::default(), None)),
    (4, "st_warp", |d, s, f| algo::st_warp(d, s, f, [0, 1], [false; 2], &Default::default(), None)),
    (4, "resize", |d, s, _| algo::resize(d, s, None, None, None)),
    (4, "resample", |d, s, _| algo::resample(d, s, true, None)),
    (4, "fit", |d, s, _| algo::fit(d, s, None, None, FitMode::Letterbox, false, None)),
    (4, "over", |d, s, f| algo::over(d, s, f, None)),
    (4, "premult", |d, s, _| algo::premult(d, s, None)),
    (4, "unpremult", |d, s, _| algo::unpremult(d, s, None)),
    (4, "repremult", |d, s, _| algo::repremult(d, s, None)),
    // Without an alpha channel these are a copy, and still say what was asked.
    (3, "premult", |d, s, _| algo::premult(d, s, None)),
    (3, "unpremult", |d, s, _| algo::unpremult(d, s, None)),
    (4, "fix_non_finite", |d, s, _| algo::fix_non_finite(d, s, NonFiniteFix::Black, None).map(drop)),
    (4, "rangecompress", |d, s, _| algo::rangecompress(d, s, false, None)),
    (4, "rangeexpand", |d, s, _| algo::rangeexpand(d, s, false, None)),
    (4, "channels", |d, s, _| algo::channels(d, s, &[ChannelSource::Channel(0)], None)),
    (4, "channel_sum", |d, s, _| algo::channel_sum(d, s, &[1.0; 4], None)),
    (4, "channel_append", |d, s, f| algo::channel_append(d, s, f)),
    (4, "maxchan", |d, s, _| algo::maxchan(d, s, None)),
    (4, "minchan", |d, s, _| algo::minchan(d, s, None)),
    (4, "color_map", |d, s, _| algo::color_map(d, s, Some(0), 2, 1, &[0.0, 1.0], None)),
    (4, "color_map_named", |d, s, _| algo::color_map_named(d, s, Some(0), "inferno", None)),
    (4, "color_matrix_transform", |d, s, _| algo::color_matrix_transform(d, s, &[1.0; 16], false, None)),
    (4, "color_convert", |d, s, _| algo::color_convert(d, s, "sRGB", "linear", &algo::OcioOptions::default().with_unpremult(false), None)),
    (4, "convolve", |d, s, f| algo::convolve(d, f, s, true, None)),
    (4, "laplacian", |d, s, _| algo::laplacian(d, s, None)),
    (4, "unsharp_mask", |d, s, _| algo::unsharp_mask(d, s, "gaussian", 3.0, 1.0, 0.0, None)),
    (4, "median_filter", |d, s, _| algo::median_filter(d, s, 3, None, None)),
    (4, "dilate", |d, s, _| algo::dilate(d, s, 3, None, None)),
    (4, "erode", |d, s, _| algo::erode(d, s, 3, None, None)),
    (4, "fft", |d, s, _| algo::fft(d, s, None)),
    (2, "ifft", |d, s, _| algo::ifft(d, s, None)),
    (2, "polar_to_complex", |d, s, _| algo::polar_to_complex(d, s, None)),
    (2, "complex_to_polar", |d, s, _| algo::complex_to_polar(d, s, None)),
    (4, "fillholes_pushpull", |d, s, _| algo::fillholes_pushpull(d, s)),
    (4, "flatten", |d, s, _| algo::flatten(d, s, None)),
    (4, "deepen", |d, s, _| algo::deepen(d, s, 1.0, None)),
];

/// The same for calls that write into a buffer whose file is not read yet.
type Writing = (&'static str, fn(&mut ImageBuf) -> Result<()>);

#[rustfmt::skip]
const WRITING: &[Writing] = &[
    ("zero", |d| algo::zero(d, None)),
    ("fill", |d| algo::fill(d, &[1.0], None)),
    ("fill_gradient", |d| algo::fill_gradient(d, &[1.0], &[0.0], None)),
    ("fill_corners", |d| algo::fill_corners(d, &[1.0], &[0.0], &[1.0], &[0.0], None)),
    ("checker", |d| algo::checker(d, [2, 2, 1], &[1.0], &[0.0], [0; 3], None)),
    ("noise", |d| algo::noise(d, Noise::Uniform { min: 0.0, max: 1.0 }, false, 1, None)),
    ("render_point", |d| algo::render_point(d, 1, 1, &[1.0], None)),
    ("render_line", |d| algo::render_line(d, [1, 1], [2, 2], &[1.0], false, None)),
    ("render_box", |d| algo::render_box(d, [1, 1], [2, 2], &[1.0], true, None)),
];

const IDENTITY: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

/// OpenImageIO reads the file of a buffer in the first operation that needs
/// its pixels. These files hold 16 by 16 pixels in one tile of 4096 by 4096,
/// so the pixels fit and the buffer for the tile does not. Each call is made
/// twice, because the second finds what the first left behind: pixels that were
/// allocated and never filled.
#[test]
fn child_unreadable_file() {
    if !is_alone() {
        return;
    }
    let scratch = ScratchDir::new("exceptionalgo");
    let paths = [1, 2, 3, 4].map(|channels| {
        let path = scratch.file(&format!("tile{channels}.tif"));
        let spec = ImageSpec::new(16, 16, channels, PixelFormat::U8)
            .and_then(|spec| spec.with_tile_size([4096, 4096, 1]))
            .unwrap();
        let pixels = vec![200_u8; 16 * 16 * channels as usize];
        write_image(&path, &spec, &pixels).unwrap();
        path
    });
    let open = |channels: u32| ImageBuf::from_path(&paths[channels as usize - 1]).unwrap();
    let floats = [1, 2, 3, 4].map(|channels| image(16, 16, channels, 0.5));
    let mut reading: Vec<(ImageBuf, ImageBuf)> = READING
        .iter()
        .map(|(channels, ..)| (ImageBuf::empty().unwrap(), open(*channels)))
        .collect();
    let mut writing: Vec<ImageBuf> = WRITING.iter().map(|_| open(4)).collect();
    let texture = scratch.file("texture.tx");
    let config = TextureConfig::default();
    let input = open(4);

    // The smallest tile, of one channel, is 16 MiB.
    if !limit_memory(12 * MIB) {
        return;
    }
    for ((channels, reason, call), (dst, src)) in READING.iter().zip(&mut reading) {
        for _ in 0..2 {
            let result = call(dst, src, &floats[*channels as usize - 1]);
            assert_caught(result, &format!("{reason} failed: "));
            assert!(!src.pixels_valid(), "{reason} left unread pixels");
        }
    }
    for ((reason, call), dst) in WRITING.iter().zip(&mut writing) {
        for _ in 0..2 {
            assert_caught(call(dst), &format!("{reason} failed: "));
            assert!(!dst.pixels_valid(), "{reason} left unread pixels");
        }
    }
    for _ in 0..2 {
        assert_caught(
            make_texture_from_buffer(TextureMode::Texture, &input, &texture, &config),
            "make_texture_from_buffer failed: ",
        );
        assert!(!input.pixels_valid(), "make_texture left unread pixels");
    }
    assert_caught(
        make_texture(TextureMode::Texture, &paths[3], &texture, &config),
        "make_texture failed: ",
    );

    let mut result = ImageBuf::empty().unwrap();
    algo::flip(&mut result, &floats[3], None).unwrap();
    assert_eq!(result.channel_at(0, 0, 0, WrapMode::Black).unwrap(), 0.5);
}

#[test]
fn a_file_that_cannot_be_read_is_an_error() {
    if !is_alone() {
        run_alone("child_unreadable_file");
    }
}

/// OpenImageIO splits an image of this size over its thread pool, which would
/// read the file there and drop the exception. The pixels take 64 MiB, and the
/// tile they come from as much again.
#[test]
fn child_unreadable_large_file() {
    if !is_alone() {
        return;
    }
    let scratch = ScratchDir::new("exceptionalgolarge");
    let path = scratch.file("large.tif");
    let spec = ImageSpec::new(4096, 4096, 4, PixelFormat::U8)
        .and_then(|spec| spec.with_tile_size([4112, 4112, 1]))
        .unwrap();
    write_image(&path, &spec, &vec![200_u8; 64 * MIB]).unwrap();
    let source = ImageBuf::from_path(&path).unwrap();
    let mut destination = ImageBuf::from_path(&path).unwrap();
    if !limit_memory(80 * MIB) {
        return;
    }
    for _ in 0..2 {
        assert_caught(algo::pixel_stats(&source, None), "pixel_stats failed: ");
        assert!(!source.pixels_valid());
        assert_caught(algo::fill(&mut destination, &[1.0], None), "fill failed: ");
        assert!(!destination.pixels_valid());
    }
}

#[test]
fn a_large_file_that_cannot_be_read_is_an_error() {
    if !is_alone() {
        run_alone("child_unreadable_large_file");
    }
}

/// Names are copied into strings of their own before OpenImageIO sees them.
#[test]
fn child_long_names() {
    if !is_alone() {
        return;
    }
    let small = image(4, 4, 3, 0.5);
    let mut result = ImageBuf::empty().unwrap();
    let config = TextureConfig::default();
    let name = "a".repeat(256 * MIB);
    if !limit_memory(64 * MIB) {
        return;
    }
    let path = Path::new(&name);
    let options = OcioOptions::default();
    let results = [
        (
            "colorconvert: ",
            algo::color_convert(
                &mut result,
                &small,
                &name,
                "linear",
                &algo::OcioOptions::default().with_unpremult(false),
                None,
            ),
        ),
        (
            "ociolook: ",
            algo::ocio_look(&mut result, &small, &name, None, None, &options, None),
        ),
        (
            "ociodisplay: ",
            algo::ocio_display(&mut result, &small, &name, "", None, "", &options, None),
        ),
        (
            "ociofiletransform: ",
            algo::ocio_file_transform(&mut result, &small, path, &options, None),
        ),
        (
            "ocionamedtransform: ",
            algo::ocio_named_transform(&mut result, &small, &name, &options, None),
        ),
        (
            "make_texture_from_buffer failed: ",
            make_texture_from_buffer(TextureMode::Texture, &small, path, &config),
        ),
    ];
    drop(name);
    for (reason, result) in results {
        assert_caught(result, reason);
    }

    algo::copy(&mut result, &small, None, None).unwrap();
}

#[test]
fn a_name_that_cannot_be_copied_is_an_error() {
    if !is_alone() {
        run_alone("child_long_names");
    }
}
