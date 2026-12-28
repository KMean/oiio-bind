//! Process-wide settings.
//!
//! These mutate state that belongs to the whole process. Each `tests/*.rs`
//! file is its own binary, so nothing here can disturb another suite, and the
//! tests below are split so that no two touch the same attribute: they run in
//! parallel threads within this binary.

mod common;

use std::path::Path;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use common::{f16_ramp, ScratchDir};
use oiio::config::{self, Limits};
use oiio::{ImageBuf, ImageOutput, ImageSpec, PixelFormat};

/// Set in a child process of this binary to say which child test should run.
/// The tests that need a process of their own run there, and do nothing when
/// this binary runs them normally.
const CHILD: &str = "OIIO_BIND_CONFIG_CHILD";

/// Run one test of this binary in a fresh process, with `CHILD` set to
/// `role` and the given environment variables added.
fn run_child(test: &str, role: &str, env: &[(&str, &str)]) -> Output {
    let exe = std::env::current_exe().expect("the test binary has a path");
    let mut command = Command::new(exe);
    command
        .args([test, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, role)
        .env_remove("OPENIMAGEIO_OPTIONS");
    for (name, value) in env {
        command.env(name, value);
    }
    command.output().expect("the child process starts")
}

fn describe(output: &Output) -> String {
    format!(
        "status {:?}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn the_thread_count_round_trips() {
    let original = config::threads();

    config::set_threads(3).unwrap();
    assert_eq!(config::threads(), 3);

    // Zero asks for one thread per core, and reading back gives what that
    // came to rather than the zero that was stored. So it must NOT be 0, and
    // it must be at least 1.
    config::set_threads(0).unwrap();
    let resolved = config::threads();
    assert!(
        resolved >= 1,
        "zero means one per core, which should resolve to at least 1, got {resolved}"
    );

    config::set_threads(original).unwrap();
}

#[test]
fn the_openexr_thread_setting_round_trips() {
    use config::ExrThreads;

    let original = config::exr_threads();
    let four = ExrThreads::Count(4.try_into().unwrap());
    for setting in [ExrThreads::PerCore, ExrThreads::CallingThread, four] {
        config::set_exr_threads(setting).unwrap();
        assert_eq!(config::exr_threads(), setting);
    }
    config::set_exr_threads(original).unwrap();
}

#[test]
fn the_limits_round_trip() {
    let original = config::limits();

    let mut wanted = Limits::current().with_channels(64).with_image_size_mb(512);
    // limits:resolution only exists from OpenImageIO 3.1.19; leave it alone
    // where the linked library has no such attribute.
    if original.resolution.is_some() {
        wanted = wanted.with_resolution(16_384);
    }
    config::set_limits(&wanted).unwrap();

    let now = config::limits();
    assert_eq!(now.channels, 64);
    assert_eq!(now.image_size_mb, 512);
    if original.resolution.is_some() {
        assert_eq!(now.resolution, Some(16_384));
    } else {
        assert_eq!(now.resolution, None, "absent attributes stay absent");
    }

    config::set_limits(&original).unwrap();
    assert_eq!(config::limits(), original);
}

#[test]
fn the_default_limits_are_openimageios_own() {
    // Documented defaults. If OpenImageIO changes them this should be the
    // thing that notices, rather than a user's allocation.
    let limits = config::limits();
    assert!(
        limits.channels > 0 && limits.image_size_mb > 0,
        "the two limits every supported OpenImageIO has should be set: {limits:?}"
    );
    // resolution is Some only from 3.1.19 onward, so its absence is a fact
    // about the linked library rather than a failure.
    if let Some(resolution) = limits.resolution {
        assert!(
            resolution > 0,
            "a present resolution limit should be positive"
        );
    }
}

#[test]
fn use_imagecache_is_refused_with_a_reason() {
    // Not a gap: turning this on would put ImageBuf's drop onto the shared
    // cache from arbitrary threads, which is what the Send impl's comment
    // says must not happen.
    let error = config::set_attribute_int("imagebuf:use_imagecache", 1)
        .expect_err("this must not be settable through the safe crate");
    let text = error.to_string();
    assert!(
        text.contains("imagebuf:use_imagecache"),
        "the error should name the attribute: {text}"
    );
    assert!(
        text.contains("shared cache"),
        "the error should say why: {text}"
    );

    // And OpenImageIO still has it off, so the refusal happened before the
    // call rather than after it.
    assert_eq!(config::attribute_int("imagebuf:use_imagecache"), Some(0));
}

/// OpenImageIO compares the whole name, so a NUL does not get a refused name
/// past the check.
#[test]
fn a_nul_does_not_get_a_refused_name_through() {
    for name in ["imagebuf:use_imagecache\0", "imagebuf:use_imagecache\0x"] {
        assert!(config::set_attribute_int(name, 1).is_err(), "{name:?}");
    }
    assert_eq!(config::attribute_int("imagebuf:use_imagecache"), Some(0));
}

#[test]
fn an_unknown_attribute_is_an_error_not_a_silent_no_op() {
    assert!(config::set_attribute_int("not:a:real:attribute", 1).is_err());
    assert_eq!(config::attribute_int("not:a:real:attribute"), None);
    assert_eq!(config::attribute_string("not:a:real:attribute"), None);
}

#[test]
fn strict_input_round_trips() {
    let original = config::strict_input();
    config::set_strict_input(!original).unwrap();
    assert_eq!(config::strict_input(), !original);
    config::set_strict_input(original).unwrap();
    assert_eq!(config::strict_input(), original);
}

#[test]
fn the_version_matches_what_the_crate_reports() {
    let (major, minor, patch) = config::version();
    assert!(
        (major, minor, patch) >= (3, 1, 14),
        "this crate requires 3.1.14 or newer, got {major}.{minor}.{patch}"
    );
    assert!(
        minor < 100 && patch < 100,
        "the version decode is wrong: {major}.{minor}.{patch}"
    );
}

#[test]
fn the_format_and_extension_lists_are_populated() {
    let formats = config::format_names();
    assert!(
        formats.iter().any(|name| name == "openexr"),
        "openexr should be among {} formats",
        formats.len()
    );

    let extensions = config::extension_names();
    assert!(
        extensions.iter().any(|ext| ext == "exr"),
        "exr should be among {} extensions",
        extensions.len()
    );

    // The library list is what a bug report wants; it should at least name
    // the thing it is a list of.
    assert!(!config::library_versions().is_empty());
}

#[test]
fn the_plugin_search_path_round_trips() {
    let original = config::plugin_search_path();

    // A path that does not exist is still a valid thing to ask for: the
    // search is what consults it, not the setter.
    config::set_plugin_search_path("/nonexistent/plugins").unwrap();
    assert_eq!(config::plugin_search_path(), "/nonexistent/plugins");

    config::set_plugin_search_path(&original).unwrap();
    assert_eq!(config::plugin_search_path(), original);
}

/// Runs in a child so that a regression which lets the attribute through
/// cannot leave it on for the rest of this binary.
#[test]
fn child_options_cannot_turn_on_use_imagecache() {
    if std::env::var(CHILD).as_deref() != Ok("options") {
        return;
    }
    // OpenImageIO splits an options string into name=value items and sets
    // each one, so the refusal has to see inside it. read_chunk stands in for
    // an innocent item that must not be applied when its neighbour is refused.
    let read_chunk = config::attribute_int("read_chunk").expect("read_chunk exists");
    let refused = [
        "imagebuf:use_imagecache=1",
        "read_chunk=77,imagebuf:use_imagecache=1",
        "imagebuf:use_imagecache =1",
        "font_searchpath=\"a,b\",imagebuf:use_imagecache=1",
        "options=\"read_chunk=77,imagebuf:use_imagecache=1\"",
        "options='options=\"imagebuf:use_imagecache=1\"'",
    ];
    for options in refused {
        let error = config::set_attribute_string("options", options)
            .expect_err(&format!("{options:?} should be refused"));
        let text = error.to_string();
        assert!(
            text.contains("imagebuf:use_imagecache") && text.contains("shared cache"),
            "the error for {options:?} should name the attribute and say why: {text}"
        );
    }
    assert_eq!(config::attribute_int("imagebuf:use_imagecache"), Some(0));
    assert_eq!(config::attribute_int("read_chunk"), Some(read_chunk));

    // Inside quotes the name is part of a value, not an item, and OpenImageIO
    // sets the font path to the whole quoted string.
    let font_path = config::font_search_path();
    config::set_attribute_string("options", "font_searchpath=\"a,imagebuf:use_imagecache=1\"")
        .expect("a quoted value is not an item");
    assert_eq!(config::font_search_path(), "a,imagebuf:use_imagecache=1");
    assert_eq!(config::attribute_int("imagebuf:use_imagecache"), Some(0));
    config::set_font_search_path(&font_path).unwrap();

    // And an options string with nothing refused in it still works.
    config::set_attribute_string("options", &format!("read_chunk={}", read_chunk + 1)).unwrap();
    assert_eq!(config::attribute_int("read_chunk"), Some(read_chunk + 1));
    config::set_attribute_int("read_chunk", read_chunk).unwrap();
}

#[test]
fn options_cannot_turn_on_use_imagecache() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let output = run_child(
        "child_options_cannot_turn_on_use_imagecache",
        "options",
        &[],
    );
    assert!(
        output.status.success(),
        "an options string naming imagebuf:use_imagecache was not refused: {}",
        describe(&output)
    );
}

/// Several threads changing the thread count at once. Without the crate's
/// lock this ended the process within a fraction of a second, so it runs in
/// a child.
#[test]
fn child_thread_count_storm() {
    if std::env::var(CHILD).as_deref() != Ok("storm") {
        return;
    }
    let deadline = Instant::now() + Duration::from_secs(1);
    std::thread::scope(|scope| {
        for thread in 0..8u32 {
            scope.spawn(move || {
                let mut count = thread;
                while Instant::now() < deadline {
                    count = count % 23 + 1;
                    if thread % 2 == 0 {
                        config::set_threads(count).unwrap();
                    } else {
                        config::set_attribute_string("options", &format!("threads={count}"))
                            .unwrap();
                    }
                }
            });
        }
    });
    assert!(config::threads() >= 1);
}

#[test]
fn concurrent_thread_count_changes_are_serialized() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let output = run_child("child_thread_count_storm", "storm", &[]);
    assert!(
        output.status.success(),
        "changing the thread count from several threads failed: {}",
        describe(&output)
    );
}

/// Runs with OPENIMAGEIO_OPTIONS=imagebuf:use_imagecache=1, which OpenImageIO
/// applies when it loads, before any of this crate's code runs.
#[test]
fn child_use_imagecache_from_the_environment() {
    if std::env::var(CHILD).as_deref() != Ok("environment") {
        return;
    }
    assert_eq!(
        config::attribute_int("imagebuf:use_imagecache"),
        Some(1),
        "the environment should have turned the attribute on"
    );
    let image = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/images/test16.png");
    let error = ImageBuf::from_path(&image)
        .expect_err("a file-backed buffer would be a client of the shared cache");
    let text = error.to_string();
    assert!(
        text.contains("imagebuf:use_imagecache"),
        "the error should name the attribute: {text}"
    );

    // A buffer that is not attached to a file never consults the setting.
    let spec = ImageSpec::new(4, 4, 3, PixelFormat::F32).unwrap();
    ImageBuf::new(&spec).expect("an in-memory buffer is unaffected");
}

#[test]
fn use_imagecache_from_the_environment_refuses_file_buffers() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let output = run_child(
        "child_use_imagecache_from_the_environment",
        "environment",
        &[("OPENIMAGEIO_OPTIONS", "imagebuf:use_imagecache=1")],
    );
    assert!(
        output.status.success(),
        "the child with imagebuf:use_imagecache in its environment failed: {}",
        describe(&output)
    );
}

/// The attribute turned on, by code that does not go through this crate,
/// after a buffer was opened. Reading another level of that buffer would make
/// OpenImageIO attach it to the shared cache, so reads are refused too.
#[test]
fn child_use_imagecache_turned_on_after_opening() {
    if std::env::var(CHILD).as_deref() != Ok("late") {
        return;
    }
    let scratch = ScratchDir::new("lateimagecache");
    let path = scratch.file("mipped.exr");
    let levels: Vec<ImageSpec> = [(4_u32, 4_u32), (2, 2)]
        .into_iter()
        .map(|(width, height)| {
            ImageSpec::new(width, height, 3, PixelFormat::F16)
                .unwrap()
                .with_tile_size([2, 2, 1])
                .unwrap()
                .with_attribute("textureformat", "Plain Texture")
        })
        .collect();
    let mut output = ImageOutput::create(&path, &levels[0]).unwrap();
    for (index, level) in levels.iter().enumerate() {
        if index > 0 {
            output.append_mip_level(level).unwrap();
        }
        output
            .write_image(&f16_ramp(level.element_count().unwrap()))
            .unwrap();
    }
    output.close().unwrap();

    // Set through oiio-sys, which does not refuse it.
    let set_directly = |value| oiio_sys::imageio::attribute_int("imagebuf:use_imagecache", value);
    let mut image = ImageBuf::from_path(&path).unwrap();
    assert!(set_directly(1));

    let refused = [
        ("read", image.read()),
        ("read_at", image.read_at(0, 1, None)),
        ("read_channels_at", image.read_channels_at(0, 1, 0..1, None)),
    ];
    for (method, result) in refused {
        let text = result
            .expect_err(&format!("{method} should be refused"))
            .to_string();
        assert!(
            text.contains("imagebuf:use_imagecache"),
            "the error from {method} should name the attribute: {text}"
        );
    }

    // With the attribute off again the same buffer reads the other level.
    assert!(set_directly(0));
    image.read_at(0, 1, None).unwrap();
    assert_eq!(image.spec().unwrap().dimensions(), [2, 2, 1]);
}

#[test]
fn use_imagecache_turned_on_later_refuses_reads() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let output = run_child("child_use_imagecache_turned_on_after_opening", "late", &[]);
    assert!(
        output.status.success(),
        "the child that turned imagebuf:use_imagecache on after opening failed: {}",
        describe(&output)
    );
}
