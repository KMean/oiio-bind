//! Filter and kernel extents are finite and bounded before they reach
//! OpenImageIO.
//!
//! OpenImageIO turns each extent into an int with `(int)ceilf`, which has no
//! defined result for infinity or NaN, and sizes buffers from the result
//! without a bound. resize keeps one float per vertical tap on the thread's
//! stack, so a `filter_width` of 10^6 on a 4096-wide resize ended the process
//! with a stack overflow, and so did the default lanczos3 reducing a 1 by
//! 100000 image to 1 by 1. The calls that did that run in a child process of
//! this test binary, so a guard that stops refusing fails a test rather than
//! ending the run.

use std::process::Command;

use oiio::algo::{self, FitMode, WarpOptions};
use oiio::{Error, ImageBuf, ImageSpec, PixelFormat, WrapMode};
use oiio_sys::imagebuf::{self as sysbuf, InitializePixels};
use oiio_sys::imagebufalgo as sysalgo;
use oiio_sys::imageio as sysio;
use oiio_sys::typedesc::{typedesc_from_basetype_arraylen, BaseType};

const CHILD: &str = "OIIO_BIND_FILTER_EXTENT_CHILD";

fn flat(width: u32, height: u32, channels: u32) -> ImageBuf {
    let spec = ImageSpec::new(width, height, channels, PixelFormat::F32).unwrap();
    let mut image = ImageBuf::new(&spec).unwrap();
    algo::fill(&mut image, &[0.5], None).unwrap();
    image
}

fn assert_refused(what: &str, result: oiio::Result<()>, wanted: &str) {
    match result {
        Err(error) => {
            let text = error.to_string();
            assert!(text.contains(wanted), "{what}: {text}");
        }
        Ok(()) => panic!("{what}: accepted"),
    }
}

/// Widths every operation taking a `filter_width` refuses: not finite,
/// negative, or spanning more than 65536 taps.
const BAD_WIDTHS: [f32; 7] = [
    f32::INFINITY,
    f32::NEG_INFINITY,
    f32::NAN,
    -1.0,
    -1.0e-30,
    65535.0,
    2_097_152.0,
];

/// The calls that ended the process. Runs only inside the child process the
/// test below starts.
#[test]
fn child_extents() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let wide = flat(4096, 2, 1);
    let small = flat(64, 64, 1);
    let coordinates = flat(64, 64, 2);
    let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    for width in BAD_WIDTHS {
        let mut dst = flat(4096, 2, 1);
        let result = algo::resize(&mut dst, &wide, Some("lanczos3"), Some(width), None);
        assert!(
            matches!(
                result,
                Err(Error::InvalidArgument {
                    name: "filter_width",
                    ..
                })
            ),
            "resize {width}: {result:?}"
        );
        assert_refused("resize", result, "filter_width");
        for exact in [false, true] {
            let mut dst = flat(2048, 2, 1);
            let result = algo::fit(
                &mut dst,
                &wide,
                Some("lanczos3"),
                Some(width),
                FitMode::default(),
                exact,
                None,
            );
            assert_refused(
                &format!("fit {width} exact {exact}"),
                result,
                "filter_width",
            );
        }
        let options = WarpOptions::default()
            .with_filter(Some("lanczos3"))
            .with_filter_width(Some(width));
        let mut dst = ImageBuf::empty().unwrap();
        let result = algo::warp(&mut dst, &small, &identity, &options, None);
        assert_refused(&format!("warp {width}"), result, "filter_width");
        let mut dst = ImageBuf::empty().unwrap();
        let result = algo::rotate(&mut dst, &small, 0.3, None, &options, None);
        assert_refused(&format!("rotate {width}"), result, "filter_width");
        let mut dst = ImageBuf::empty().unwrap();
        let result = algo::st_warp(
            &mut dst,
            &small,
            &coordinates,
            [0, 1],
            [false, false],
            &options,
            None,
        );
        assert_refused(&format!("st_warp {width}"), result, "filter_width");
    }

    for extent in [f32::INFINITY, f32::NAN, -1.0, 65535.0, 1.0e6] {
        for (width, height) in [(extent, 3.0), (3.0, extent)] {
            let result = algo::make_kernel("gaussian", width, height, true).map(|_| ());
            assert_refused(
                &format!("make_kernel {width}x{height}"),
                result,
                "invalid argument",
            );
        }
        let mut dst = ImageBuf::empty().unwrap();
        let result = algo::unsharp_mask(&mut dst, &small, "gaussian", extent, 1.0, 0.0, None);
        assert_refused(
            &format!("unsharp_mask {extent}"),
            result,
            "invalid argument width",
        );
    }
    // Each axis is within bounds, and the kernel is not.
    let result = algo::make_kernel("gaussian", 50000.0, 50000.0, true).map(|_| ());
    assert_refused("make_kernel 50000x50000", result, "i32::MAX taps");

    // The default lanczos3 reducing 100000 rows to one reaches 300000 source
    // rows each way.
    let strip = flat(1, 100_000, 1);
    let mut dst = flat(1, 1, 1);
    let result = algo::resize(&mut dst, &strip, Some("lanczos3"), None, None);
    assert_refused("resize 1x100000 to 1x1", result, "per vertical tap");

    // 60001 taps across times 40000 columns is past i32::MAX, the int
    // OpenImageIO sizes their buffer in.
    let spec = ImageSpec::new(4, 1, 1, PixelFormat::F32)
        .unwrap()
        .with_full_window([0, 0, 0], [400_000_000, 1, 1])
        .unwrap();
    let mut narrow = ImageBuf::new(&spec).unwrap();
    algo::fill(&mut narrow, &[0.5], None).unwrap();
    let mut dst = flat(40_000, 1, 1);
    let result = algo::resize(&mut dst, &narrow, Some("lanczos3"), None, None);
    assert_refused("resize at a ratio of 1e-4", result, "taps times columns");

    sys_extents();
}

/// The shim refuses what the safe layer refuses, for a caller of `oiio-sys`.
fn sys_extents() {
    let float = typedesc_from_basetype_arraylen(BaseType::Float32, 0);
    let spec = sysio::imagespec_new(64, 64, 1, float);
    // SAFETY: the spec is a plain one whose pixels fit in memory.
    let source =
        unsafe { sysbuf::imagebuf_new_from_spec(spec.as_ref().unwrap(), InitializePixels::Yes) };
    let whole = sysio::roi_new(0, 64, 0, 64, 0, 1, 0, 1);
    for width in [f32::INFINITY, f32::NAN] {
        let mut dst = sysbuf::imagebuf_default();
        let succeeded = unsafe {
            sysalgo::imagebufalgo_resize(
                dst.pin_mut(),
                source.as_ref().unwrap(),
                "lanczos3",
                width,
                &whole,
                1,
            )
        };
        let message = sysbuf::imagebuf_geterror(dst.as_ref().unwrap(), true);
        assert!(!succeeded, "sys resize {width}: accepted");
        assert!(message.contains("finite"), "sys resize {width}: {message}");
    }
    for (start, end) in [
        (f32::NAN, 1.0),
        (0.0, f32::INFINITY),
        (f32::MIN, f32::MAX),
        (0.0, 1.0e-45),
    ] {
        let mut message = String::new();
        let counts = unsafe {
            sysalgo::imagebufalgo_histogram(
                source.as_ref().unwrap(),
                0,
                4,
                start,
                end,
                false,
                &whole,
                1,
                &mut message,
            )
        };
        assert!(
            counts.is_empty(),
            "sys histogram {start}..{end}: {counts:?}"
        );
        assert!(
            message.contains("finite"),
            "sys histogram {start}..{end}: {message}"
        );
    }
}

#[test]
fn an_unbounded_filter_extent_is_refused_without_ending_the_process() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let exe = std::env::current_exe().expect("the test binary has a path");
    let output = Command::new(exe)
        .args([
            "child_extents",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .output()
        .expect("the child process starts");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "the child exited with {:?}\nstdout:\n{}\nstderr:\n{}",
        output.status.code(),
        stdout,
        String::from_utf8_lossy(&output.stderr)
    );
    // A child that matched no test would exit successfully too.
    assert!(
        stdout.contains("test child_extents ... ok") && stdout.contains("1 passed"),
        "the child did not run child_extents:\n{stdout}"
    );
}

/// Ordinary widths are untouched, including a few hundred pixels.
#[test]
fn ordinary_filter_widths_still_run() {
    let source = flat(1024, 8, 1);
    for width in [None, Some(1.0), Some(6.0), Some(300.0)] {
        let mut dst = flat(512, 4, 1);
        algo::resize(&mut dst, &source, Some("lanczos3"), width, None)
            .unwrap_or_else(|error| panic!("resize {width:?}: {error}"));
        let mut dst = flat(512, 512, 1);
        algo::fit(
            &mut dst,
            &source,
            Some("lanczos3"),
            width,
            FitMode::default(),
            false,
            None,
        )
        .unwrap_or_else(|error| panic!("fit {width:?}: {error}"));
    }
    let small = flat(32, 32, 1);
    for width in [None, Some(2.0), Some(300.0)] {
        let options = WarpOptions::default().with_filter_width(width);
        let mut dst = ImageBuf::empty().unwrap();
        algo::rotate(&mut dst, &small, 0.3, None, &options, None)
            .unwrap_or_else(|error| panic!("rotate {width:?}: {error}"));
    }

    // The default lanczos3 reducing 10000 rows to one spans 60001, within
    // the budget.
    let strip = flat(1, 10_000, 1);
    let mut dst = flat(1, 1, 1);
    algo::resize(&mut dst, &strip, Some("lanczos3"), None, None).unwrap();

    // The horizontal taps are on the heap, so a wide reduction across is
    // bounded only by taps times columns: 98305 and 600001 taps here.
    for (width, height, to) in [(16_384, 4, 1), (100_000, 1, 1)] {
        let source = flat(width, height, 1);
        let mut dst = flat(to, height, 1);
        algo::resize(&mut dst, &source, Some("lanczos3"), None, None)
            .unwrap_or_else(|error| panic!("resize {width}x{height}: {error}"));
        let value = dst.channel_at(0, 0, 0, WrapMode::Black).unwrap();
        assert!((value - 0.5).abs() < 1.0e-4, "{width}x{height}: {value}");
    }
}

fn pixels(image: &ImageBuf) -> Vec<f32> {
    let spec = image.spec().unwrap();
    let mut values = vec![0.0_f32; spec.element_count().unwrap()];
    image
        .get_pixels_into(spec.data_window().unwrap(), &mut values)
        .unwrap();
    values
}

/// `Some(0.0)` selects the filter's own width, as `None` does, and gives the
/// same pixels.
#[test]
fn a_zero_filter_width_is_the_filters_own() {
    let spec = ImageSpec::new(12, 9, 1, PixelFormat::F32).unwrap();
    let mut source = ImageBuf::new(&spec).unwrap();
    algo::fill_corners(&mut source, &[0.0], &[1.0], &[0.25], &[0.75], None).unwrap();
    let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let coordinates = flat(12, 9, 2);
    let mut results = Vec::new();
    for width in [None, Some(0.0), Some(-0.0)] {
        let mut resized = flat(7, 5, 1);
        algo::resize(&mut resized, &source, Some("lanczos3"), width, None)
            .unwrap_or_else(|error| panic!("resize {width:?}: {error}"));
        let mut fitted = flat(7, 7, 1);
        algo::fit(
            &mut fitted,
            &source,
            Some("lanczos3"),
            width,
            FitMode::default(),
            false,
            None,
        )
        .unwrap_or_else(|error| panic!("fit {width:?}: {error}"));
        let options = WarpOptions::default()
            .with_filter(Some("lanczos3"))
            .with_filter_width(width);
        let mut warped = ImageBuf::empty().unwrap();
        algo::warp(&mut warped, &source, &identity, &options, None)
            .unwrap_or_else(|error| panic!("warp {width:?}: {error}"));
        let mut rotated = ImageBuf::empty().unwrap();
        algo::rotate(&mut rotated, &source, 0.3, None, &options, None)
            .unwrap_or_else(|error| panic!("rotate {width:?}: {error}"));
        let mut st_warped = ImageBuf::empty().unwrap();
        algo::st_warp(
            &mut st_warped,
            &source,
            &coordinates,
            [0, 1],
            [false, false],
            &options,
            None,
        )
        .unwrap_or_else(|error| panic!("st_warp {width:?}: {error}"));
        results.push([&resized, &fitted, &warped, &rotated, &st_warped].map(pixels));
    }
    for (index, name) in ["resize", "fit", "warp", "rotate", "st_warp"]
        .into_iter()
        .enumerate()
    {
        assert!(!results[0][index].is_empty(), "{name}: no pixels");
        assert_eq!(results[1][index], results[0][index], "{name}: Some(0.0)");
        assert_eq!(results[2][index], results[0][index], "{name}: Some(-0.0)");
    }
}

#[test]
fn kernel_extents_are_bounded_at_65534() {
    let kernel = algo::make_kernel("gaussian", 65534.0, 1.0, true).unwrap();
    assert_eq!(kernel.spec().unwrap().dimensions()[0], 65535);
    let error = algo::make_kernel("gaussian", 65535.0, 1.0, true).unwrap_err();
    assert!(
        matches!(error, Error::InvalidArgument { name: "width", .. }),
        "{error:?}"
    );

    // Zero still takes the filter's own width.
    let kernel = algo::make_kernel("gaussian", 0.0, 0.0, true).unwrap();
    assert_eq!(kernel.spec().unwrap().dimensions(), [3, 3, 1]);
    let source = flat(8, 8, 1);
    let mut dst = ImageBuf::empty().unwrap();
    algo::unsharp_mask(&mut dst, &source, "gaussian", 0.0, 1.0, 0.0, None).unwrap();
}

/// OpenImageIO's only range check is `max <= min`, which NaN passes, and it
/// then bins with `int((value - min) * ratio)`, where `ratio` is
/// `bins / (max - min)` in `f32`: a constant 0.7 over a NaN..1 range came back
/// as every pixel in bin 0, under a success, and so did a constant 0.5 over
/// `f32::MIN..f32::MAX`, where the span overflows and `ratio` is zero, and
/// over `0.0..1e-45`, where `ratio` overflows.
#[test]
fn a_histogram_range_must_be_finite_and_its_bins_countable() {
    let source = flat(4, 4, 1);
    for range in [
        f32::NAN..1.0,
        0.0..f32::NAN,
        0.0..f32::INFINITY,
        f32::NEG_INFINITY..1.0,
        f32::MIN..f32::MAX,
        -3.0e38..3.0e38,
        0.0..1.0e-45,
    ] {
        let error = algo::histogram(&source, 0, 4, range.clone(), false, None).unwrap_err();
        assert!(
            matches!(error, Error::InvalidArgument { name: "range", .. }),
            "{error:?}"
        );
        assert!(error.to_string().contains("finite"), "{range:?}: {error}");
    }
    let error = algo::histogram(&source, 0, (1 << 24) + 1, 0.0..1.0, false, None).unwrap_err();
    assert!(error.to_string().contains("bins"), "{error}");

    let counts = algo::histogram(&source, 0, 4, 0.0..1.0, false, None).unwrap();
    assert_eq!(counts, [0, 0, 16, 0]);
}
