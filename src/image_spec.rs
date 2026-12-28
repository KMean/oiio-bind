use crate::{sys, AttributeValue, Error, PixelFormat, Result, Roi};

/// A value-owned description of an image.
///
/// An `ImageSpec` is both what a reader reports about a file and what a writer
/// is opened with. It owns its data, so it stays valid after the file it came
/// from is closed.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageSpec {
    x: i32,
    y: i32,
    z: i32,
    width: u32,
    height: u32,
    depth: u32,
    full_x: i32,
    full_y: i32,
    full_z: i32,
    full_width: u32,
    full_height: u32,
    full_depth: u32,
    tile_width: u32,
    tile_height: u32,
    tile_depth: u32,
    channels: u32,
    channel_names: Vec<String>,
    alpha_channel: Option<u32>,
    z_channel: Option<u32>,
    deep: bool,
    format: PixelFormat,
    channel_formats: Option<Vec<PixelFormat>>,
    attributes: Vec<(String, AttributeValue)>,
}

impl ImageSpec {
    /// Describe a two-dimensional image.
    ///
    /// Channel names, the display window, and the alpha channel are seeded
    /// with OpenImageIO's own defaults for the given channel count.
    pub fn new(width: u32, height: u32, channels: u32, format: PixelFormat) -> Result<Self> {
        let width_i32 = dimension("width", width)?;
        let height_i32 = dimension("height", height)?;
        let channels_i32 = dimension("channel count", channels)?;
        if width == 0 || height == 0 || channels == 0 {
            return Err(Error::image_spec(
                "width, height, and channel count must be non-zero",
            ));
        }

        let spec =
            sys::imageio::imagespec_new(width_i32, height_i32, channels_i32, format.to_sys());
        let spec = spec.as_ref().ok_or_else(|| {
            Error::out_of_memory(
                "new",
                "OpenImageIO could not allocate an image specification",
            )
        })?;
        Self::from_sys(spec)
    }

    /// Set the pixel data type.
    ///
    /// This also clears any per-channel formats, mirroring OpenImageIO's own
    /// `set_format`, so the two fields cannot silently disagree; set the
    /// overall format first and the per-channel list after.
    #[must_use]
    pub fn with_format(mut self, format: PixelFormat) -> Self {
        self.format = format;
        self.channel_formats = None;
        self
    }

    /// Give each channel its own storage format, or `None` to store every
    /// channel as [`ImageSpec::format`] — the mixed `half`/`float` layout
    /// most multi-AOV EXRs use.
    ///
    /// A list must hold exactly one format per channel: OpenImageIO indexes
    /// its per-channel vector for every channel with no length check of its
    /// own — the byte-size helpers and the writer's per-channel conversion
    /// loop alike — so a wrong length is refused here, before it can reach
    /// C++. Entries of [`PixelFormat::Other`] are carried for inspection but
    /// make the spec unwritable, the same split as the overall format. At
    /// open time, a writer without the `channelformats` capability fails,
    /// and one whose list all equals the overall format has it cleared.
    pub fn with_channel_formats(mut self, formats: Option<Vec<PixelFormat>>) -> Result<Self> {
        if let Some(formats) = &formats {
            if formats.len() != self.channels as usize {
                return Err(Error::argument(
                    "formats",
                    format!(
                        "expected {} per-channel formats, got {}",
                        self.channels,
                        formats.len()
                    ),
                ));
            }
        }
        self.channel_formats = formats;
        Ok(self)
    }

    /// Set the origin of the pixel data window.
    /// Move the data window's origin.
    ///
    /// This moves where the pixels sit, and leaves the display window where it
    /// was — which is how overscan is expressed, and also how the two end up
    /// disagreeing if that was not the intent. Use
    /// [`with_full_window`](Self::with_full_window) to move both.
    ///
    /// Any origin is stored here. One whose sum with the width, height or
    /// depth exceeds `i32::MAX` is refused when the spec is used, by
    /// [`ImageBuf::new`](crate::ImageBuf::new),
    /// [`ImageOutput::create`](crate::ImageOutput::create) and the other
    /// calls that hand it to OpenImageIO.
    #[must_use]
    pub fn with_origin(mut self, origin: [i32; 3]) -> Self {
        [self.x, self.y, self.z] = origin;
        self
    }

    /// Set the depth of a volumetric image.
    pub fn with_depth(mut self, depth: u32) -> Result<Self> {
        if depth == 0 {
            return Err(Error::argument("depth", "depth must be non-zero"));
        }
        dimension("depth", depth)?;
        self.depth = depth;
        Ok(self)
    }

    /// Set the full (display) window.
    ///
    /// A window whose end exceeds `i32::MAX` on any axis, that is an origin
    /// whose sum with the size does, returns [`Error::InvalidImageSpec`]
    /// here. OpenImageIO computes that end in `int`, where it would wrap.
    pub fn with_full_window(mut self, origin: [i32; 3], dimensions: [u32; 3]) -> Result<Self> {
        for (name, value) in ["full width", "full height", "full depth"]
            .into_iter()
            .zip(dimensions)
        {
            dimension(name, value)?;
        }
        window_end("display window", origin, dimensions)?;
        [self.full_x, self.full_y, self.full_z] = origin;
        [self.full_width, self.full_height, self.full_depth] = dimensions;
        Ok(self)
    }

    /// Request tiled storage of the given size.
    ///
    /// A width of zero requests scanline storage. Whether a file format
    /// honours tiles is reported by
    /// [`ImageOutput::supports`](crate::ImageOutput::supports).
    pub fn with_tile_size(mut self, dimensions: [u32; 3]) -> Result<Self> {
        for (name, value) in ["tile width", "tile height", "tile depth"]
            .into_iter()
            .zip(dimensions)
        {
            dimension(name, value)?;
        }
        [self.tile_width, self.tile_height, self.tile_depth] = dimensions;
        Ok(self)
    }

    /// Replace the channel names, which must match the channel count.
    pub fn with_channel_names<I>(mut self, names: I) -> Result<Self>
    where
        I: IntoIterator,
        I::Item: Into<String>,
    {
        let names: Vec<String> = names.into_iter().map(Into::into).collect();
        if names.len() != self.channels as usize {
            return Err(Error::argument(
                "names",
                format!(
                    "expected {} channel names, got {}",
                    self.channels,
                    names.len()
                ),
            ));
        }
        self.channel_names = names;
        Ok(self)
    }

    /// Designate which channel holds alpha, if any.
    pub fn with_alpha_channel(mut self, index: Option<u32>) -> Result<Self> {
        self.alpha_channel = self.validate_channel_index("alpha channel", index)?;
        Ok(self)
    }

    /// Designate which channel holds depth, if any.
    pub fn with_z_channel(mut self, index: Option<u32>) -> Result<Self> {
        self.z_channel = self.validate_channel_index("depth channel", index)?;
        Ok(self)
    }

    /// Mark this specification as describing a deep image.
    ///
    /// Deep pixels hold a list of samples rather than one value, so a deep
    /// specification is written with
    /// [`ImageOutput::write_deep_image`](crate::ImageOutput::write_deep_image)
    /// and read with
    /// [`ImageInput::read_deep_image`](crate::ImageInput::read_deep_image);
    /// the contiguous pixel calls refuse it.
    #[must_use]
    pub fn as_deep(mut self) -> Self {
        self.deep = true;
        self
    }

    /// Attach a metadata attribute, replacing any attribute of the same name.
    ///
    /// A name with a NUL character in it is an error once the specification is
    /// used.
    pub fn with_attribute(
        mut self,
        name: impl Into<String>,
        value: impl Into<AttributeValue>,
    ) -> Self {
        self.set_attribute(name, value);
        self
    }

    /// Attach a metadata attribute, replacing any attribute of the same name.
    ///
    /// A name with a NUL character in it is an error once the specification is
    /// used.
    pub fn set_attribute(&mut self, name: impl Into<String>, value: impl Into<AttributeValue>) {
        let name = name.into();
        let value = value.into();
        match self.attributes.iter_mut().find(|(key, _)| *key == name) {
            Some(entry) => entry.1 = value,
            None => self.attributes.push((name, value)),
        }
    }

    /// Remove a metadata attribute, returning it when it was present.
    pub fn remove_attribute(&mut self, name: &str) -> Option<AttributeValue> {
        let index = self.attributes.iter().position(|(key, _)| key == name)?;
        Some(self.attributes.remove(index).1)
    }

    /// Look up a metadata attribute by name.
    pub fn attribute(&self, name: &str) -> Option<&AttributeValue> {
        self.attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    }

    /// All metadata attributes, in the order the file or caller supplied them.
    pub fn attributes(&self) -> &[(String, AttributeValue)] {
        &self.attributes
    }

    /// The pixel data type.
    pub fn format(&self) -> PixelFormat {
        self.format
    }

    /// Number of scalar channel values in the data window.
    pub fn element_count(&self) -> Result<usize> {
        element_count([self.width, self.height, self.depth, self.channels])
    }

    /// Refuse a deep specification OpenImageIO cannot hold samples for.
    ///
    /// Its deep storage indexes pixels with an `int`, and converts samples of
    /// every type but `double`: a value stored in one is dropped, and reads
    /// back as zero.
    pub(crate) fn require_deep_storage(&self) -> Result<()> {
        let pixels = self.pixel_count()?;
        if pixels > i32::MAX as usize {
            return Err(Error::image_spec(format!(
                "a deep image is limited to {} pixels, and this spec has {pixels}",
                i32::MAX
            )));
        }
        let doubles = match &self.channel_formats {
            Some(formats) => formats.contains(&PixelFormat::F64),
            None => self.format == PixelFormat::F64,
        };
        if doubles {
            return Err(Error::image_spec(
                "a deep image cannot hold F64 samples; use F32",
            ));
        }
        Ok(())
    }

    /// Number of pixels in the data window, across all channels.
    pub fn pixel_count(&self) -> Result<usize> {
        element_count([self.width, self.height, self.depth, 1])
    }

    /// The image's data window, including all channels.
    pub fn data_window(&self) -> Result<Roi> {
        Roi::from_spec(self)
    }

    /// Origin of the pixel data window as `[x, y, z]`.
    pub fn origin(&self) -> [i32; 3] {
        [self.x, self.y, self.z]
    }

    /// Size of the pixel data window as `[width, height, depth]`.
    pub fn dimensions(&self) -> [u32; 3] {
        [self.width, self.height, self.depth]
    }

    /// Origin of the full (display) window as `[x, y, z]`.
    pub fn full_origin(&self) -> [i32; 3] {
        [self.full_x, self.full_y, self.full_z]
    }

    /// Size of the full (display) window as `[width, height, depth]`.
    pub fn full_dimensions(&self) -> [u32; 3] {
        [self.full_width, self.full_height, self.full_depth]
    }

    /// Tile size as `[width, height, depth]`; zero width means scanline data.
    pub fn tile_dimensions(&self) -> [u32; 3] {
        [self.tile_width, self.tile_height, self.tile_depth]
    }

    /// Whether the image is stored as tiles rather than scanlines.
    pub fn is_tiled(&self) -> bool {
        self.tile_width > 0
    }

    /// Number of channels per pixel.
    pub fn channel_count(&self) -> u32 {
        self.channels
    }

    /// Channel names in file order.
    pub fn channel_names(&self) -> &[String] {
        &self.channel_names
    }

    /// Per-channel pixel formats, when they differ; `None` means every
    /// channel is stored as [`ImageSpec::format`].
    pub fn channel_formats(&self) -> Option<&[PixelFormat]> {
        self.channel_formats.as_deref()
    }

    /// One channel's storage format, or `None` for a channel the image does
    /// not have. Falls back to [`ImageSpec::format`] when no per-channel
    /// formats are set.
    pub fn channel_format(&self, index: u32) -> Option<PixelFormat> {
        if index >= self.channels {
            return None;
        }
        Some(match &self.channel_formats {
            Some(formats) => formats[index as usize],
            None => self.format,
        })
    }

    /// Bytes of one pixel as the file stores it: each channel's own format,
    /// packed in channel order.
    ///
    /// This is the pixel stride of
    /// [`ImageInput::read_native_image`](crate::ImageInput::read_native_image)'s
    /// result. An error means some channel's format is one this crate does
    /// not model, whose size it therefore will not guess.
    pub fn native_pixel_bytes(&self) -> Result<usize> {
        let mut total = 0_usize;
        for index in 0..self.channels {
            let format = self
                .channel_format(index)
                .expect("index ranges over the channel count");
            let Some(size) = format.byte_size() else {
                return Err(Error::image_spec(format!(
                    "channel {index} has a storage format this crate does not \
                     model, so its size cannot be known"
                )));
            };
            total = total
                .checked_add(size)
                .ok_or_else(|| Error::image_spec("pixel size overflows"))?;
        }
        Ok(total)
    }

    /// Index of the alpha channel when one is designated.
    ///
    /// `None` also when the file designates a channel the image does not
    /// have. OpenImageIO's GIF reader designates channel 4 of four, so a GIF
    /// reads as having no alpha channel, and the operations that use one treat
    /// it that way.
    pub fn alpha_channel(&self) -> Option<u32> {
        self.alpha_channel
    }

    /// Index of the depth channel when one is designated, and `None` when the
    /// file designates a channel the image does not have.
    pub fn z_channel(&self) -> Option<u32> {
        self.z_channel
    }

    /// Whether this describes a deep image with per-pixel sample counts.
    pub fn is_deep(&self) -> bool {
        self.deep
    }

    pub(crate) fn from_sys(spec: &sys::imageio::ImageSpec) -> Result<Self> {
        let channels = positive("channel count", sys::imageio::imagespec_nchannels(spec))?;
        let names = sys::imageio::imagespec_channel_names(spec);
        let Some(names) = names.as_ref() else {
            return Err(Error::out_of_memory(
                "from_sys",
                "OpenImageIO could not copy the channel names",
            ));
        };
        let channel_names = names
            .iter()
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        let attributes = sys::imageio::imagespec_attribute_names(spec)
            .into_iter()
            .map(|name| {
                let value = AttributeValue::read(spec, &name);
                (name, value)
            })
            .collect();

        // OpenImageIO indexes the per-channel format vector for every channel
        // with no length check of its own — the byte-size helpers and the
        // writer's per-channel conversion loop alike — so a spec whose vector
        // disagrees with its channel count must not be carried. Exotic
        // per-channel types map to PixelFormat::Other, which is safe to hold
        // because to_sys refuses to write it.
        let native_channel_formats = sys::imageio::imagespec_channelformats(spec);
        let channel_formats = if native_channel_formats.is_empty() {
            None
        } else if native_channel_formats.len() != channels as usize {
            return Err(Error::decoding(
                "image_spec",
                format!(
                    "the image reports {} per-channel formats for {} channels",
                    native_channel_formats.len(),
                    channels
                ),
            ));
        } else {
            Some(
                native_channel_formats
                    .iter()
                    .map(PixelFormat::from_sys)
                    .collect(),
            )
        };

        Ok(Self {
            x: sys::imageio::imagespec_x(spec),
            y: sys::imageio::imagespec_y(spec),
            z: sys::imageio::imagespec_z(spec),
            width: positive("width", sys::imageio::imagespec_width(spec))?,
            height: positive("height", sys::imageio::imagespec_height(spec))?,
            depth: positive("depth", sys::imageio::imagespec_depth(spec))?,
            full_x: sys::imageio::imagespec_full_x(spec),
            full_y: sys::imageio::imagespec_full_y(spec),
            full_z: sys::imageio::imagespec_full_z(spec),
            full_width: nonnegative("full width", sys::imageio::imagespec_full_width(spec))?,
            full_height: nonnegative("full height", sys::imageio::imagespec_full_height(spec))?,
            full_depth: nonnegative("full depth", sys::imageio::imagespec_full_depth(spec))?,
            tile_width: nonnegative("tile width", sys::imageio::imagespec_tile_width(spec))?,
            tile_height: nonnegative("tile height", sys::imageio::imagespec_tile_height(spec))?,
            tile_depth: nonnegative("tile depth", sys::imageio::imagespec_tile_depth(spec))?,
            channels,
            channel_names,
            alpha_channel: channel_index(sys::imageio::imagespec_alpha_channel(spec), channels),
            z_channel: channel_index(sys::imageio::imagespec_z_channel(spec), channels),
            deep: sys::imageio::imagespec_deep(spec),
            format: PixelFormat::from_sys(&sys::imageio::imagespec_format(spec)),
            channel_formats,
            attributes,
        })
    }

    /// Build the OpenImageIO specification this describes.
    ///
    /// An attribute that cannot be carried faithfully makes this fail rather
    /// than being dropped, so nothing is lost without a word. Anything read
    /// from a real file round-trips: [`AttributeValue::read`] only ever
    /// produces a concretely-typed, correctly-sized value. The failure is
    /// reachable only for a hand-built [`AttributeValue::Other`] whose bytes do
    /// not match its declared type, or whose type carries a process address
    /// ([`AttributeValue::is_writable`] reports which). Strip such an attribute
    /// first if a partial write is wanted.
    pub(crate) fn to_sys(&self) -> Result<cxx::UniquePtr<sys::imageio::ImageSpec>> {
        if self.format == PixelFormat::Other {
            return Err(Error::image_spec(
                "a writable specification needs a concrete pixel format",
            ));
        }
        if self.channel_names.len() != self.channels as usize {
            return Err(Error::image_spec(format!(
                "expected {} channel names, got {}",
                self.channels,
                self.channel_names.len()
            )));
        }
        if let Some(formats) = &self.channel_formats {
            if formats.len() != self.channels as usize {
                return Err(Error::image_spec(format!(
                    "expected {} per-channel formats, got {}",
                    self.channels,
                    formats.len()
                )));
            }
            // An Other entry would cross as an unknown TypeDesc whose size is
            // zero, collapsing the writer's per-channel byte offsets into
            // overlapping writes.
            if formats.contains(&PixelFormat::Other) {
                return Err(Error::image_spec(
                    "a writable specification needs concrete per-channel formats",
                ));
            }
        }
        window_end(
            "data window",
            [self.x, self.y, self.z],
            [self.width, self.height, self.depth],
        )?;
        window_end(
            "display window",
            [self.full_x, self.full_y, self.full_z],
            [self.full_width, self.full_height, self.full_depth],
        )?;

        let mut spec = sys::imageio::imagespec_new(
            dimension("width", self.width)?,
            dimension("height", self.height)?,
            dimension("channel count", self.channels)?,
            self.format.to_sys(),
        );
        let Some(mut pinned) = spec.as_mut() else {
            return Err(Error::out_of_memory(
                "to_sys",
                "OpenImageIO could not allocate an image specification",
            ));
        };

        sys::imageio::imagespec_set_origin(pinned.as_mut(), self.x, self.y, self.z);
        sys::imageio::imagespec_set_dimensions(
            pinned.as_mut(),
            dimension("width", self.width)?,
            dimension("height", self.height)?,
            dimension("depth", self.depth)?,
        );
        sys::imageio::imagespec_set_full(
            pinned.as_mut(),
            self.full_x,
            self.full_y,
            self.full_z,
            dimension("full width", self.full_width)?,
            dimension("full height", self.full_height)?,
            dimension("full depth", self.full_depth)?,
        );
        sys::imageio::imagespec_set_tile_size(
            pinned.as_mut(),
            dimension("tile width", self.tile_width)?,
            dimension("tile height", self.tile_height)?,
            dimension("tile depth", self.tile_depth)?,
        );
        sys::imageio::imagespec_set_channel_names(pinned.as_mut(), &self.channel_names);
        if let Some(formats) = &self.channel_formats {
            // The overall format was fixed by the constructor call above and
            // nothing later calls set_format, which is what would clear this.
            let native: Vec<sys::typedesc::TypeDesc> =
                formats.iter().map(|format| format.to_sys()).collect();
            sys::imageio::imagespec_set_channelformats(pinned.as_mut(), &native);
        }
        sys::imageio::imagespec_set_alpha_channel(
            pinned.as_mut(),
            optional_channel_index(self.alpha_channel)?,
        );
        sys::imageio::imagespec_set_z_channel(
            pinned.as_mut(),
            optional_channel_index(self.z_channel)?,
        );
        sys::imageio::imagespec_set_deep(pinned.as_mut(), self.deep);

        for (name, value) in &self.attributes {
            value.write(pinned.as_mut(), name)?;
            // OpenImageIO drops an attribute without a name.
            if !name.is_empty() && !sys::imageio::imagespec_has_attribute(&pinned, name) {
                return Err(Error::out_of_memory(
                    "to_sys",
                    format!("OpenImageIO could not store the attribute {name:?}"),
                ));
            }
        }

        // The setters for these have no result, and leave the old value when
        // there is no memory for the new one.
        let names = sys::imageio::imagespec_channel_names(&pinned);
        let names_stored = names.as_ref().is_some_and(|stored| {
            stored
                .iter()
                .map(|name| name.as_bytes())
                .eq(self.channel_names.iter().map(|name| name.as_bytes()))
        });
        let formats = self.channel_formats.as_ref().map_or(0, Vec::len);
        if !names_stored || sys::imageio::imagespec_channelformats(&pinned).len() != formats {
            return Err(Error::out_of_memory(
                "to_sys",
                "OpenImageIO could not store the channel names and formats",
            ));
        }

        Ok(spec)
    }

    fn validate_channel_index(
        &self,
        name: &'static str,
        index: Option<u32>,
    ) -> Result<Option<u32>> {
        match index {
            Some(index) if index >= self.channels => Err(Error::argument(
                name,
                format!("{index} is outside the image's {} channels", self.channels),
            )),
            other => Ok(other),
        }
    }

    pub(crate) fn x(&self) -> i32 {
        self.x
    }

    pub(crate) fn y(&self) -> i32 {
        self.y
    }

    pub(crate) fn z(&self) -> i32 {
        self.z
    }

    pub(crate) fn width(&self) -> u32 {
        self.width
    }

    pub(crate) fn height(&self) -> u32 {
        self.height
    }

    pub(crate) fn depth(&self) -> u32 {
        self.depth
    }

    pub(crate) fn channels(&self) -> u32 {
        self.channels
    }
}

pub(crate) fn element_count<const N: usize>(dimensions: [u32; N]) -> Result<usize> {
    dimensions.into_iter().try_fold(1usize, |total, dimension| {
        total
            .checked_mul(dimension as usize)
            .ok_or(Error::BufferSizeOverflow)
    })
}

fn positive(name: &str, value: i32) -> Result<u32> {
    if value <= 0 {
        return Err(Error::decoding(
            "image_spec",
            format!("{name} must be positive, got {value}"),
        ));
    }
    Ok(value as u32)
}

fn nonnegative(name: &str, value: i32) -> Result<u32> {
    if value < 0 {
        return Err(Error::decoding(
            "image_spec",
            format!("{name} must be non-negative, got {value}"),
        ));
    }
    Ok(value as u32)
}

fn dimension(name: &str, value: u32) -> Result<i32> {
    i32::try_from(value).map_err(|_| Error::image_spec(format!("{name} {value} exceeds i32::MAX")))
}

/// Check that a window's end is representable on every axis.
///
/// OpenImageIO stores a window as an origin and a size, and computes the end
/// as `x + width` in `int` wherever it needs one: `ImageBuf::xend` and the
/// pixel iterators among them (`imagebuf.cpp:3043` and `:3620` at v3.2.3.0).
/// An origin within the size of `i32::MAX` makes that signed overflow, and the
/// end wraps to below the beginning. An end of exactly `i32::MAX` passes this
/// check, which is only about that sum; other limits, such as the size of the
/// allocation, are checked where they apply.
pub(crate) fn window_end(name: &str, origin: [i32; 3], size: [u32; 3]) -> Result<()> {
    for ((axis, origin), size) in ["x", "y", "z"].into_iter().zip(origin).zip(size) {
        if i64::from(origin) + i64::from(size) > i64::from(i32::MAX) {
            return Err(Error::image_spec(format!(
                "the {name} ends past i32::MAX on {axis}: origin {origin} plus size {size}"
            )));
        }
    }
    Ok(())
}

fn optional_channel_index(index: Option<u32>) -> Result<i32> {
    match index {
        None => Ok(-1),
        Some(index) => {
            i32::try_from(index).map_err(|_| Error::image_spec("channel index exceeds i32::MAX"))
        }
    }
}

fn channel_index(value: i32, channels: u32) -> Option<u32> {
    let value = u32::try_from(value).ok()?;
    (value < channels).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_openimageio_defaults() {
        let spec = ImageSpec::new(64, 32, 4, PixelFormat::F16).unwrap();
        assert_eq!(spec.dimensions(), [64, 32, 1]);
        assert_eq!(spec.full_dimensions(), [64, 32, 1]);
        assert_eq!(spec.format(), PixelFormat::F16);
        assert_eq!(spec.channel_names(), ["R", "G", "B", "A"]);
        assert_eq!(spec.alpha_channel(), Some(3));
        assert!(!spec.is_tiled());
        assert!(spec.attributes().is_empty());
    }

    #[test]
    fn rejects_degenerate_dimensions() {
        assert!(ImageSpec::new(0, 32, 3, PixelFormat::U8).is_err());
        assert!(ImageSpec::new(64, 0, 3, PixelFormat::U8).is_err());
        assert!(ImageSpec::new(64, 32, 0, PixelFormat::U8).is_err());
    }

    #[test]
    fn round_trips_through_openimageio() {
        let spec = ImageSpec::new(8, 4, 2, PixelFormat::F32)
            .unwrap()
            .with_origin([2, -3, 0])
            .with_full_window([0, 0, 0], [16, 16, 1])
            .unwrap()
            .with_tile_size([8, 8, 1])
            .unwrap()
            .with_channel_names(["Y", "A"])
            .unwrap()
            .with_alpha_channel(Some(1))
            .unwrap()
            .with_attribute("Software", "oiio-bind")
            .with_attribute("Orientation", 1)
            .with_attribute("PixelAspectRatio", 2.0_f32);

        let native = spec.to_sys().unwrap();
        let restored = ImageSpec::from_sys(native.as_ref().unwrap()).unwrap();

        assert_eq!(restored, spec);
    }

    #[test]
    fn rejects_channel_names_that_do_not_match_the_channel_count() {
        let spec = ImageSpec::new(4, 4, 3, PixelFormat::U8).unwrap();
        assert!(spec.clone().with_channel_names(["R", "G"]).is_err());
        assert!(spec.with_channel_names(["R", "G", "B"]).is_ok());
    }

    #[test]
    fn rejects_out_of_range_channel_designations() {
        let spec = ImageSpec::new(4, 4, 3, PixelFormat::U8).unwrap();
        assert!(spec.clone().with_alpha_channel(Some(3)).is_err());
        assert!(spec.clone().with_z_channel(Some(9)).is_err());
        assert!(spec.with_alpha_channel(None).is_ok());
    }

    #[test]
    fn refuses_a_window_whose_end_overflows_i32() {
        let spec = ImageSpec::new(8, 4, 1, PixelFormat::U8).unwrap();
        // An end of exactly i32::MAX is representable; one past it is not.
        assert!(spec
            .clone()
            .with_origin([i32::MAX - 8, 0, 0])
            .to_sys()
            .is_ok());
        assert!(spec
            .clone()
            .with_origin([i32::MAX - 7, 0, 0])
            .to_sys()
            .is_err());
        assert!(spec
            .clone()
            .with_origin([0, i32::MAX - 3, 0])
            .to_sys()
            .is_err());
        assert!(spec.clone().with_origin([0, 0, i32::MAX]).to_sys().is_err());
        assert!(spec.clone().with_origin([i32::MIN; 3]).to_sys().is_ok());

        // with_full_window refuses the same windows itself.
        let full = |origin| spec.clone().with_full_window(origin, [8, 4, 1]);
        assert!(full([i32::MAX - 8, i32::MAX - 4, i32::MAX - 1])
            .unwrap()
            .to_sys()
            .is_ok());
        for origin in [[i32::MAX - 7, 0, 0], [0, i32::MAX - 3, 0], [0, 0, i32::MAX]] {
            let error = full(origin).expect_err("an end past i32::MAX");
            assert!(matches!(error, Error::InvalidImageSpec { .. }), "{error}");
            assert!(error.to_string().contains("display window"), "{error}");
        }
        assert!(full([i32::MIN; 3]).unwrap().to_sys().is_ok());

        // to_sys still checks the display window for a spec whose fields were
        // set without going through with_full_window.
        let mut stored = spec.clone();
        stored.full_x = i32::MAX - 7;
        assert!(stored.to_sys().is_err());
    }

    #[test]
    fn replaces_and_removes_attributes() {
        let mut spec = ImageSpec::new(4, 4, 1, PixelFormat::U8)
            .unwrap()
            .with_attribute("Artist", "first")
            .with_attribute("Artist", "second");
        assert_eq!(spec.attributes().len(), 1);
        assert_eq!(
            spec.attribute("Artist").and_then(AttributeValue::as_str),
            Some("second")
        );

        let removed = spec.remove_attribute("Artist");
        assert_eq!(removed, Some(AttributeValue::String("second".to_owned())));
        assert!(spec.attribute("Artist").is_none());
        assert!(spec.remove_attribute("Artist").is_none());
    }

    #[test]
    fn refuses_to_build_a_specification_without_a_pixel_format() {
        let spec = ImageSpec::new(4, 4, 1, PixelFormat::U8)
            .unwrap()
            .with_format(PixelFormat::Other);
        assert!(matches!(spec.to_sys(), Err(Error::InvalidImageSpec { .. })));
    }
}
