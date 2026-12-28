#pragma once

// The marks in front of the error messages the shims write themselves, as
// opposed to the ones OpenImageIO records. failure.rs is the Rust side of
// them and says what each one means; a test compares the two files.
//
// They are string literals, so that they join the message they precede:
//
//     dst.errorfmt(OIIO_BIND_REFUSED "{}: the region ...", operation);

#define OIIO_BIND_REFUSED     "[oiio-bind:refused] "
#define OIIO_BIND_INVALID     "[oiio-bind:invalid argument] "
#define OIIO_BIND_UNSUPPORTED "[oiio-bind:unsupported] "
#define OIIO_BIND_NO_MEMORY   "[oiio-bind:out of memory] "
