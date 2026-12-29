//! What a caller can choose for one call: the colour configuration, the thread
//! count, the wrap mode, and how a path is written.

mod common;

use std::path::PathBuf;

use oiio::algo::{self, OcioOptions, WarpOptions};
use oiio::{
    make_texture, ColorConfig, ErrorKind, ImageBuf, ImageInput, ImageSpec, PixelFormat,
    TextureConfig, TextureMode, WrapMode,
};

/// A configuration with names no other one has. `half_space` holds twice the
/// value of `plain_space`, and so do the look, the view and the named transform.
const CONFIG: &str = r#"ocio_profile_version: 2
search_path: ""
strictparsing: true
roles:
  default: plain_space
  scene_linear: plain_space
file_rules:
  - !<Rule> {name: Default, colorspace: default}
displays:
  test_display:
    - !<View> {name: test_view, colorspace: half_space}
active_displays: []
active_views: []
looks:
  - !<Look>
    name: test_look
    process_space: plain_space
    transform: !<MatrixTransform> {matrix: [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1]}
colorspaces:
  - !<ColorSpace>
    name: plain_space
    bitdepth: 32f
  - !<ColorSpace>
    name: half_space
    bitdepth: 32f
    from_scene_reference: !<MatrixTransform> {matrix: [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1]}
named_transforms:
  - !<NamedTransform>
    name: test_transform
    transform: !<MatrixTransform> {matrix: [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1]}
"#;

fn write_config(directory: &common::ScratchDir) -> PathBuf {
    let path = directory.file("test.ocio");
    std::fs::write(&path, CONFIG).unwrap();
    path
}

fn filled(value: f32) -> ImageBuf {
    let mut image = ImageBuf::new(&ImageSpec::new(4, 4, 3, PixelFormat::F32).unwrap()).unwrap();
    algo::fill(&mut image, &[value; 3], None).unwrap();
    image
}

fn first(image: &ImageBuf) -> f32 {
    image.channel_at(0, 0, 0, WrapMode::Black).unwrap()
}

type Operation = fn(&mut ImageBuf, &ImageBuf, &OcioOptions<'_>) -> oiio::Result<()>;

#[test]
fn every_colour_operation_uses_the_configuration_it_is_given() {
    if !ColorConfig::supports_opencolorio() {
        return;
    }
    let directory = common::ScratchDir::new("call_options_config");
    let config = ColorConfig::from_path(write_config(&directory)).unwrap();
    let source = filled(0.25);

    let operations: [(&str, Operation); 4] = [
        ("color_convert", |dst, src, options| {
            algo::color_convert(dst, src, "plain_space", "half_space", options, None)
        }),
        ("ocio_look", |dst, src, options| {
            let space = Some("plain_space");
            algo::ocio_look(dst, src, "test_look", space, space, options, None)
        }),
        ("ocio_display", |dst, src, options| {
            let space = Some("plain_space");
            algo::ocio_display(
                dst,
                src,
                "test_display",
                "test_view",
                space,
                "",
                options,
                None,
            )
        }),
        ("ocio_named_transform", |dst, src, options| {
            algo::ocio_named_transform(dst, src, "test_transform", options, None)
        }),
    ];
    for (name, operation) in operations {
        let mut chosen = ImageBuf::empty().unwrap();
        let options = OcioOptions::default().with_config(Some(&config));
        operation(&mut chosen, &source, &options).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(first(&chosen), 0.5, "{name}");

        // The active configuration has none of these names.
        let mut active = ImageBuf::empty().unwrap();
        let error = operation(&mut active, &source, &OcioOptions::default())
            .expect_err("the active configuration does not know the name");
        assert!(error.to_string().contains(name), "{name}: {error}");
    }

    // The configuration is as good after a failure as before it.
    let options = OcioOptions::default().with_config(Some(&config));
    let mut result = ImageBuf::empty().unwrap();
    algo::color_convert(
        &mut result,
        &source,
        "no_such",
        "half_space",
        &options,
        None,
    )
    .unwrap_err();
    let mut result = ImageBuf::empty().unwrap();
    algo::color_convert(
        &mut result,
        &source,
        "half_space",
        "plain_space",
        &options,
        None,
    )
    .unwrap();
    assert_eq!(first(&result), 0.125);
}

#[test]
fn a_colour_conversion_has_no_inverse() {
    let options = OcioOptions::default().with_inverse(true);
    let mut result = ImageBuf::empty().unwrap();
    let error = algo::color_convert(&mut result, &filled(0.5), "linear", "sRGB", &options, None)
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidArgument, "{error:?}");
}

#[test]
fn a_texture_is_built_with_the_configuration_and_threads_it_is_given() {
    if !ColorConfig::supports_opencolorio() {
        return;
    }
    let directory = common::ScratchDir::new("call_options_texture");
    let config = write_config(&directory);
    let source = directory.file("source.exr");
    filled(0.25).write(&source).unwrap();

    let texture = directory.file("texture.exr");
    let settings = TextureConfig::new()
        .with_color_conversion("plain_space", "half_space")
        .with_threads(1);
    make_texture(TextureMode::Texture, &source, &texture, &settings).unwrap_err();
    let settings = settings.with_color_config(config.to_str().unwrap());
    make_texture(TextureMode::Texture, &source, &texture, &settings).unwrap();
    assert_eq!(first(&ImageBuf::from_path(&texture).unwrap()), 0.5);
}

#[test]
fn the_thread_count_does_not_change_the_result() {
    let mut ramp = ImageBuf::new(&ImageSpec::new(300, 200, 3, PixelFormat::F32).unwrap()).unwrap();
    algo::fill_corners(
        &mut ramp,
        &[0.0, 0.1, 0.2],
        &[1.0, 0.3, 0.2],
        &[0.0, 0.9, 0.4],
        &[0.7, 0.8, 0.9],
        None,
    )
    .unwrap();
    let result = |count| {
        let mut smaller =
            ImageBuf::new(&ImageSpec::new(97, 61, 3, PixelFormat::F32).unwrap()).unwrap();
        algo::with_threads(count, || {
            algo::resize(&mut smaller, &ramp, Some("lanczos3"), None, None)
        })
        .unwrap();
        let mut pixels = vec![0.0_f32; 97 * 61 * 3];
        let whole = smaller.spec().unwrap().data_window().unwrap();
        smaller.get_pixels_into(whole, &mut pixels).unwrap();
        pixels
    };
    let one = result(1);
    for count in [0, 2, 7, u32::MAX] {
        assert_eq!(result(count), one, "{count} threads");
    }
}

#[test]
fn every_wrap_mode_reaches_a_warp() {
    let mut source = ImageBuf::new(&ImageSpec::new(4, 1, 1, PixelFormat::F32).unwrap()).unwrap();
    let whole = source.spec().unwrap().data_window().unwrap();
    source.set_pixels(whole, &[1.0_f32, 2.0, 3.0, 4.0]).unwrap();
    // Shifted right by two, so the first two pixels come from outside.
    let shift = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 2.0, 0.0, 1.0];
    for (wrap, expected) in [
        (WrapMode::Default, [0.0, 0.0]),
        (WrapMode::Black, [0.0, 0.0]),
        (WrapMode::Clamp, [1.0, 1.0]),
        (WrapMode::Periodic, [3.0, 4.0]),
        (WrapMode::Mirror, [2.0, 1.0]),
    ] {
        let options = WarpOptions::default()
            .with_filter(Some("box"))
            .with_filter_width(Some(1.0))
            .with_wrap(wrap);
        let mut result = ImageBuf::empty().unwrap();
        algo::warp(&mut result, &source, &shift, &options, None).unwrap();
        let read = |x| result.channel_at(x, 0, 0, WrapMode::Black).unwrap();
        assert_eq!([read(0), read(1)], expected, "{wrap}");
        // The same answer that a point read gives.
        let point = |x| source.channel_at(x, 0, 0, wrap).unwrap();
        assert_eq!([point(-2), point(-1)], expected, "{wrap}");
    }
}

#[test]
fn a_path_can_be_any_kind_of_string() {
    let directory = common::ScratchDir::new("call_options_paths");
    let path: PathBuf = directory.file("image.exr");
    let text: String = path.to_str().unwrap().to_owned();
    filled(0.5).write(text.as_str()).unwrap();
    ImageBuf::from_path(text.as_str()).unwrap();
    ImageBuf::from_path(&text).unwrap();
    ImageBuf::from_path(&path).unwrap();
    ImageBuf::from_path(path.as_path()).unwrap();
    ImageInput::from_path(path).unwrap();
}
