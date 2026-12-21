#pragma once

// What to do with an ImageBuf whose file read ends in an exception. Used inside
// the guards of ffi_guard.h.
//
// Not part of ffi_imagebuf.h: the generated bridge code includes that header by
// another path, which defeats `#pragma once` for anything it defines.

#include <OpenImageIO/imagebuf.h>
#include <OpenImageIO/ustring.h>

#include <array>
#include <cstddef>
#include <exception>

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

// Declared first inside a guard, for the buffers whose files the rest of it may
// read on the way, as every pixel access does the first time. When an exception
// leaves the scope, those that had no pixels at its start are put back.
template<std::size_t Count>
class PixelReads {
public:
    template<typename... Buffers>
    explicit PixelReads(const Buffers&... buffers) noexcept
        : m_buffers { { (buffers.pixels_valid() ? nullptr : &buffers)... } }
        , m_exceptions(std::uncaught_exceptions())
    {
    }

    ~PixelReads()
    {
        if (std::uncaught_exceptions() <= m_exceptions)
            return;
        for (const ImageBuf* buffer : m_buffers)
            if (buffer != nullptr)
                discard_unread_pixels(*buffer);
    }

    PixelReads(const PixelReads&)            = delete;
    PixelReads& operator=(const PixelReads&) = delete;

private:
    std::array<const ImageBuf*, Count> m_buffers;
    int m_exceptions;
};

template<typename... Buffers>
explicit PixelReads(const Buffers&...) -> PixelReads<sizeof...(Buffers)>;

// The same for a call that splits its work over the thread pool, as those of
// ImageBufAlgo do, and reads the files at once.
//
// Left to itself, OpenImageIO reads a source in whichever thread touches it
// first. For an image large enough to split that is mostly a pool thread, where
// an exception is dropped, and 3.1 then works on pixels that were never filled
// and reports success.
template<std::size_t Count>
class ReadFirst {
public:
    template<typename... Buffers>
    explicit ReadFirst(const Buffers&... buffers)
        : m_reads(buffers...)
    {
        (read(buffers), ...);
    }

private:
    // A failure that is no exception is left to the function, which finds and
    // records it again.
    static void read(const ImageBuf& buffer)
    {
        if (buffer.pixels_valid())
            return;
        const bool had_error = buffer.has_error();
        static_cast<void>(buffer.localpixels());
        if (!had_error && !buffer.pixels_valid())
            static_cast<void>(buffer.geterror(true));
    }

    PixelReads<Count> m_reads;
};

template<typename... Buffers>
explicit ReadFirst(const Buffers&...) -> ReadFirst<sizeof...(Buffers)>;

// PixelReads around a single call.
template<typename Body>
auto
reading_pixels(const ImageBuf& imagebuf, Body&& body) -> decltype(body())
{
    const PixelReads reads(imagebuf);
    return body();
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
