use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use oiio_sys as sys;

/// Errors reported by the safe OpenImageIO wrappers.
///
/// The variants say what was wrong in detail. To decide what to do about a
/// failure, [`Error::kind`] sorts every one of them into a few groups:
///
/// ```no_run
/// use oiio::{ErrorKind, ImageInput};
/// use std::path::Path;
///
/// match ImageInput::from_path(Path::new("render.exr")) {
///     Ok(image) => println!("{:?}", image.image_spec()?.dimensions()),
///     Err(error) if error.kind() == ErrorKind::NotFound => {
///         println!("not rendered yet");
///     }
///     Err(error) => return Err(error),
/// }
/// # Ok::<(), oiio::Error>(())
/// ```
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// OpenImageIO takes UTF-8 paths, and this one is not.
    #[error("path is not valid UTF-8: {path:?}")]
    #[non_exhaustive]
    NonUtf8Path {
        /// The path as given.
        path: PathBuf,
    },

    /// A file could not be opened.
    #[error("could not open image {path:?}: {message}")]
    #[non_exhaustive]
    OpenImage {
        /// The file that could not be opened.
        path: PathBuf,
        /// What OpenImageIO said about it.
        message: String,
        /// Which group the failure belongs to.
        kind: ErrorKind,
    },

    /// No writer could be created, usually because the extension names no
    /// format OpenImageIO can write.
    #[error("could not create an image writer for {path:?}: {message}")]
    #[non_exhaustive]
    CreateImage {
        /// The file that would have been written.
        path: PathBuf,
        /// What OpenImageIO said about it.
        message: String,
        /// Which group the failure belongs to.
        kind: ErrorKind,
    },

    /// A call failed.
    #[error("{operation} failed: {message}")]
    #[non_exhaustive]
    Operation {
        /// The function that failed, by its name in this crate.
        operation: &'static str,
        /// What OpenImageIO, or the check that stopped the call, said about
        /// it.
        message: String,
        /// Which group the failure belongs to.
        kind: ErrorKind,
    },

    /// An argument has a value the call does not take. Nothing was read or
    /// written.
    #[error("invalid argument {name}: {message}")]
    #[non_exhaustive]
    InvalidArgument {
        /// The argument, or the option, at fault.
        name: &'static str,
        /// What is wrong with it.
        message: String,
    },

    /// A read or write region is outside the data window, misaligned with the
    /// tile grid, or otherwise not one the format can address.
    #[error("invalid region on the {axis} axis: {message}")]
    #[non_exhaustive]
    InvalidRegion {
        /// Which axis is at fault: `"x"`, `"y"` or `"z"`.
        axis: &'static str,
        /// What is wrong with it.
        message: String,
    },

    /// An image specification describes something impossible.
    #[error("invalid image specification: {message}")]
    #[non_exhaustive]
    InvalidImageSpec {
        /// What is wrong with it.
        message: String,
    },

    /// The file has no such subimage or mip level.
    #[error("subimage or mip level is out of range: subimage {subimage}, mip level {mip_level}")]
    #[non_exhaustive]
    InvalidImageLevel {
        /// The subimage asked for.
        subimage: u32,
        /// The mip level asked for.
        mip_level: u32,
    },

    /// A region of interest is empty, reversed, or outside the image.
    #[error("invalid region of interest: {message}")]
    #[non_exhaustive]
    InvalidRoi {
        /// What is wrong with it.
        message: String,
    },

    /// The buffer does not hold exactly as many values as the operation
    /// needs. Nothing was read or written.
    #[error("pixel buffer length mismatch: expected {expected} elements, got {actual}")]
    #[non_exhaustive]
    BufferLength {
        /// How many scalar values the operation needed.
        expected: usize,
        /// How many the buffer holds.
        actual: usize,
    },

    /// The dimensions multiply out to more values than can be counted.
    #[error("pixel buffer size overflow")]
    BufferSizeOverflow,

    /// A deep image cannot be read into a contiguous buffer; use
    /// [`ImageInput::read_deep_image`](crate::ImageInput::read_deep_image).
    #[error("deep images are not supported by the contiguous pixel API")]
    UnsupportedDeepImage,

    /// A cached tile was asked for as a type it does not hold. A tile keeps
    /// the format the cache stores — the file's own for `uint8`, `uint16`
    /// and `half`, and `f32` for everything else — and is not converted on
    /// the way out; `TileGuard::format` reports which it is.
    #[error(
        "tile holds {actual} pixels, not {requested}; ask for the format TileGuard::format reports"
    )]
    #[non_exhaustive]
    TilePixelFormat {
        /// The type the caller asked for.
        requested: crate::PixelFormat,
        /// The type the tile actually holds.
        actual: crate::PixelFormat,
    },

    /// A string did not name any value of the expected type.
    ///
    /// Returned by the [`FromStr`](std::str::FromStr) implementations, which
    /// exist so a value can come from a command line or a configuration file
    /// rather than being hand-matched by the caller.
    #[error("{input:?} is not a known {kind}; expected one of: {expected}")]
    #[non_exhaustive]
    UnknownName {
        /// What kind of value was being parsed, such as `pixel format`.
        kind: &'static str,
        /// The string that did not match.
        input: String,
        /// Every name that would have been accepted, comma separated.
        expected: String,
    },
}

/// What an [`Error`] comes down to, for code that has to decide what to do
/// next. [`Error::kind`] returns it.
///
/// OpenImageIO reports failures as text and nothing else. For a failure that
/// comes from the library rather than from this crate, the kind is worked out
/// from the file itself and from the few messages whose wording is known.
/// [`Other`](Self::Other) is the answer when neither settles it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorKind {
    /// The file does not exist.
    NotFound,
    /// The file exists and cannot be opened: no permission, a directory, a
    /// lock held by another program.
    Io,
    /// The format, or this OpenImageIO, does not offer what was asked: no
    /// reader or writer for the file, a feature the format lacks, a deep image
    /// where only flat ones work.
    Unsupported,
    /// The file opened and could not be read as the image it claims to be. It
    /// is damaged or cut short, or it uses something its reader cannot decode.
    InvalidData,
    /// The call was wrong whatever the file holds: a value out of range,
    /// images that do not go together, an object not ready for the call.
    InvalidArgument,
    /// This crate stopped the call because the OpenImageIO in use gets it
    /// wrong, by crashing, hanging or returning wrong pixels under a success
    /// return. The request is a reasonable one and another version of
    /// OpenImageIO may carry it out; the message says what to do meanwhile.
    Refused,
    /// There was not enough memory.
    OutOfMemory,
    /// Anything else.
    Other,
}

impl Error {
    /// Which group this failure belongs to.
    pub fn kind(&self) -> ErrorKind {
        match self {
            Self::OpenImage { kind, .. }
            | Self::CreateImage { kind, .. }
            | Self::Operation { kind, .. } => *kind,
            Self::UnsupportedDeepImage => ErrorKind::Unsupported,
            Self::NonUtf8Path { .. }
            | Self::InvalidArgument { .. }
            | Self::InvalidRegion { .. }
            | Self::InvalidImageSpec { .. }
            | Self::InvalidImageLevel { .. }
            | Self::InvalidRoi { .. }
            | Self::BufferLength { .. }
            | Self::BufferSizeOverflow
            | Self::TilePixelFormat { .. }
            | Self::UnknownName { .. } => ErrorKind::InvalidArgument,
        }
    }

    fn call(
        operation: &'static str,
        message: impl Into<String>,
        otherwise: impl FnOnce(&str) -> ErrorKind,
    ) -> Self {
        let (kind, message) = explain(message.into(), otherwise);
        // The shim names the operation in the messages it writes itself, with
        // the same words if not always the same punctuation.
        let message = match message.split_once(": ") {
            Some((name, rest)) if operation.starts_with(&name.replace(' ', "_")) => rest.to_owned(),
            _ => message,
        };
        Self::Operation {
            operation,
            message,
            kind,
        }
    }

    /// A call that failed inside OpenImageIO or in the shim, whose message
    /// says which of the two when it was the shim.
    pub(crate) fn operation(operation: &'static str, message: impl Into<String>) -> Self {
        Self::call(operation, message, |_| ErrorKind::Other)
    }

    /// A failure to decode a file that did open.
    pub(crate) fn decoding(operation: &'static str, message: impl Into<String>) -> Self {
        Self::call(operation, message, |_| ErrorKind::InvalidData)
    }

    /// A failure of a call that opens `path` by itself when it has to, as the
    /// cache and the texture system do.
    pub(crate) fn on_file(
        operation: &'static str,
        path: &Path,
        message: impl Into<String>,
    ) -> Self {
        Self::call(operation, message, |message| reading_kind(path, message))
    }

    /// A call that does not suit the object it was made on, or whose images do
    /// not go together.
    pub(crate) fn misuse(operation: &'static str, message: impl Into<String>) -> Self {
        Self::call(operation, message, |_| ErrorKind::InvalidArgument)
    }

    /// A call this OpenImageIO would get wrong.
    pub(crate) fn refused(operation: &'static str, message: impl Into<String>) -> Self {
        Self::call(operation, message, |_| ErrorKind::Refused)
    }

    pub(crate) fn unsupported(operation: &'static str, message: impl Into<String>) -> Self {
        Self::call(operation, message, |_| ErrorKind::Unsupported)
    }

    pub(crate) fn out_of_memory(operation: &'static str, message: impl Into<String>) -> Self {
        Self::call(operation, message, |_| ErrorKind::OutOfMemory)
    }

    pub(crate) fn argument(name: &'static str, message: impl Into<String>) -> Self {
        Self::InvalidArgument {
            name,
            message: message.into(),
        }
    }

    pub(crate) fn image_spec(message: impl Into<String>) -> Self {
        Self::InvalidImageSpec {
            message: message.into(),
        }
    }

    pub(crate) fn roi(message: impl Into<String>) -> Self {
        Self::InvalidRoi {
            message: message.into(),
        }
    }

    /// A file that could not be opened for reading.
    pub(crate) fn open(path: &Path, message: impl Into<String>) -> Self {
        let (kind, message) = explain(message.into(), |message| reading_kind(path, message));
        Self::OpenImage {
            path: path.to_path_buf(),
            message,
            kind,
        }
    }

    /// An encoded image in memory that could not be opened. `name` is only a
    /// hint of the format, so there is no file to look at.
    pub(crate) fn open_memory(name: &str, message: impl Into<String>) -> Self {
        let (kind, message) = explain(message.into(), decoding_kind);
        Self::OpenImage {
            path: PathBuf::from(name),
            message,
            kind,
        }
    }

    /// A writer to memory that would not open. No file is involved, so what is
    /// left is a specification the format does not take.
    pub(crate) fn open_memory_for_writing(name: &str, message: impl Into<String>) -> Self {
        let (kind, message) = explain(message.into(), |_| ErrorKind::Unsupported);
        Self::OpenImage {
            path: PathBuf::from(name),
            message,
            kind,
        }
    }

    /// A file that a writer could not open.
    pub(crate) fn open_for_writing(path: &Path, message: impl Into<String>) -> Self {
        let (kind, message) = explain(message.into(), |_| writing_kind(path));
        Self::OpenImage {
            path: path.to_path_buf(),
            message,
            kind,
        }
    }

    /// A format with no writer, or with none that can do what was asked.
    pub(crate) fn create(path: &Path, message: impl Into<String>) -> Self {
        let (kind, message) = explain(message.into(), |_| ErrorKind::Unsupported);
        Self::CreateImage {
            path: path.to_path_buf(),
            message,
            kind,
        }
    }
}

/// Take the shim's own marks out of a message and return the kind they stand
/// for, or `otherwise` when there is none.
fn explain(message: String, otherwise: impl FnOnce(&str) -> ErrorKind) -> (ErrorKind, String) {
    const MARKS: [(&str, ErrorKind); 4] = [
        (sys::failure::REFUSED, ErrorKind::Refused),
        (sys::failure::INVALID_ARGUMENT, ErrorKind::InvalidArgument),
        (sys::failure::UNSUPPORTED, ErrorKind::Unsupported),
        (sys::failure::OUT_OF_MEMORY, ErrorKind::OutOfMemory),
    ];
    if message.is_empty() {
        let kind = otherwise(&message);
        return (
            kind,
            "OpenImageIO did not provide an error message".to_owned(),
        );
    }
    // The first mark is the reason the call stopped. An image can carry
    // others, recorded on it before.
    let first = MARKS
        .iter()
        .filter_map(|(mark, kind)| message.find(mark).map(|at| (at, *kind)))
        .min_by_key(|(at, _)| *at);
    if let Some((_, kind)) = first {
        let plain = MARKS
            .iter()
            .fold(message, |text, (mark, _)| text.replace(mark, ""));
        return (kind, plain);
    }
    // What std::bad_alloc calls itself, in a message OpenImageIO built from
    // one it caught.
    let kind = if message.contains("bad_alloc") || message.contains("bad allocation") {
        ErrorKind::OutOfMemory
    } else {
        otherwise(&message)
    };
    (kind, message)
}

/// Why a file could not be read, asked of the file itself.
fn reading_kind(path: &Path, message: &str) -> ErrorKind {
    match fs::metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if names_a_set(path) {
                ErrorKind::Other
            } else {
                ErrorKind::NotFound
            }
        }
        // A name no file can have, which is how some systems answer for the
        // angle brackets of a UDIM pattern.
        Err(_) if names_a_set(path) => ErrorKind::Other,
        Err(_) => ErrorKind::Io,
        // Opening anything but a regular file can block.
        Ok(metadata) if !metadata.is_file() => ErrorKind::Io,
        Ok(_) if File::open(path).is_err() => ErrorKind::Io,
        Ok(_) => decoding_kind(message),
    }
}

/// Why contents that could be reached could not be read.
fn decoding_kind(message: &str) -> ErrorKind {
    // ImageInput::create, when no reader takes the file.
    if message.contains("could not find a format reader") {
        ErrorKind::Unsupported
    } else {
        ErrorKind::InvalidData
    }
}

/// Why a file could not be opened for writing. A specification the format does
/// not take fails the same way, so only what is certain is reported.
fn writing_kind(path: &Path) -> ErrorKind {
    let folder = match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    match fs::metadata(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => ErrorKind::NotFound,
        Err(_) => ErrorKind::Io,
        Ok(metadata) if !metadata.is_dir() => ErrorKind::Io,
        Ok(_) => match fs::metadata(path) {
            Ok(target) if target.is_dir() || target.permissions().readonly() => ErrorKind::Io,
            _ => ErrorKind::Other,
        },
    }
}

/// Whether a name is a UDIM pattern, which stands for files of other names.
fn names_a_set(path: &Path) -> bool {
    let name = path.to_string_lossy();
    name.contains('<') || name.contains("%(")
}

/// Result type used by the safe OpenImageIO wrappers.
pub type Result<T> = std::result::Result<T, Error>;
