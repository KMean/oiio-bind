//! The numbers OpenImageIO reports for its enums, and the coordinates its wrap
//! functions cannot take.

use oiio_sys::imagebuf::{self, IBStorage, WrapMode};
use oiio_sys::imageio;
use oiio_sys::typedesc::{self, Aggregate, BaseType, TypeDesc, UnknownValue, VecSemantics};

/// A TypeDesc holds plain bytes, so safe code can put any number in it.
#[test]
fn a_number_outside_an_enum_is_not_a_value_of_it() {
    let mut desc: TypeDesc = typedesc::typedesc_new(
        BaseType::Float32,
        Aggregate::Matrix44,
        VecSemantics::Color,
        0,
    );
    assert_eq!(
        Aggregate::try_from(typedesc::typedesc_aggregate(&desc)),
        Ok(Aggregate::Matrix44)
    );
    desc.basetype = 200;
    desc.aggregate = 5;
    desc.vecsemantics = 99;
    assert_eq!(
        BaseType::try_from(typedesc::typedesc_basetype(&desc)),
        Err(UnknownValue(200))
    );
    assert_eq!(
        Aggregate::try_from(typedesc::typedesc_aggregate(&desc)),
        Err(UnknownValue(5))
    );
    assert_eq!(
        VecSemantics::try_from(typedesc::typedesc_vecsemantics(&desc)),
        Err(UnknownValue(99))
    );
    // The value that only counts the others is not a type.
    assert!(BaseType::try_from(BaseType::LastBase as u8).is_err());
}

#[test]
fn storage_and_wrap_modes_convert_from_their_numbers() {
    let image = imagebuf::imagebuf_default();
    assert_eq!(
        IBStorage::try_from(imagebuf::imagebuf_storage(&image)),
        Ok(IBStorage::UNINITIALIZED)
    );
    for (name, mode) in [
        ("black", WrapMode::WrapBlack),
        ("clamp", WrapMode::WrapClamp),
        ("periodic", WrapMode::WrapPeriodic),
        ("mirror", WrapMode::WrapMirror),
    ] {
        assert_eq!(
            WrapMode::try_from(imagebuf::wrapmode_from_string(name)),
            Ok(mode)
        );
    }
    assert!(WrapMode::try_from(WrapMode::_WrapLast as i32).is_err());
}

/// They divide by the width and subtract the origin in `int`.
#[test]
fn wrapping_refuses_what_it_cannot_compute() {
    type Wrap = fn(&mut i32, i32, i32) -> bool;
    let wraps: [Wrap; 5] = [
        imageio::wrap_black,
        imageio::wrap_clamp,
        imageio::wrap_periodic,
        imageio::wrap_periodic_pow2,
        imageio::wrap_mirror,
    ];
    for wrap in wraps {
        for (start, origin, width) in [
            (3, 0, 0),
            (3, 0, -4),
            (i32::MIN, 1, 4),
            (i32::MIN, 0, 4),
            (0, i32::MAX, 4),
        ] {
            let mut coordinate = start;
            assert!(!wrap(&mut coordinate, origin, width));
            assert_eq!(coordinate, start);
        }
    }
    let mut coordinate = 5;
    assert!(imageio::wrap_periodic(&mut coordinate, 0, 4));
    assert_eq!(coordinate, 1);
    assert!(!imageio::wrap_periodic_pow2(&mut coordinate, 0, 3));
    coordinate = -1;
    assert!(imageio::wrap_mirror(&mut coordinate, 0, 4));
    assert_eq!(coordinate, 0);
}
