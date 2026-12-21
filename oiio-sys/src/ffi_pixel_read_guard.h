#pragma once

// What to do with an ImageBuf whose file read ends in an exception. Used inside
// the guards of ffi_guard.h.
//
// Not part of ffi_imagebuf.h: the generated bridge code includes that header by
// another path, which defeats `#pragma once` for anything it defines.

#include <OpenImageIO/imagebuf.h>
#include <OpenImageIO/ustring.h>

namespace oiio::detail {

using OIIO::ImageBuf;

// Put a buffer whose file read threw back to naming its file, unread.
//
// OpenImageIO marks pixels as valid before the file has filled them: 3.1 as
// soon as they are allocated (ImageBufImpl::realloc, imagebuf.cpp:1062 at
// v3.1.12.0), and every version through a second read of the same level, which
// keeps the mark of the first. It takes the mark back when the reader returns a
// failure, not when it throws. The caller would then be given whatever the
// allocation held, or, where the allocation itself had failed, the next access
// would go through a null pointer. pixels_read() is set only once the file has
// filled them.
//
// Changes made to the specification since the file was opened are lost, and so
// are a configuration and a proxy, which the safe crate never sets.
inline void
discard_unread_pixels(const ImageBuf& imagebuf) noexcept
{
    // The other two kinds of storage are not read from the file here.
    if (imagebuf.storage() == ImageBuf::APPBUFFER
        || imagebuf.storage() == ImageBuf::IMAGECACHE)
        return;
    if (!imagebuf.pixels_valid() || imagebuf.pixels_read())
        return;
    try {
        // A ustring, so that nothing is allocated before the pixels are gone.
        const OIIO::ustring name = imagebuf.uname();
        if (name.empty())
            return;
        const_cast<ImageBuf&>(imagebuf).reset(name, imagebuf.subimage(),
                                              imagebuf.miplevel(),
                                              imagebuf.imagecache());
    } catch (...) {
        // Opening the file again failed. The pixels went first.
    }
}

// Run a call that may read the buffer's file on the way, as every pixel access
// does the first time. Pixels that were there before it are left alone.
template<typename Body>
auto
reading_pixels(const ImageBuf& imagebuf, Body&& body) -> decltype(body())
{
    const bool held = imagebuf.pixels_valid();
    try {
        return body();
    } catch (...) {
        if (!held)
            discard_unread_pixels(imagebuf);
        throw;
    }
}

// Run a call that reads the file again over pixels the buffer already has.
template<typename Body>
auto
replacing_pixels(const ImageBuf& imagebuf, Body&& body) -> decltype(body())
{
    try {
        return body();
    } catch (...) {
        discard_unread_pixels(imagebuf);
        throw;
    }
}

}  // namespace oiio::detail
