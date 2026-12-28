//! What the deep-data shims refuse, so that calling them safely is safe.
//!
//! Unlike samples()/capacity()/data_ptr()/deep_value(), DeepData::insert_samples
//! and erase_samples index m_nsamples[pixel] / m_capacity[pixel] with no check
//! of their own, so an out-of-range pixel used to be a heap read and write past
//! those vectors. The shims now reject it, matching the guarded siblings. This
//! test reaches those two raw shims directly (the safe `oiio` crate never calls
//! them) and confirms an out-of-range pixel is a no-op, not a crash.

use oiio_sys::deepdata;
use oiio_sys::imageio;
use oiio_sys::typedesc::{self, BaseType, TypeDesc};

#[test]
fn out_of_range_pixel_is_a_noop_not_a_heap_write() {
    let float = typedesc::typedesc_from_basetype_arraylen(BaseType::Float32, 0);
    let mut spec = imageio::imagespec_new(4, 4, 2, float);
    imageio::imagespec_set_deep(spec.pin_mut(), true);

    let mut deep = deepdata::deepdata_default();
    let mut error = String::new();
    assert!(deepdata::deepdata_init_from_spec(
        deep.pin_mut(),
        spec.as_ref().unwrap(),
        &mut error
    ));
    assert_eq!(deepdata::deepdata_pixels(deep.as_ref().unwrap()), 16);

    // A valid pixel: set two samples so there is state to protect.
    assert!(deepdata::deepdata_set_samples(
        deep.pin_mut(),
        3,
        2,
        &mut error
    ));
    assert_eq!(deepdata::deepdata_samples(deep.as_ref().unwrap(), 3), 2);

    // Out-of-range pixels, on both operations. If the guard were absent these
    // would index far past the 16-entry vectors; with it they are no-ops and
    // the process survives.
    assert!(deepdata::deepdata_insert_samples(
        deep.pin_mut(),
        1_000_000,
        0,
        4,
        &mut error
    ));
    assert!(deepdata::deepdata_insert_samples(
        deep.pin_mut(),
        -1,
        0,
        4,
        &mut error
    ));
    deepdata::deepdata_erase_samples(deep.pin_mut(), 1_000_000, 0, 1);
    deepdata::deepdata_erase_samples(deep.pin_mut(), -5, 0, 1);

    // Survived, and the valid pixel is untouched.
    assert_eq!(deepdata::deepdata_pixels(deep.as_ref().unwrap()), 16);
    assert_eq!(deepdata::deepdata_samples(deep.as_ref().unwrap(), 3), 2);

    // An in-range insert still works.
    assert!(deepdata::deepdata_insert_samples(
        deep.pin_mut(),
        3,
        2,
        3,
        &mut error
    ));
    assert_eq!(deepdata::deepdata_samples(deep.as_ref().unwrap(), 3), 5);
}

fn number(basetype: BaseType) -> TypeDesc {
    typedesc::typedesc_from_basetype_arraylen(basetype, 0)
}

/// Two pixels of one float channel named Z.
fn two_pixels() -> cxx::UniquePtr<deepdata::DeepData> {
    let mut deep = deepdata::deepdata_default();
    deepdata::deepdata_init(
        deep.pin_mut(),
        2,
        1,
        &[number(BaseType::Float32)],
        &["Z".to_owned()],
    );
    assert_eq!(deepdata::deepdata_pixels(&deep), 2);
    deep
}

fn refused(succeeded: bool, error: &str) {
    assert!(!succeeded);
    assert!(
        error.starts_with(oiio_sys::failure::INVALID_ARGUMENT),
        "{error:?}"
    );
}

/// Without `init`, DeepData has no implementation object, and most of its
/// methods go through the pointer to it.
#[test]
fn deep_data_that_was_never_initialised_answers_empty() {
    let other = two_pixels();
    let mut deep = deepdata::deepdata_default();
    let mut error = String::new();
    for channel in [
        deepdata::deepdata_z_channel(&deep),
        deepdata::deepdata_z_back_channel(&deep),
        deepdata::deepdata_a_channel(&deep),
        deepdata::deepdata_ar_channel(&deep),
        deepdata::deepdata_ag_channel(&deep),
        deepdata::deepdata_ab_channel(&deep),
    ] {
        assert_eq!(channel, -1);
    }
    assert_eq!(deepdata::deepdata_samplesize(&deep), 0);
    assert_eq!(deepdata::deepdata_channelname(&deep, 0), "");
    assert!(!deepdata::deepdata_same_channeltypes(&deep, &other));
    assert!(!deepdata::deepdata_same_channeltypes(&other, &deep));
    assert!(deepdata::deepdata_all_channeltypes(&deep).is_empty());
    assert!(deepdata::deepdata_all_samples(&deep).is_empty());
    assert!(deepdata::deepdata_all_data(&deep).is_empty());
    assert_eq!(deepdata::deepdata_get_pointers(&deep, &mut []), 0);
    assert_eq!(deepdata::deepdata_opaque_z(&deep, 0), f32::MAX);
    assert!(!deepdata::deepdata_opaque_z_depends_on_order(&deep, 0));
    assert!(!deepdata::deepdata_occlusion_cull_depends_on_order(
        &deep, 0
    ));
    assert_eq!(
        deepdata::deepdata_merge_layer_alpha_conflict(&deep, 0, &other, 0),
        ""
    );
    assert!(deepdata::deepdata_mut_data_ptr(deep.pin_mut(), 0, 0, 0).is_null());
    deepdata::deepdata_set_deep_value(deep.pin_mut(), 0, 0, 0, 1.0, &mut error);
    deepdata::deepdata_set_deep_value_uint(deep.pin_mut(), 0, 0, 0, 1, &mut error);
    assert!(!deepdata::deepdata_split(deep.pin_mut(), 0, 1.0));
    deepdata::deepdata_merge_overlaps(deep.pin_mut(), 0);
    deepdata::deepdata_occlusion_cull(deep.pin_mut(), 0);
    let set = deepdata::deepdata_set_all_samples(deep.pin_mut(), &[], &mut error);
    refused(set, &error);
}

/// `init` reads one name for every channel and assigns the types by count.
#[test]
fn an_inconsistent_layout_leaves_no_pixels() {
    let names = ["Z".to_owned()];
    let float = [number(BaseType::Float32)];
    let init = |pixels, channels, types: &[TypeDesc], names: &[String]| {
        let mut deep = two_pixels();
        deepdata::deepdata_init(deep.pin_mut(), pixels, channels, types, names);
        deepdata::deepdata_pixels(&deep)
    };
    assert_eq!(init(3, 1, &float, &names), 3);
    assert_eq!(init(-1, 1, &float, &names), 0);
    assert_eq!(init(2, -1, &float, &names), 0);
    assert_eq!(init(2, 2, &float, &names), 0);
    assert_eq!(init(2, 1, &[], &names), 0);
    assert_eq!(init(2, 1, &[number(BaseType::String)], &names), 0);

    let mut spec = imageio::imagespec_new(2, 2, 3, float[0]);
    imageio::imagespec_set_deep(spec.pin_mut(), true);
    imageio::imagespec_set_channel_names(spec.pin_mut(), &names.to_vec());
    let mut deep = deepdata::deepdata_default();
    let mut error = String::new();
    let allocated = deepdata::deepdata_init_from_spec(deep.pin_mut(), &spec, &mut error);
    refused(allocated, &error);
    assert!(deepdata::deepdata_new_from_spec(&spec).is_null());
}

/// The position and the count become addresses inside OpenImageIO.
#[test]
fn positions_and_counts_outside_a_pixel_are_refused() {
    let mut deep = two_pixels();
    let mut error = String::new();
    let refused_count = deepdata::deepdata_set_samples(deep.pin_mut(), 0, -1, &mut error);
    refused(refused_count, &error);
    let counts = deepdata::deepdata_set_all_samples(deep.pin_mut(), &[1], &mut error);
    refused(counts, &error);
    let counts = deepdata::deepdata_set_all_samples(deep.pin_mut(), &[1, u32::MAX], &mut error);
    refused(counts, &error);

    assert!(deepdata::deepdata_set_all_samples(
        deep.pin_mut(),
        &[3, 1],
        &mut error
    ));
    // Below the sample count, which would leave samples without storage.
    assert!(deepdata::deepdata_set_capacity(
        deep.pin_mut(),
        0,
        1,
        &mut error
    ));
    assert_eq!(deepdata::deepdata_capacity(&deep, 0), 3);
    for (pixel, sample, value) in [(0, 0, 1.0), (0, 1, 2.0), (0, 2, 3.0), (1, 0, 9.0)] {
        assert!(deepdata::deepdata_set_deep_value(
            deep.pin_mut(),
            pixel,
            0,
            sample,
            value,
            &mut error
        ));
    }

    for (position, count) in [(-1, 1), (4, 1), (0, -1), (0, i32::MAX)] {
        let inserted =
            deepdata::deepdata_insert_samples(deep.pin_mut(), 0, position, count, &mut error);
        refused(inserted, &error);
    }
    deepdata::deepdata_erase_samples(deep.pin_mut(), 0, -1, 1);
    deepdata::deepdata_erase_samples(deep.pin_mut(), 0, 3, 1);
    deepdata::deepdata_erase_samples(deep.pin_mut(), 0, 0, -1);
    assert_eq!(deepdata::deepdata_samples(&deep, 0), 3);
    // Two samples follow the position, so two go.
    deepdata::deepdata_erase_samples(deep.pin_mut(), 0, 1, 3);
    assert_eq!(deepdata::deepdata_samples(&deep, 0), 1);
    assert_eq!(deepdata::deepdata_deep_value(&deep, 0, 0, 0), 1.0);
    assert_eq!(deepdata::deepdata_deep_value(&deep, 1, 0, 0), 9.0);
}

/// Samples that were counted and never written have no storage to copy from.
#[test]
fn samples_without_storage_are_copied_as_zeros() {
    let mut source = two_pixels();
    let mut error = String::new();
    assert!(deepdata::deepdata_set_samples(
        source.pin_mut(),
        0,
        2,
        &mut error
    ));
    let mut copy = two_pixels();
    assert!(deepdata::deepdata_copy_deep_pixel(
        copy.pin_mut(),
        1,
        &source,
        0
    ));
    assert_eq!(deepdata::deepdata_samples(&copy, 1), 2);
    assert_eq!(deepdata::deepdata_deep_value(&copy, 1, 0, 1), 0.0);

    let same = [number(BaseType::Float32)];
    let clone = deepdata::deepdata_clone_with_channeltypes(&source, &same);
    assert_eq!(deepdata::deepdata_samples(&clone, 0), 2);
    assert!(
        deepdata::deepdata_clone_with_channeltypes(&source, &[number(BaseType::String)]).is_null()
    );
}
