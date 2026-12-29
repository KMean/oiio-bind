use crate::sys::{self, typedesc::BaseType};
use crate::{Error, Result};

/// A metadata value attached to an [`ImageSpec`](crate::ImageSpec).
///
/// OpenImageIO metadata is dynamically typed. The types that carry a meaning of
/// their own have a variant. Everything else is an [`AttributeValue::Other`],
/// which keeps OpenImageIO's type name and the bytes of the value.
///
/// [`as_int`](Self::as_int) and [`numbers`](Self::numbers) read a number
/// whatever its type, because a file may hold it as another one than expected:
/// the `Orientation` of a JPEG is a `uint16`.
/// [`from_numbers`](Self::from_numbers) builds a value of any numeric type.
///
/// ```
/// use oiio::{AttributeValue, ImageSpec, PixelFormat, Rational, TimeCode};
///
/// # fn main() -> oiio::Result<()> {
/// let spec = ImageSpec::new(64, 64, 3, PixelFormat::F16)?
///     .with_attribute("FramesPerSecond", Rational::new(24000, 1001))
///     .with_attribute("smpte:TimeCode", TimeCode::new(1, 2, 3, 4)?)
///     .with_attribute("screenWindowCenter", AttributeValue::from_numbers("float2", &[0.5, 0.0])?);
///
/// let centre = spec.attribute("screenWindowCenter").and_then(AttributeValue::numbers);
/// assert_eq!(centre, Some(vec![0.5, 0.0]));
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum AttributeValue {
    /// A single 32-bit signed integer.
    Int(i32),
    /// A single 32-bit float.
    Float(f32),
    /// A single string.
    String(String),
    /// Several strings, such as OpenEXR's `multiView`.
    Strings(Vec<String>),
    /// A 3x3 matrix of 32-bit floats, in the order OpenImageIO stores them.
    Matrix33([f32; 9]),
    /// A 4x4 matrix of 32-bit floats, in the order OpenImageIO stores them,
    /// such as OpenEXR's `worldToCamera`.
    Matrix44([f32; 16]),
    /// A fraction, such as `FramesPerSecond`.
    Rational(Rational),
    /// An SMPTE time code, such as `smpte:TimeCode`.
    TimeCode(TimeCode),
    /// Any other OpenImageIO type, carried verbatim.
    ///
    /// The stored bytes are the value exactly as OpenImageIO holds it, so an
    /// attribute this crate does not model, such as a `float2`, a `uint16` or
    /// an ICC profile, still survives being read from one image and written
    /// to another. `value` is only for display, and rounds:
    /// [`numbers`](Self::numbers) reads the value itself.
    ///
    /// A hand-built `Other` is only writable if its bytes match the size its
    /// `type_name` describes and the type is one that means something outside
    /// this process; see [`AttributeValue::is_writable`]. One that is not
    /// makes the write fail rather than vanish. Everything read from a real
    /// file satisfies this, so a round trip never trips it.
    Other {
        /// The OpenImageIO type name, such as `"float2"` or `"uint8[3144]"`.
        type_name: String,
        /// The value as OpenImageIO renders it for display.
        value: String,
        /// The value as OpenImageIO stores it.
        bytes: Vec<u8>,
    },
}

impl AttributeValue {
    /// The integer, when this attribute holds a single one.
    ///
    /// Any integer type will do, signed or not, from 8 to 64 bits. A value
    /// that does not fit an `i32` gives `None`.
    pub fn as_int(&self) -> Option<i32> {
        match self {
            Self::Int(value) => Some(*value),
            Self::Other { type_name, .. } if is_scalar(type_name) => match self.elements()? {
                Elements::Integers(values) => i32::try_from(*values.first()?).ok(),
                Elements::Floats(_) => None,
            },
            _ => None,
        }
    }

    /// The float value, when this attribute holds a single 32-bit float.
    pub fn as_float(&self) -> Option<f32> {
        match self {
            Self::Float(value) => Some(*value),
            _ => None,
        }
    }

    /// The string value, when this attribute holds one.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    /// The fraction, when this attribute holds one.
    pub fn as_rational(&self) -> Option<Rational> {
        match self {
            Self::Rational(value) => Some(*value),
            _ => None,
        }
    }

    /// The time code, when this attribute holds one.
    pub fn as_time_code(&self) -> Option<TimeCode> {
        match self {
            Self::TimeCode(value) => Some(*value),
            _ => None,
        }
    }

    /// Every number in the value, in the order OpenImageIO stores them.
    ///
    /// This reads all the numeric types: a single number gives one entry, a
    /// `float2` two, a matrix nine or sixteen, an array as many as it holds. A
    /// fraction gives its numerator and denominator, and a time code its two
    /// packed words.
    ///
    /// `None` means that the value is not made of numbers, or that a 64-bit
    /// integer in it is not exactly an `f64`.
    pub fn numbers(&self) -> Option<Vec<f64>> {
        let floats = |values: &[f32]| Some(values.iter().copied().map(f64::from).collect());
        match self {
            Self::Int(value) => Some(vec![f64::from(*value)]),
            Self::Float(value) => floats(&[*value]),
            Self::String(_) | Self::Strings(_) => None,
            Self::Matrix33(values) => floats(values),
            Self::Matrix44(values) => floats(values),
            Self::Rational(value) => Some(vec![
                f64::from(value.numerator),
                f64::from(value.denominator),
            ]),
            Self::TimeCode(value) => Some(value.packed().map(f64::from).to_vec()),
            Self::Other { .. } => match self.elements()? {
                Elements::Floats(values) => Some(values),
                Elements::Integers(values) => values
                    .into_iter()
                    .map(|value| {
                        let number = value as f64;
                        (number as i128 == value).then_some(number)
                    })
                    .collect(),
            },
        }
    }

    /// Build a value of a numeric OpenImageIO type, such as `"uint16"`,
    /// `"float2"`, `"color"`, `"box2i"` or `"float[5]"`.
    ///
    /// `numbers` are the ones [`numbers`](Self::numbers) would give back, and
    /// there must be as many as the type holds. A type that has a variant of
    /// its own, such as `"int"` or `"matrix"`, gives that variant.
    ///
    /// It is an error when the type is not known or not numeric, when the count
    /// is wrong, and when a number does not fit: an integer type takes only
    /// whole numbers in its range. A floating point type rounds to its
    /// precision, but a finite number may not become infinite.
    pub fn from_numbers(type_name: &str, numbers: &[f64]) -> Result<Self> {
        let type_desc = sys::imageio::attribute_type_from_name(type_name);
        let base_type = BaseType::try_from(type_desc.basetype)
            .ok()
            .filter(|&base_type| type_desc.arraylen >= 0 && encode(base_type, &[]).is_some());
        let Some(base_type) = base_type else {
            return Err(Error::argument(
                "type_name",
                format!("{type_name:?} is not a numeric type of a known length"),
            ));
        };
        let expected = sys::typedesc::typedesc_basevalues(&type_desc);
        if numbers.len() != expected {
            return Err(Error::argument(
                "numbers",
                format!(
                    "{type_name:?} holds {expected} numbers, got {}",
                    numbers.len()
                ),
            ));
        }
        let bytes = encode(base_type, numbers).ok_or_else(|| {
            Error::argument(
                "numbers",
                format!("one of the numbers does not fit the type {type_name:?}: {numbers:?}"),
            )
        })?;

        // Stored and read back by OpenImageIO, so that the variant and the
        // printed form are the ones a file would give.
        const NAME: &str = "value";
        let mut spec = sys::imageio::imagespec_from_resolution(1, 1, 1);
        let mut pinned = spec.as_mut().ok_or_else(|| {
            Error::out_of_memory("from_numbers", "OpenImageIO returned no specification")
        })?;
        if !sys::imageio::imagespec_attribute_set_bytes(pinned.as_mut(), NAME, type_name, &bytes) {
            return Err(Error::argument(
                "type_name",
                format!("{type_name:?} is not a type an attribute can have"),
            ));
        }
        Ok(Self::read(&pinned, NAME))
    }

    /// The numbers of an [`AttributeValue::Other`].
    fn elements(&self) -> Option<Elements> {
        let Self::Other {
            type_name, bytes, ..
        } = self
        else {
            return None;
        };
        if !self.is_writable() {
            return None;
        }
        let type_desc = sys::imageio::attribute_type_from_name(type_name);
        decode(BaseType::try_from(type_desc.basetype).ok()?, bytes)
    }

    /// Whether this crate can write the attribute back to a file.
    ///
    /// The variants with a type of their own always can. [`AttributeValue::Strings`] can when
    /// it holds at least one string — an empty array has no OpenImageIO type
    /// to be written as, and its write fails. An [`AttributeValue::Other`],
    /// which carries the value's original bytes rather than only its printed
    /// form, is writable when its type name parses, its length is exactly
    /// what that type measures, and the type is one that means anything
    /// outside this process: a string is carried by the `String` variant
    /// instead, and a pointer or a hashed string is a raw process address.
    /// Anything read out of a real file satisfies all of that; a hand-built
    /// value may not.
    pub fn is_writable(&self) -> bool {
        match self {
            // An empty array would be "string[0]", which parses to a scalar
            // string; the write arm refuses it, so this must say so too.
            Self::Strings(values) => !values.is_empty(),
            Self::Other {
                type_name, bytes, ..
            } => {
                !bytes.is_empty()
                    && sys::imageio::attribute_bytes_are_writable(type_name, bytes.len())
            }
            _ => true,
        }
    }

    pub(crate) fn read(spec: &sys::imageio::ImageSpec, name: &str) -> Self {
        let type_desc = sys::imageio::imagespec_attribute_type(spec, name);
        let scalar = type_desc.arraylen == 0
            && type_desc.aggregate == sys::typedesc::Aggregate::Scalar as u8;

        if scalar && type_desc.basetype == BaseType::Int32 as u8 {
            return Self::Int(sys::imageio::imagespec_get_int_attribute(spec, name, 0));
        }
        if scalar && type_desc.basetype == BaseType::Float32 as u8 {
            return Self::Float(sys::imageio::imagespec_get_float_attribute(spec, name, 0.0));
        }
        if type_desc.basetype == BaseType::String as u8 {
            if scalar {
                return Self::String(sys::imageio::imagespec_get_string_attribute(spec, name, ""));
            }
            // A string array holds pointers, not characters, so it is read as
            // strings rather than as bytes.
            return Self::Strings(sys::imageio::imagespec_attribute_strings(spec, name));
        }

        let type_name = sys::typedesc::typedesc_to_str(&type_desc);
        let bytes = sys::imageio::imagespec_attribute_bytes(spec, name);
        Self::from_stored(&type_desc, &bytes).unwrap_or_else(|| Self::Other {
            type_name: type_name.to_owned(),
            value: sys::imageio::imagespec_attribute_to_string(spec, name),
            bytes,
        })
    }

    /// The variant for a type that has one of its own.
    ///
    /// The type is told by its parts, because its printed name depends on the
    /// version: 3.1 calls a fraction `rational2i`.
    fn from_stored(type_desc: &sys::typedesc::TypeDesc, bytes: &[u8]) -> Option<Self> {
        use sys::typedesc::{Aggregate, VecSemantics};

        let parts = (
            BaseType::try_from(type_desc.basetype).ok()?,
            Aggregate::try_from(type_desc.aggregate).ok()?,
            VecSemantics::try_from(type_desc.vecsemantics).ok()?,
            type_desc.arraylen,
        );
        match parts {
            (BaseType::Float32, Aggregate::Matrix33, VecSemantics::NoSemantics, 0) => {
                Some(Self::Matrix33(words(bytes, f32::from_ne_bytes)?))
            }
            (BaseType::Float32, Aggregate::Matrix44, VecSemantics::NoSemantics, 0) => {
                Some(Self::Matrix44(words(bytes, f32::from_ne_bytes)?))
            }
            (BaseType::Int32, Aggregate::Vec2, VecSemantics::Rational, 0) => {
                let [numerator, denominator] = words(bytes, i32::from_ne_bytes)?;
                Some(Self::Rational(Rational::new(numerator, denominator)))
            }
            (BaseType::UInt32, Aggregate::Scalar, VecSemantics::Timecode, 2) => {
                let [time_and_flags, user_data] = words(bytes, u32::from_ne_bytes)?;
                Some(Self::TimeCode(TimeCode::from_packed(
                    time_and_flags,
                    user_data,
                )))
            }
            _ => None,
        }
    }

    pub(crate) fn write(
        &self,
        mut spec: std::pin::Pin<&mut sys::imageio::ImageSpec>,
        name: &str,
    ) -> Result<()> {
        // OpenImageIO ends a name at its first NUL.
        if name.contains('\0') {
            return Err(Error::argument(
                "name",
                format!("the attribute name {name:?} contains a NUL character"),
            ));
        }
        match self {
            Self::Int(value) => sys::imageio::imagespec_attribute_int(spec, name, *value),
            Self::Float(value) => sys::imageio::imagespec_attribute_float(spec, name, *value),
            Self::String(value) => sys::imageio::imagespec_attribute_string(spec, name, value),
            Self::Strings(values) => {
                let type_name = format!("string[{}]", values.len());
                // The shim reports whether it stored the array, and an empty
                // one it cannot: "string[0]" parses to a scalar string whose
                // element count is one, not zero, so the length check fails.
                // Discarding the bool, as the Other arm used to, would drop the
                // attribute with nothing said.
                if !sys::imageio::imagespec_attribute_set_strings(
                    spec.as_mut(),
                    name,
                    &type_name,
                    values,
                ) {
                    return Err(Error::argument(
                        "value",
                        format!(
                            "attribute {name:?} could not be written as {type_name:?}; \
                         a string attribute needs at least one value"
                        ),
                    ));
                }
            }
            Self::Matrix33(values) => {
                set_bytes(
                    spec,
                    name,
                    "matrix33",
                    &values.map(f32::to_ne_bytes).concat(),
                )?;
            }
            Self::Matrix44(values) => {
                set_bytes(spec, name, "matrix", &values.map(f32::to_ne_bytes).concat())?;
            }
            Self::Rational(value) => {
                let words = [value.numerator, value.denominator];
                set_bytes(
                    spec,
                    name,
                    "rational",
                    &words.map(i32::to_ne_bytes).concat(),
                )?;
            }
            Self::TimeCode(value) => {
                let words = value.packed();
                set_bytes(
                    spec,
                    name,
                    "timecode",
                    &words.map(u32::to_ne_bytes).concat(),
                )?;
            }
            Self::Other {
                type_name, bytes, ..
            } => set_bytes(spec, name, type_name, bytes)?,
        }
        Ok(())
    }
}

/// Store a value from its bytes, so nothing is lost to the rounding in the
/// printed form.
///
/// The shim refuses a payload that does not measure what the type says, an
/// array with no concrete length, and types that carry a process address.
fn set_bytes(
    spec: std::pin::Pin<&mut sys::imageio::ImageSpec>,
    name: &str,
    type_name: &str,
    bytes: &[u8],
) -> Result<()> {
    if sys::imageio::imagespec_attribute_set_bytes(spec, name, type_name, bytes) {
        return Ok(());
    }
    Err(Error::argument(
        "value",
        format!(
            "attribute {name:?} declares type {type_name:?} and carries {} bytes, \
             which that type cannot hold",
            bytes.len()
        ),
    ))
}

/// Exactly `N` four-byte words, or nothing.
fn words<T: Copy + Default, const N: usize>(
    bytes: &[u8],
    word: fn([u8; 4]) -> T,
) -> Option<[T; N]> {
    let mut values = [T::default(); N];
    if bytes.len() != N * 4 {
        return None;
    }
    for (value, chunk) in values.iter_mut().zip(bytes.chunks_exact(4)) {
        *value = word(chunk.try_into().ok()?);
    }
    Some(values)
}

/// Whether a type name stands for one value, not an array or an aggregate.
fn is_scalar(type_name: &str) -> bool {
    let type_desc = sys::imageio::attribute_type_from_name(type_name);
    type_desc.arraylen == 0 && type_desc.aggregate == sys::typedesc::Aggregate::Scalar as u8
}

/// The numbers of a value, without loss.
enum Elements {
    Integers(Vec<i128>),
    Floats(Vec<f64>),
}

/// The numbers in the bytes of a value, or `None` for a type without numbers.
fn decode(base_type: BaseType, bytes: &[u8]) -> Option<Elements> {
    macro_rules! each {
        ($kind:ident, $number:ty, $into:ty) => {
            Some(Elements::$kind(
                bytes
                    .chunks_exact(std::mem::size_of::<$number>())
                    .map(|chunk| {
                        let bytes = chunk.try_into().expect("the chunks have this size");
                        <$into>::from(<$number>::from_ne_bytes(bytes))
                    })
                    .collect(),
            ))
        };
    }
    match base_type {
        BaseType::UInt8 => each!(Integers, u8, i128),
        BaseType::Int8 => each!(Integers, i8, i128),
        BaseType::Uint16 => each!(Integers, u16, i128),
        BaseType::Int16 => each!(Integers, i16, i128),
        BaseType::UInt32 => each!(Integers, u32, i128),
        BaseType::Int32 => each!(Integers, i32, i128),
        BaseType::UInt64 => each!(Integers, u64, i128),
        BaseType::Int64 => each!(Integers, i64, i128),
        BaseType::Float16 => each!(Floats, half::f16, f64),
        BaseType::Float32 => each!(Floats, f32, f64),
        BaseType::Float64 => each!(Floats, f64, f64),
        _ => None,
    }
}

/// The bytes of a value made of these numbers, or `None` when the type has no
/// numbers or one of them does not fit it.
fn encode(base_type: BaseType, numbers: &[f64]) -> Option<Vec<u8>> {
    macro_rules! whole {
        ($number:ty) => {
            numbers
                .iter()
                .map(|&number| {
                    // A cast to i128 saturates, and drops a fraction.
                    let whole = number as i128;
                    if whole as f64 != number {
                        return None;
                    }
                    Some(<$number>::try_from(whole).ok()?.to_ne_bytes())
                })
                .collect::<Option<Vec<_>>>()
                .map(|values| values.concat())
        };
    }
    macro_rules! rounded {
        ($number:ty, $convert:expr) => {
            numbers
                .iter()
                .map(|&number| {
                    let value: $number = $convert(number);
                    (value.is_infinite() == number.is_infinite()).then(|| value.to_ne_bytes())
                })
                .collect::<Option<Vec<_>>>()
                .map(|values| values.concat())
        };
    }
    match base_type {
        BaseType::UInt8 => whole!(u8),
        BaseType::Int8 => whole!(i8),
        BaseType::Uint16 => whole!(u16),
        BaseType::Int16 => whole!(i16),
        BaseType::UInt32 => whole!(u32),
        BaseType::Int32 => whole!(i32),
        BaseType::UInt64 => whole!(u64),
        BaseType::Int64 => whole!(i64),
        BaseType::Float16 => rounded!(half::f16, half::f16::from_f64),
        BaseType::Float32 => rounded!(f32, |number| number as f32),
        BaseType::Float64 => rounded!(f64, |number| number),
        _ => None,
    }
}

/// A fraction of two integers, as metadata records a frame rate.
///
/// It is kept as written: `50/2` and `25/1` are different values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rational {
    /// The number above the line.
    pub numerator: i32,
    /// The number below the line. A file can hold a zero here.
    pub denominator: i32,
}

impl Rational {
    /// The fraction `numerator / denominator`.
    pub const fn new(numerator: i32, denominator: i32) -> Self {
        Self {
            numerator,
            denominator,
        }
    }

    /// The value of the fraction, or `None` when the denominator is zero.
    pub fn to_f64(self) -> Option<f64> {
        (self.denominator != 0).then(|| f64::from(self.numerator) / f64::from(self.denominator))
    }
}

impl std::fmt::Display for Rational {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}/{}", self.numerator, self.denominator)
    }
}

/// An SMPTE time code: an hour, a minute, a second and a frame, with flags and
/// 32 bits of user data.
///
/// The value is the two packed words that OpenEXR and DPX files hold, with the
/// time in binary coded decimal. A file can hold digits that are no time at
/// all, and those come back as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TimeCode {
    time_and_flags: u32,
    user_data: u32,
}

impl TimeCode {
    const DROP_FRAME: u32 = 1 << 6;

    /// The time code of a frame, with no flags and no user data.
    ///
    /// The hour is at most 23, the minute and the second at most 59, and the
    /// frame at most 29. A larger one is an error.
    pub fn new(hours: u32, minutes: u32, seconds: u32, frame: u32) -> Result<Self> {
        let mut time_and_flags = 0;
        for (name, value, largest, shift) in [
            ("hours", hours, 23, 24),
            ("minutes", minutes, 59, 16),
            ("seconds", seconds, 59, 8),
            ("frame", frame, 29, 0),
        ] {
            if value > largest {
                return Err(Error::argument(
                    name,
                    format!("a time code goes up to {largest} here, got {value}"),
                ));
            }
            time_and_flags |= (((value / 10) << 4) | (value % 10)) << shift;
        }
        Ok(Self::from_packed(time_and_flags, 0))
    }

    /// The time code in the two words a file holds: the time with its flags,
    /// and the user data.
    pub const fn from_packed(time_and_flags: u32, user_data: u32) -> Self {
        Self {
            time_and_flags,
            user_data,
        }
    }

    /// The two words a file holds: the time with its flags, and the user data.
    pub const fn packed(self) -> [u32; 2] {
        [self.time_and_flags, self.user_data]
    }

    /// The hour.
    pub const fn hours(self) -> u32 {
        self.decimal(24, 0x3)
    }

    /// The minute.
    pub const fn minutes(self) -> u32 {
        self.decimal(16, 0x7)
    }

    /// The second.
    pub const fn seconds(self) -> u32 {
        self.decimal(8, 0x7)
    }

    /// The frame within the second.
    pub const fn frame(self) -> u32 {
        self.decimal(0, 0x3)
    }

    /// Whether the drop frame flag is set, as 29.97 frames per second video
    /// uses it. Time codes for 24 and 25 frames per second leave it clear.
    pub const fn drop_frame(self) -> bool {
        self.time_and_flags & Self::DROP_FRAME != 0
    }

    /// The same time code with the drop frame flag set or cleared.
    #[must_use]
    pub const fn with_drop_frame(mut self, drop_frame: bool) -> Self {
        self.time_and_flags &= !Self::DROP_FRAME;
        if drop_frame {
            self.time_and_flags |= Self::DROP_FRAME;
        }
        self
    }

    /// The 32 bits of user data.
    pub const fn user_data(self) -> u32 {
        self.user_data
    }

    /// The same time code with other user data.
    #[must_use]
    pub const fn with_user_data(mut self, user_data: u32) -> Self {
        self.user_data = user_data;
        self
    }

    /// Two decimal digits, the tens of which have only the bits in the mask.
    const fn decimal(self, shift: u32, tens: u32) -> u32 {
        let bits = self.time_and_flags >> shift;
        (bits & 0xf) + 10 * ((bits >> 4) & tens)
    }
}

impl std::fmt::Display for TimeCode {
    /// `hours:minutes:seconds:frame`, two digits each.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{:02}:{:02}:{:02}:{:02}",
            self.hours(),
            self.minutes(),
            self.seconds(),
            self.frame()
        )
    }
}

impl From<Rational> for AttributeValue {
    fn from(value: Rational) -> Self {
        Self::Rational(value)
    }
}

impl From<TimeCode> for AttributeValue {
    fn from(value: TimeCode) -> Self {
        Self::TimeCode(value)
    }
}

impl From<i32> for AttributeValue {
    fn from(value: i32) -> Self {
        Self::Int(value)
    }
}

impl From<f32> for AttributeValue {
    fn from(value: f32) -> Self {
        Self::Float(value)
    }
}

impl From<&str> for AttributeValue {
    fn from(value: &str) -> Self {
        Self::String(value.to_owned())
    }
}

impl From<String> for AttributeValue {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl std::fmt::Display for AttributeValue {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Int(value) => write!(formatter, "{value}"),
            Self::Float(value) => write!(formatter, "{value}"),
            Self::String(value) => formatter.write_str(value),
            Self::Strings(values) => formatter.write_str(&values.join(", ")),
            Self::Matrix33(values) => write_numbers(formatter, values),
            Self::Matrix44(values) => write_numbers(formatter, values),
            Self::Rational(value) => value.fmt(formatter),
            Self::TimeCode(value) => value.fmt(formatter),
            Self::Other { value, .. } => formatter.write_str(value),
        }
    }
}

fn write_numbers(formatter: &mut std::fmt::Formatter<'_>, numbers: &[f32]) -> std::fmt::Result {
    for (index, number) in numbers.iter().enumerate() {
        let separator = if index == 0 { "" } else { ", " };
        write!(formatter, "{separator}{number}")?;
    }
    Ok(())
}
