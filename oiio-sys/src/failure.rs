//! The marks this crate puts in the error messages it writes itself.
//!
//! OpenImageIO reports a failure as text. A shim that stops a call before
//! OpenImageIO sees it reports it the same way, on the same channel, and puts
//! one of these in front of its text, so that a caller can tell the two apart
//! and show the text without the mark. A message carrying none comes from
//! OpenImageIO. One can hold several, since an image keeps every message
//! recorded on it until they are read.

/// The OpenImageIO in use gets this call wrong, by crashing, hanging or
/// returning wrong pixels under a success return.
pub const REFUSED: &str = "[oiio-bind:refused] ";

/// The arguments, or the images given, do not suit the call.
pub const INVALID_ARGUMENT: &str = "[oiio-bind:invalid argument] ";

/// The operation does not work on images of this kind.
pub const UNSUPPORTED: &str = "[oiio-bind:unsupported] ";

/// Memory ran out.
pub const OUT_OF_MEMORY: &str = "[oiio-bind:out of memory] ";
