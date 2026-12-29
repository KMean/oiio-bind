//! Metadata with a type of its own: matrices, fractions, time codes, and
//! numbers of every other type.

mod common;

use common::{corpus_path, ScratchDir, EXR_IMAGES, OIIO_IMAGES};
use oiio::{
    AttributeValue, ErrorKind, ImageBuf, ImageInput, ImageOutput, ImageSpec, PixelFormat, Rational,
    TimeCode,
};

/// The value as it comes back from OpenImageIO, through an image in memory.
fn stored(value: &AttributeValue) -> AttributeValue {
    let spec = ImageSpec::new(1, 1, 1, PixelFormat::U8)
        .unwrap()
        .with_attribute("probe", value.clone());
    let image = ImageBuf::new(&spec).unwrap();
    image.spec().unwrap().attribute("probe").unwrap().clone()
}

/// The text OpenImageIO prints for a value of these words.
fn printed(type_name: &str, words: [u32; 2]) -> String {
    use oiio_sys::imageio;
    let mut spec = imageio::imagespec_from_resolution(1, 1, 1);
    let bytes = words.map(u32::to_ne_bytes).concat();
    assert!(imageio::imagespec_attribute_set_bytes(
        spec.pin_mut(),
        "probe",
        type_name,
        &bytes
    ));
    imageio::imagespec_attribute_to_string(&spec, "probe")
}

fn numbered(count: usize) -> Vec<f64> {
    (0..count).map(|index| index as f64 * 0.5 - 1.0).collect()
}

#[test]
fn every_variant_comes_back_as_it_went_in() {
    let ramp = |index: usize| index as f32 * 0.25;
    for value in [
        AttributeValue::Matrix33(std::array::from_fn(ramp)),
        AttributeValue::Matrix44(std::array::from_fn(ramp)),
        AttributeValue::from(Rational::new(24000, 1001)),
        AttributeValue::from(Rational::new(-1, 0)),
        AttributeValue::from(TimeCode::new(23, 59, 58, 29).unwrap()),
        AttributeValue::from(TimeCode::from_packed(u32::MAX, 0x1234_5678)),
    ] {
        assert!(value.is_writable(), "{value:?}");
        assert_eq!(stored(&value), value);
    }
}

#[test]
fn an_openexr_file_keeps_them() {
    let scratch = ScratchDir::new("typed_metadata");
    let path = scratch.file("metadata.exr");
    let time_code = TimeCode::new(1, 2, 3, 4)
        .unwrap()
        .with_drop_frame(true)
        .with_user_data(7);
    let matrix = AttributeValue::Matrix44(std::array::from_fn(|index| index as f32));
    let small = AttributeValue::Matrix33(std::array::from_fn(|index| index as f32));
    let centre = AttributeValue::from_numbers("float2", &[0.5, -0.25]).unwrap();
    let spec = ImageSpec::new(2, 2, 1, PixelFormat::F32)
        .unwrap()
        .with_attribute("smpte:TimeCode", time_code)
        .with_attribute("FramesPerSecond", Rational::new(30000, 1001))
        .with_attribute("worldToCamera", matrix.clone())
        .with_attribute("smallMatrix", small.clone())
        .with_attribute("screenWindowCenter", centre.clone());
    let mut output = ImageOutput::create(&path, &spec).unwrap();
    output.write_image(&[0.0_f32; 4]).unwrap();
    output.close().unwrap();

    let read = ImageInput::from_path(&path).unwrap().image_spec().unwrap();
    let attribute = |name: &str| read.attribute(name).unwrap_or_else(|| panic!("no {name}"));
    assert_eq!(attribute("smpte:TimeCode").as_time_code(), Some(time_code));
    assert_eq!(
        attribute("FramesPerSecond").as_rational(),
        Some(Rational::new(30000, 1001))
    );
    assert_eq!(attribute("worldToCamera"), &matrix);
    assert_eq!(attribute("smallMatrix"), &small);
    assert_eq!(attribute("screenWindowCenter"), &centre);
}

#[test]
fn a_time_code_has_its_parts() {
    let time_code = TimeCode::new(12, 34, 56, 27).unwrap();
    // Two decimal digits to a byte.
    assert_eq!(time_code.packed(), [0x1234_5627, 0]);
    assert_eq!(
        [
            time_code.hours(),
            time_code.minutes(),
            time_code.seconds(),
            time_code.frame()
        ],
        [12, 34, 56, 27]
    );
    assert_eq!(time_code.to_string(), "12:34:56:27");

    let dropping = time_code.with_drop_frame(true);
    assert!(dropping.drop_frame() && !time_code.drop_frame());
    assert_eq!(dropping.to_string(), "12:34:56:27");
    assert_eq!(dropping.with_drop_frame(false), time_code);
    assert_eq!(time_code.with_user_data(9).user_data(), 9);

    for (hours, minutes, seconds, frame) in
        [(24, 0, 0, 0), (0, 60, 0, 0), (0, 0, 60, 0), (0, 0, 0, 30)]
    {
        let error = TimeCode::new(hours, minutes, seconds, frame).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidArgument, "{error:?}");
    }
}

#[test]
fn a_time_code_prints_as_openimageio_prints_it() {
    // Every bit alone and then some, valid digits or not.
    let words = (0..32)
        .map(|bit| 1_u32 << bit)
        .chain([0, u32::MAX, 0x2359_5929, 0xdead_beef]);
    for word in words {
        let time_code = TimeCode::from_packed(word, 0);
        assert_eq!(
            time_code.to_string(),
            printed("timecode", [word, 0]),
            "{word:#x}"
        );
    }
}

#[test]
fn a_fraction_with_no_denominator_has_no_value() {
    assert_eq!(Rational::new(1, 0).to_f64(), None);
    assert_eq!(Rational::new(50, 2).to_f64(), Some(25.0));
    assert_eq!(Rational::new(24000, 1001).to_string(), "24000/1001");
    assert_eq!(printed("rational", [3, 4]), Rational::new(3, 4).to_string());
}

#[test]
fn numbers_of_every_type_can_be_written_and_read() {
    for (type_name, numbers) in [
        ("uint8", vec![255.0]),
        ("int8", vec![-128.0]),
        ("uint16", vec![65535.0]),
        ("int16", vec![-32768.0]),
        ("uint", vec![4294967295.0]),
        ("int", vec![-2147483648.0]),
        ("uint64", vec![9007199254740992.0]),
        ("int64", vec![-9007199254740992.0]),
        ("half", vec![0.5]),
        ("float", vec![0.25]),
        ("double", vec![0.1]),
        ("float2", numbered(2)),
        ("point", numbered(3)),
        ("color", numbered(3)),
        ("vector4", numbered(4)),
        ("matrix33", numbered(9)),
        ("matrix", numbered(16)),
        ("box2i", vec![0.0, 1.0, 2.0, 3.0]),
        ("rational", vec![24.0, 1.0]),
        ("timecode", vec![1.0, 2.0]),
        ("keycode", vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]),
        ("float[5]", numbered(5)),
        ("matrix[2]", numbered(32)),
    ] {
        let value = AttributeValue::from_numbers(type_name, &numbers)
            .unwrap_or_else(|error| panic!("{type_name}: {error}"));
        assert_eq!(
            value.numbers().as_ref(),
            Some(&numbers),
            "{type_name}: {value:?}"
        );
        assert!(!value.to_string().is_empty(), "{type_name}");
        assert_eq!(stored(&value), value, "{type_name}");
        // `Int`, `Float` and the like, and never an `Other` that hides one.
        let has_variant = matches!(
            type_name,
            "int" | "float" | "matrix33" | "matrix" | "rational" | "timecode"
        );
        assert_eq!(
            !matches!(value, AttributeValue::Other { .. }),
            has_variant,
            "{type_name}"
        );
    }
}

/// OpenImageIO prints more type names than it reads. A file with one of the
/// others could not be written again.
#[test]
fn every_printed_type_name_can_be_written() {
    for (type_name, count) in [
        ("point2", 2),
        ("vector2i", 2),
        ("vector3i", 3),
        ("vector2d", 2),
        ("matrixd", 16),
        ("matrix33d", 9),
        ("colormatrix33", 9),
        ("box2d", 4),
        ("point2[3]", 6),
        ("vector2i[4]", 8),
        ("box3d[2]", 12),
    ] {
        let numbers: Vec<f64> = (0..count).map(f64::from).collect();
        let value = AttributeValue::from_numbers(type_name, &numbers)
            .unwrap_or_else(|error| panic!("{type_name}: {error}"));
        let AttributeValue::Other {
            type_name: printed, ..
        } = &value
        else {
            panic!("{type_name}: {value:?}");
        };
        assert_eq!(printed, type_name);
        assert!(value.is_writable(), "{type_name}");
        assert_eq!(value.numbers(), Some(numbers), "{type_name}");
        assert_eq!(stored(&value), value, "{type_name}");
    }
    for type_name in [
        "point2[]",
        "point2[0]",
        "point2[-1]",
        "point2[2",
        "point2[2]x",
        "point2 ",
        "point2[99999999]",
        "d",
        "2",
    ] {
        assert!(
            AttributeValue::from_numbers(type_name, &[1.0, 2.0]).is_err(),
            "{type_name}"
        );
    }
}

#[test]
fn numbers_that_do_not_fit_are_refused() {
    for (type_name, numbers) in [
        ("uint8", vec![256.0]),
        ("uint8", vec![-1.0]),
        ("int", vec![0.5]),
        ("int", vec![f64::NAN]),
        ("uint64", vec![18446744073709551616.0]),
        ("float", vec![f64::MAX]),
        ("half", vec![1.0e6]),
        ("float2", vec![1.0]),
        ("float2", vec![]),
        ("matrix", numbered(9)),
        ("float[]", vec![1.0]),
        ("float[-1]", vec![1.0]),
        ("string", vec![1.0]),
        ("pointer", vec![1.0]),
        ("ustringhash", vec![1.0]),
        ("unknown", vec![1.0]),
        ("no such type", vec![1.0]),
        ("", vec![1.0]),
    ] {
        let error = AttributeValue::from_numbers(type_name, &numbers)
            .expect_err(&format!("{type_name:?} took {numbers:?}"));
        assert_eq!(
            error.kind(),
            ErrorKind::InvalidArgument,
            "{type_name:?}: {error:?}"
        );
    }
    // What a float cannot hold exactly is rounded, and infinity is a float.
    let rounded = AttributeValue::from_numbers("float", &[0.1]).unwrap();
    assert_eq!(rounded.as_float(), Some(0.1));
    let infinite = AttributeValue::from_numbers("half", &[f64::INFINITY]).unwrap();
    assert_eq!(infinite.numbers(), Some(vec![f64::INFINITY]));
}

#[test]
fn an_integer_is_read_whatever_its_type() {
    for type_name in [
        "uint8", "int8", "uint16", "int16", "uint", "int", "uint64", "int64",
    ] {
        let value = AttributeValue::from_numbers(type_name, &[6.0]).unwrap();
        assert_eq!(value.as_int(), Some(6), "{type_name}");
    }
    let large = AttributeValue::from_numbers("uint", &[4294967295.0]).unwrap();
    assert_eq!(large.as_int(), None);
    for (type_name, numbers) in [
        ("float", vec![6.0]),
        ("int[1]", vec![6.0]),
        ("vector2i", vec![6.0, 7.0]),
    ] {
        let value = AttributeValue::from_numbers(type_name, &numbers).unwrap();
        assert_eq!(value.as_int(), None, "{type_name}");
    }

    // A 64-bit integer that no f64 equals is an integer too large for as_int,
    // and numbers does not round it.
    let exact = AttributeValue::Other {
        type_name: "uint64".to_owned(),
        value: String::new(),
        bytes: u64::MAX.to_ne_bytes().to_vec(),
    };
    assert_eq!((exact.as_int(), exact.numbers()), (None, None));
}

#[test]
fn a_value_built_wrong_has_no_numbers() {
    for (type_name, length) in [
        ("float2", 4),
        ("uint16", 4),
        ("uint16", 0),
        ("float[]", 4),
        ("string", 8),
        ("?", 4),
    ] {
        let value = AttributeValue::Other {
            type_name: type_name.to_owned(),
            value: String::new(),
            bytes: vec![0; length],
        };
        assert_eq!(
            (value.as_int(), value.numbers()),
            (None, None),
            "{type_name}"
        );
    }
    assert_eq!(AttributeValue::from("1").numbers(), None);
}

#[test]
fn real_files_have_them() {
    if let Some(path) = corpus_path(OIIO_IMAGES, "tahoe-gps.jpg") {
        let spec = ImageInput::from_path(path).unwrap().image_spec().unwrap();
        let orientation = spec.attribute("Orientation").unwrap();
        assert!(
            matches!(orientation, AttributeValue::Other { .. }),
            "{orientation:?}"
        );
        assert_eq!(orientation.as_int(), Some(1));
        let latitude = spec.attribute("GPS:Latitude").unwrap().numbers().unwrap();
        assert_eq!(latitude.len(), 3);
        assert_eq!(latitude[..2], [39.0, 18.0]);
    }
    if let Some(path) = corpus_path(OIIO_IMAGES, "gif/gif_animation.gif") {
        let spec = ImageInput::from_path(path).unwrap().image_spec().unwrap();
        let rate = spec.attribute("FramesPerSecond").unwrap().as_rational();
        assert_eq!(rate, Some(Rational::new(100, 123)));
    }
    if let Some(path) = corpus_path(OIIO_IMAGES, "dpx/dpx_nuke_10bits_rgb.dpx") {
        let spec = ImageInput::from_path(path).unwrap().image_spec().unwrap();
        let time_code = spec.attribute("smpte:TimeCode").unwrap().as_time_code();
        assert_eq!(time_code.unwrap().to_string(), "00:00:00:00");
    }
    if let Some(path) = corpus_path(OIIO_IMAGES, "rla/ginsu_a_nc10.rla") {
        let spec = ImageInput::from_path(path).unwrap().image_spec().unwrap();
        let red = spec.attribute("rla:RedChroma").unwrap().clone();
        assert_eq!(red.numbers().unwrap().len(), 2);
        let image = ImageBuf::new(&spec).unwrap();
        assert_eq!(image.spec().unwrap().attribute("rla:RedChroma"), Some(&red));
    }
    if let Some(path) = corpus_path(EXR_IMAGES, "ScanLines/Tree.exr") {
        let spec = ImageInput::from_path(path).unwrap().image_spec().unwrap();
        let centre = spec.attribute("screenWindowCenter").unwrap();
        assert_eq!(centre.numbers().unwrap().len(), 2);
    }
}
