//! No channel range may end the process, whatever the images hold.
//!
//! The region's channels, the source's, a second source's and an allocated
//! destination's are four numbers that need not agree, and OpenImageIO clamps
//! them in some operations and not in others. This asks every operation for
//! every combination of a small set of them. An operation is free to refuse:
//! `Ok` and `Err` both pass, and only a crash fails.
//!
//! A crash cannot be caught, so the call being made is written to standard
//! error first when `OIIO_BIND_TRACE` is set.
//!
//! `wide_destination_test` checks what is written. This one covers the shapes
//! where nothing is: a region that starts past the source's last channel, and a
//! destination with fewer channels than the source.

use oiio::algo::{self, ContrastRemap, FitMode, NonFiniteFix, OcioOptions, Operand, WarpOptions};
use oiio::{Error, ImageBuf, ImageSpec, PixelFormat, Roi};

type Outcome = Result<(), Error>;
type Operation =
    Box<dyn Fn(&mut ImageBuf, &ImageBuf, &ImageBuf, Option<Roi>) -> Outcome + Send + Sync>;

const SIZE: i32 = 4;

/// Lets a closure stand where the boxed type is expected.
fn boxed(
    operation: impl Fn(&mut ImageBuf, &ImageBuf, &ImageBuf, Option<Roi>) -> Outcome
        + Send
        + Sync
        + 'static,
) -> Operation {
    Box::new(operation)
}

fn operations() -> Vec<(&'static str, Operation)> {
    const VALUES: [f32; 6] = [0.5; 6];
    macro_rules! operation {
        ($n:literal, $f:expr) => {
            ($n, boxed($f))
        };
    }
    let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let m4 = [
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ];
    vec![
        operation!("copy", |d, a, _, r| algo::copy(d, a, None, r)),
        operation!("copy_f16", |d, a, _, r| algo::copy(
            d,
            a,
            Some(PixelFormat::F16),
            r
        )),
        operation!("crop", |d, a, _, r| algo::crop(d, a, r)),
        operation!("cut", |d, a, _, r| algo::cut(d, a, r)),
        operation!("flip", |d, a, _, r| algo::flip(d, a, r)),
        operation!("flop", |d, a, _, r| algo::flop(d, a, r)),
        operation!("transpose", |d, a, _, r| algo::transpose(d, a, r)),
        operation!("rotate_90", |d, a, _, r| algo::rotate_90(d, a, r)),
        operation!("rotate_180", |d, a, _, r| algo::rotate_180(d, a, r)),
        operation!("rotate_270", |d, a, _, r| algo::rotate_270(d, a, r)),
        operation!("premult", |d, a, _, r| algo::premult(d, a, r)),
        operation!("unpremult", |d, a, _, r| algo::unpremult(d, a, r)),
        operation!("repremult", |d, a, _, r| algo::repremult(d, a, r)),
        operation!("invert", |d, a, _, r| algo::invert(d, a, r)),
        operation!("abs", |d, a, _, r| algo::abs(d, a, r)),
        operation!("laplacian", |d, a, _, r| algo::laplacian(d, a, r)),
        operation!("median", |d, a, _, r| algo::median_filter(d, a, 3, None, r)),
        operation!("dilate", |d, a, _, r| algo::dilate(d, a, 3, None, r)),
        operation!("erode", |d, a, _, r| algo::erode(d, a, 3, None, r)),
        operation!("fft", |d, a, _, r| algo::fft(d, a, r)),
        operation!("ifft", |d, a, _, r| algo::ifft(d, a, r)),
        operation!("polar_to_complex", |d, a, _, r| algo::polar_to_complex(
            d, a, r
        )),
        operation!("complex_to_polar", |d, a, _, r| algo::complex_to_polar(
            d, a, r
        )),
        operation!("flatten", |d, a, _, r| algo::flatten(d, a, r)),
        operation!("deepen", |d, a, _, r| algo::deepen(d, a, 1.0, r)),
        operation!("resample", |d, a, _, r| algo::resample(d, a, true, r)),
        operation!("resize", |d, a, _, r| algo::resize(d, a, None, None, r)),
        operation!("fit", |d, a, _, r| algo::fit(
            d,
            a,
            None,
            None,
            FitMode::default(),
            true,
            r
        )),
        operation!("warp", move |d, a, _, r| algo::warp(
            d,
            a,
            &id,
            &WarpOptions::default(),
            r
        )),
        operation!("rotate", |d, a, _, r| algo::rotate(
            d,
            a,
            0.7,
            None,
            &WarpOptions::default(),
            r
        )),
        operation!("st_warp", |d, a, b, r| algo::st_warp(
            d,
            a,
            b,
            [0, 1],
            [false; 2],
            &WarpOptions::default(),
            r
        )),
        operation!("unsharp", |d, a, _, r| algo::unsharp_mask(
            d, a, "gaussian", 3.0, 1.0, 0.0, r
        )),
        operation!("unsharp_median", |d, a, _, r| algo::unsharp_mask(
            d, a, "median", 3.0, 1.0, 0.0, r
        )),
        operation!("channel_sum", |d, a, _, r| algo::channel_sum(
            d, a, &[1.0; 3], r
        )),
        operation!("normalize", |d, a, _, r| algo::normalize(
            d, a, 0.0, 0.0, 1.0, r
        )),
        operation!("rangecompress", |d, a, _, r| algo::rangecompress(
            d, a, false, r
        )),
        operation!("rangecompress_luma", |d, a, _, r| algo::rangecompress(
            d, a, true, r
        )),
        operation!("rangeexpand", |d, a, _, r| algo::rangeexpand(
            d, a, false, r
        )),
        operation!("rangeexpand_luma", |d, a, _, r| algo::rangeexpand(
            d, a, true, r
        )),
        operation!("fix_box3", |d, a, _, r| algo::fix_non_finite(
            d,
            a,
            NonFiniteFix::Box3,
            r
        )
        .map(drop)),
        operation!("fix_black", |d, a, _, r| algo::fix_non_finite(
            d,
            a,
            NonFiniteFix::Black,
            r
        )
        .map(drop)),
        operation!("maxchan", |d, a, _, r| algo::maxchan(d, a, r)),
        operation!("minchan", |d, a, _, r| algo::minchan(d, a, r)),
        operation!("circular_shift", |d, a, _, r| algo::circular_shift(
            d,
            a,
            [1, 1, 0],
            r
        )),
        operation!("contrast_remap", |d, a, _, r| algo::contrast_remap(
            d,
            a,
            &ContrastRemap::default(),
            r
        )),
        operation!("saturate", |d, a, _, r| algo::saturate(d, a, 0.5, 0, r)),
        operation!("pow", |d, a, _, r| algo::pow(d, a, &VALUES, r)),
        operation!("clamp", |d, a, _, r| algo::clamp(
            d, a, &VALUES, &VALUES, true, r
        )),
        operation!("paste", |d, a, _, r| algo::paste(d, [0, 0, 0], 0, a, r)),
        operation!("paste_ch1", |d, a, _, r| algo::paste(d, [0, 0, 0], 1, a, r)),
        operation!("color_convert", |d, a, _, r| algo::color_convert(
            d,
            a,
            "linear",
            "sRGB",
            &algo::OcioOptions::default().with_unpremult(false),
            r
        )),
        operation!("color_convert_same", |d, a, _, r| algo::color_convert(
            d,
            a,
            "linear",
            "linear",
            &algo::OcioOptions::default().with_unpremult(false),
            r
        )),
        operation!("color_convert_unpremult", |d, a, _, r| algo::color_convert(
            d,
            a,
            "linear",
            "sRGB",
            &algo::OcioOptions::default().with_unpremult(true),
            r
        )),
        operation!("color_matrix", move |d, a, _, r| {
            algo::color_matrix_transform(d, a, &m4, false, r)
        }),
        operation!("ocio_named", |d, a, _, r| algo::ocio_named_transform(
            d,
            a,
            "x",
            &OcioOptions::default(),
            r
        )),
        operation!("add", algo::add),
        operation!("sub", algo::sub),
        operation!("mul", algo::mul),
        operation!("absdiff", algo::absdiff),
        operation!("scale", algo::scale),
        operation!("over", algo::over),
        operation!("zover", |d, a, b, r| algo::zover(d, a, b, false, r)),
        operation!("min", |d, a, b, r| algo::min(d, a, Operand::Image(b), r)),
        operation!("max", |d, a, b, r| algo::max(d, a, Operand::Image(b), r)),
        operation!("min_const", |d, a, _, r| algo::min(
            d,
            a,
            Operand::Constant(&VALUES),
            r
        )),
        operation!("max_const", |d, a, _, r| algo::max(
            d,
            a,
            Operand::Constant(&VALUES),
            r
        )),
        operation!("mad", |d, a, b, r| algo::mad(
            d,
            a,
            Operand::Image(b),
            Operand::Constant(&VALUES),
            r
        )),
        operation!("mad_const", |d, a, _, r| algo::mad(
            d,
            a,
            Operand::Constant(&VALUES),
            Operand::Constant(&VALUES),
            r
        )),
        operation!("mad_images", |d, a, b, r| algo::mad(
            d,
            a,
            Operand::Image(b),
            Operand::Image(b),
            r
        )),
        operation!("convolve", |d, a, b, r| algo::convolve(d, a, b, true, r)),
        operation!("demosaic", |d, a, _, _| algo::demosaic(
            d,
            a,
            algo::MosaicPattern::Bayer,
            "linear",
            "RGGB",
            None
        )),
        operation!("pixel_stats", |_, a, _, r| algo::pixel_stats(a, r)
            .map(drop)),
        operation!("histogram", |_, a, _, r| algo::histogram(
            a,
            0,
            8,
            0.0..1.0,
            false,
            r
        )
        .map(drop)),
        operation!("constant_color", |_, a, _, r| algo::constant_color(
            a, 0.0, r
        )
        .map(drop)),
        operation!("is_constant_channel", |_, a, _, r| {
            algo::is_constant_channel(a, 0, 0.5, 0.0, r).map(drop)
        }),
        operation!("is_monochrome", |_, a, _, r| algo::is_monochrome(a, 0.0, r)
            .map(drop)),
        operation!("nonzero_region", |_, a, _, r| algo::nonzero_region(a, r)
            .map(drop)),
        operation!("sha1", |_, a, _, r| algo::pixel_hash_sha1(a, "", r)
            .map(drop)),
        operation!("compare", |_, a, b, r| algo::compare(a, b, 0.0, 0.0, r)
            .map(drop)),
        operation!("fill", |d, _, _, r| algo::fill(d, &VALUES, r)),
        operation!("zero", |d, _, _, r| algo::zero(d, r)),
    ]
}

/// Channel `c` of pixel `(x, y)` holds `1 + c + 10 * (x + SIZE * y)`.
fn ramp(channels: u32) -> ImageBuf {
    let mut image = blank(channels);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let values: Vec<f32> = (0..channels).map(|c| value(x, y, c)).collect();
            image.set_pixel_at(x, y, &values).unwrap();
        }
    }
    image
}

fn value(x: i32, y: i32, channel: u32) -> f32 {
    (1 + channel as i32 + 10 * (x + SIZE * y)) as f32
}

fn blank(channels: u32) -> ImageBuf {
    let spec = ImageSpec::new(SIZE as u32, SIZE as u32, channels, PixelFormat::F32).unwrap();
    let mut image = ImageBuf::new(&spec).unwrap();
    algo::fill(&mut image, &vec![-1.0; channels as usize], None).unwrap();
    image
}

fn channels(range: std::ops::Range<u32>) -> Option<Roi> {
    Some(Roi::new(0..SIZE, 0..SIZE, 0..1, range).unwrap())
}

fn pixel(image: &ImageBuf, x: i32, y: i32, count: u32) -> Vec<f32> {
    let mut values = vec![0.0; count as usize];
    let roi = Roi::new(x..x + 1, y..y + 1, 0..1, 0..count).unwrap();
    image.get_pixels_into(roi, &mut values).unwrap();
    values
}

#[test]
fn no_channel_range_ends_the_process() {
    let trace = std::env::var_os("OIIO_BIND_TRACE").is_some_and(|value| !value.is_empty());
    let mut regions = vec![None];
    for begin in 0..6 {
        regions.extend((begin + 1..=6).map(|end| channels(begin..end)));
    }
    let operations = operations();
    std::thread::scope(|scope| {
        for part in operations.chunks(operations.len().div_ceil(4)) {
            let regions = &regions;
            scope.spawn(move || {
                for (name, operation) in part {
                    for first in [1, 2, 4] {
                        for second in [1, 4] {
                            for destination in [0, 1, 2, 5] {
                                for region in regions {
                                    if trace {
                                        eprintln!(
                                            "-> {name} channels {first} {second} into \
                                             {destination}, region {region:?}"
                                        );
                                    }
                                    let mut dst = match destination {
                                        0 => ImageBuf::empty().unwrap(),
                                        count => blank(count),
                                    };
                                    let _ =
                                        operation(&mut dst, &ramp(first), &ramp(second), *region);
                                }
                            }
                        }
                    }
                }
            });
        }
    });
}

/// `crop` and `cut` took the address of the region's first channel, which the
/// source does not have.
#[test]
fn a_region_past_the_last_channel_is_not_cropped() {
    for operation in [algo::crop, algo::cut] {
        let error = operation(&mut blank(3), &ramp(1), channels(1..3)).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("the region starts at channel 1 and the source has 1"),
            "{error}"
        );
    }
}

/// Before 3.2.3 this ended the process. From there it is a success with nothing
/// to do.
#[test]
fn fix_non_finite_past_the_last_channel_changes_nothing() {
    let mut dst = blank(3);
    if let Ok(fixed) = algo::fix_non_finite(&mut dst, &ramp(1), NonFiniteFix::Box3, channels(1..3))
    {
        assert_eq!(fixed, 0);
    }
    assert_eq!(pixel(&dst, 0, 0, 3), [-1.0; 3]);
}

/// Before 3.2.3 the source's other channels were written after each pixel of
/// the destination, past the end of its memory for the last one.
#[test]
fn transpose_keeps_to_the_channels_of_a_narrower_destination() {
    for region in [None, channels(0..4)] {
        let mut dst = blank(2);
        algo::transpose(&mut dst, &ramp(4), region).unwrap();
        for y in 0..SIZE {
            for x in 0..SIZE {
                assert_eq!(pixel(&dst, x, y, 2), [value(y, x, 0), value(y, x, 1)]);
            }
        }
    }
}

/// Before 3.2.2 the destination's other channels were read from the source's
/// next pixel, past the end of its memory for the last one.
#[test]
fn resample_keeps_to_the_channels_of_the_source() {
    for region in [None, channels(0..4)] {
        let mut dst = blank(4);
        algo::resample(&mut dst, &ramp(2), false, region).unwrap();
        for y in 0..SIZE {
            for x in 0..SIZE {
                assert_eq!(
                    pixel(&dst, x, y, 4),
                    [value(x, y, 0), value(x, y, 1), -1.0, -1.0]
                );
            }
        }
    }
    let mut dst = blank(4);
    algo::resample(&mut dst, &ramp(2), false, channels(2..4)).unwrap();
    assert_eq!(pixel(&dst, 0, 0, 4), [-1.0; 4]);
}
