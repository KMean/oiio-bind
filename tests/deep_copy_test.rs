//! Copies of deep images hold what the original holds, whichever part of the
//! file it came from and whatever was changed since.

mod common;

use std::path::{Path, PathBuf};

use common::ScratchDir;
use oiio::algo::{self, ChannelSource};
use oiio::{AttributeValue, DeepImage, ImageBuf, ImageOutput, ImageSpec, PixelFormat, Result};

const SIZE: i32 = 4;

/// Two parts of one sample in every pixel, 1.0 in the first and 2.0 in the
/// second.
fn two_parts(scratch: &ScratchDir) -> PathBuf {
    let part = |name: &str| {
        ImageSpec::new(SIZE as u32, SIZE as u32, 2, PixelFormat::F32)
            .and_then(|spec| spec.with_channel_names(["A", "Z"]))
            .unwrap()
            .with_attribute("oiio:subimagename", name)
            .as_deep()
    };
    let parts = [part("one"), part("two")];
    let path = scratch.file("parts.exr");
    let mut output = ImageOutput::create_multi_subimage(&path, &parts).unwrap();
    for (index, spec) in parts.iter().enumerate() {
        if index > 0 {
            output.append_subimage(spec).unwrap();
        }
        let mut deep = DeepImage::new(spec).unwrap();
        for y in 0..SIZE {
            for x in 0..SIZE {
                deep.set_sample_count(x, y, 1).unwrap();
            }
        }
        for y in 0..SIZE {
            for x in 0..SIZE {
                for channel in 0..2 {
                    deep.set_value(x, y, channel, 0, 1.0 + index as f32)
                        .unwrap();
                }
            }
        }
        output.write_deep_image(&deep).unwrap();
    }
    output.close().unwrap();
    path
}

fn second_part(path: &Path) -> ImageBuf {
    ImageBuf::from_path_at(path, 1, 0).unwrap()
}

/// The second part with one sample changed in memory.
fn edited(path: &Path) -> ImageBuf {
    let mut image = second_part(path);
    image.read_at(1, 0, None).unwrap();
    image.set_deep_value(1, 1, 0, 0, 42.0).unwrap();
    image
}

fn assert_second_part(image: &ImageBuf, changed: f32, what: &str) {
    assert_eq!(image.deep_sample_count(1, 1), 1, "{what}");
    assert_eq!(image.deep_value(1, 1, 0, 0).unwrap(), changed, "{what}");
    assert_eq!(image.deep_value(2, 3, 1, 0).unwrap(), 2.0, "{what}");
}

type Call = (&'static str, fn(&mut ImageBuf, &ImageBuf) -> Result<()>);

const COPIES: &[Call] = &[
    ("reorient", |dst, src| algo::reorient(dst, src)),
    ("deepen", |dst, src| algo::deepen(dst, src, 1.0, None)),
    ("channels", |dst, src| {
        let order = [ChannelSource::Channel(0), ChannelSource::Channel(1)];
        algo::channels(dst, src, &order, None)
    }),
    ("copy", |dst, src| algo::copy(dst, src, None, None)),
];

#[test]
fn a_clone_keeps_the_part_of_the_file_it_came_from() {
    let scratch = ScratchDir::new("deepclone");
    let path = two_parts(&scratch);
    let image = second_part(&path);
    assert_second_part(&image.try_clone().unwrap(), 2.0, "not read yet");
    assert_second_part(&image, 2.0, "the original");
    assert_second_part(&image.try_clone().unwrap(), 2.0, "read");
    assert_second_part(&edited(&path).try_clone().unwrap(), 42.0, "edited");

    let first = ImageBuf::from_path(&path).unwrap().try_clone().unwrap();
    assert_eq!(first.deep_value(1, 1, 0, 0).unwrap(), 1.0);
}

#[test]
fn a_clone_keeps_a_change_to_the_description() {
    let scratch = ScratchDir::new("deepclonespec");
    let mut image = second_part(&two_parts(&scratch));
    image.set_orientation(6).unwrap();
    let clone = image.try_clone().unwrap();
    assert_second_part(&clone, 2.0, "clone");
    assert_eq!(
        clone.spec().unwrap().attribute("Orientation"),
        Some(&AttributeValue::Int(6))
    );
}

#[test]
fn a_clone_of_a_part_that_cannot_be_read_is_an_error() {
    let scratch = ScratchDir::new("deepclonegone");
    let path = two_parts(&scratch);
    let image = second_part(&path);
    std::fs::remove_file(&path).unwrap();
    let error = image.try_clone().unwrap_err().to_string();
    assert!(error.contains("could not be read"), "{error}");
}

#[test]
fn an_operation_that_copies_a_deep_image_copies_what_is_in_memory() {
    let scratch = ScratchDir::new("deepcopy");
    let path = two_parts(&scratch);
    for (name, call) in COPIES {
        let mut result = ImageBuf::empty().unwrap();
        call(&mut result, &second_part(&path)).expect(name);
        assert_second_part(&result, 2.0, name);

        let mut result = ImageBuf::empty().unwrap();
        call(&mut result, &edited(&path)).expect(name);
        assert_second_part(&result, 42.0, name);

        // And once more from the copy, written out and read back.
        let written = scratch.file(&format!("{name}.exr"));
        result.write(&written).expect(name);
        assert_second_part(&ImageBuf::from_path(&written).unwrap(), 42.0, name);
    }
}
