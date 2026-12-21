#pragma once

// What to do with an ImageBuf that an exception leaves half read or half built.
// Used inside the guards of ffi_guard.h.
//
// Not part of ffi_imagebuf.h: the generated bridge code includes that header by
// another path, which defeats `#pragma once` for anything it defines.

#include <OpenImageIO/deepdata.h>
#include <OpenImageIO/imagebuf.h>
#include <OpenImageIO/ustring.h>

#include <array>
#include <cstddef>
#include <exception>
#include <stdexcept>
#include <string>

namespace oiio::detail {

using OIIO::DeepData;
using OIIO::ImageBuf;

// Whether the arrays of `deep` are as long as its pixel count says.
//
// DeepData::init stores the count first and sizes the three arrays with one
// entry per pixel after it, and it sets the sample size to zero before them and
// adds to it after (deepdata.cpp:347-380 at v3.2.3.0, the same at v3.1.12.0).
// Stopped in between, it leaves arrays that are too short, and
// DeepData::samples and the rest check an index against the count alone.
inline bool
deep_arrays_complete(const DeepData& deep) noexcept
{
    return deep.pixels() == 0
           || (deep.initialized() && deep.samplesize() != 0);
}

// Whether the buffer has the specification of a deep image. Unlike
// ImageBuf::deep, this never goes to the file for one.
inline bool
holds_deep(const ImageBuf& imagebuf) noexcept
{
    return imagebuf.initialized() && imagebuf.deep();
}

// Free the pixels and deep samples of a buffer that has a file, and leave it
// naming the file, unread.
inline void
return_to_file(const ImageBuf& imagebuf, int subimage, int miplevel) noexcept
{
    // The other two kinds of storage are not read from the file here.
    if (imagebuf.storage() == ImageBuf::APPBUFFER
        || imagebuf.storage() == ImageBuf::IMAGECACHE)
        return;
    try {
        // A ustring, so that nothing is allocated before the pixels are gone.
        const OIIO::ustring name = imagebuf.uname();
        if (name.empty())
            return;
        const_cast<ImageBuf&>(imagebuf).reset(name, subimage, miplevel,
                                              imagebuf.imagecache());
    } catch (...) {
        // Opening the file again failed. The pixels went first.
    }
}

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
// A deep buffer is not marked valid too early, but it keeps the DeepData the
// reader was filling, whose arrays can be too short. The next read may fail
// before it replaces them, and OpenImageIO then indexes them all the same.
//
// Changes made to the specification since the file was opened are lost, and so
// are a configuration and a proxy, which the safe crate never sets.
inline void
discard_unread_pixels(const ImageBuf& imagebuf) noexcept
{
    if (imagebuf.pixels_read())
        return;
    if (!imagebuf.pixels_valid() && !holds_deep(imagebuf))
        return;
    return_to_file(imagebuf, imagebuf.subimage(), imagebuf.miplevel());
}

inline void
clear_image(const ImageBuf& imagebuf) noexcept
{
    try {
        const_cast<ImageBuf&>(imagebuf).clear();
    } catch (...) {
    }
}

// Empty a buffer that has the specification of a flat image and no pixels.
//
// ImageBufImpl::new_pixels catches the bad_alloc of an image there is no room
// for (imagebuf.cpp:755-774 at v3.2.3.0) and keeps the specification, and the
// next pixel access divides by a stride of zero.
inline void
drop_missing_pixels(const ImageBuf& imagebuf) noexcept
{
    if (imagebuf.uname().empty() && imagebuf.initialized()
        && !imagebuf.pixels_valid() && !holds_deep(imagebuf))
        clear_image(imagebuf);
}

// Read the samples of a deep buffer from its file, if that is still to be
// done, and throw if they were left incomplete.
//
// A reader can run out of memory without an exception coming out of it:
// OpenEXR's C++ reader, in use when openexr:core is 0, catches its own
// (exrinput.cpp:1859 at v3.2.3.0) and returns false. OpenImageIO then goes on
// to index the DeepData in the same call.
inline void
require_deep_samples(const ImageBuf& imagebuf)
{
    if (imagebuf.pixels_valid() || imagebuf.uname().empty()
        || !imagebuf.deep())
        return;
    const DeepData* deep = imagebuf.deepdata();
    if (deep == nullptr || deep_arrays_complete(*deep))
        return;
    const std::string why = imagebuf.geterror(true);
    throw std::runtime_error(why.empty() ? "the deep samples were not read"
                                         : why);
}

// Declared first inside a guard, for the buffers whose files the rest of it may
// read on the way, as every pixel access does the first time, and for the
// destination it writes. When an exception leaves the scope:
//
//   - a buffer whose file was still to be read when it began is put back, as
//     above;
//   - one that was empty is empty again, and so is one that was given another
//     image and may hold only part of it. A deep image is the case that
//     matters: ImageBuf::reset sets the specification before it allocates, so
//     the buffer reports a deep image over arrays that are too short.
//
// A flat image that could not be allocated is taken off its buffer either way.
template<std::size_t Count>
class PixelReads {
public:
    template<typename... Buffers>
    explicit PixelReads(const Buffers&... buffers) noexcept
        : m_buffers { { Buffer(buffers)... } }
        , m_exceptions(std::uncaught_exceptions())
    {
    }

    ~PixelReads()
    {
        const bool threw = std::uncaught_exceptions() > m_exceptions;
        for (const Buffer& buffer : m_buffers) {
            if (threw)
                buffer.put_back();
            drop_missing_pixels(*buffer.image);
        }
    }

    PixelReads(const PixelReads&)            = delete;
    PixelReads& operator=(const PixelReads&) = delete;

private:
    struct Buffer {
        explicit Buffer(const ImageBuf& imagebuf) noexcept
            : image(&imagebuf)
            , name(imagebuf.uname())
            , had_pixels(imagebuf.pixels_valid())
            , was_empty(name.empty() && !imagebuf.initialized())
        {
        }

        void put_back() const noexcept
        {
            if (was_empty || image->uname() != name)
                clear_image(*image);
            else if (!name.empty() && !had_pixels)
                discard_unread_pixels(*image);
            else if (!image->initialized())
                clear_image(*image);
        }

        const ImageBuf* image;
        OIIO::ustring name;
        bool had_pixels;
        bool was_empty;
    };

    std::array<Buffer, Count> m_buffers;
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
        require_deep_samples(buffer);
        static_cast<void>(buffer.localpixels());
        if (!had_error && !buffer.pixels_valid())
            static_cast<void>(buffer.geterror(true));
    }

    PixelReads<Count> m_reads;
};

template<typename... Buffers>
explicit ReadFirst(const Buffers&...) -> ReadFirst<sizeof...(Buffers)>;

// PixelReads around a single call that leaves the buffer the image it has. The
// point reads and writes come through here, so a buffer that has its pixels
// costs one test.
template<typename Body>
auto
reading_pixels(const ImageBuf& imagebuf, Body&& body) -> decltype(body())
{
    if (imagebuf.pixels_valid())
        return body();
    try {
        require_deep_samples(imagebuf);
        return body();
    } catch (...) {
        discard_unread_pixels(imagebuf);
        throw;
    }
}

// Run a call that reads the file again over pixels the buffer already has, and
// returns whether it did.
//
// OpenImageIO reads deep samples straight into the DeepData in use, and leaves
// the marks of the last read on it while it does. A failure of any kind
// therefore returns the buffer to its file.
template<typename Body>
bool
replacing_pixels(const ImageBuf& imagebuf, Body&& body)
{
    const int subimage = imagebuf.subimage();
    const int miplevel = imagebuf.miplevel();
    try {
        const bool succeeded = body();
        if (!succeeded && holds_deep(imagebuf))
            return_to_file(imagebuf, subimage, miplevel);
        return succeeded;
    } catch (...) {
        return_to_file(imagebuf, subimage, miplevel);
        throw;
    }
}

// Run a call that gives the buffer another image, and leave it empty if that
// throws: what it holds then is only part of the new one.
template<typename Body>
auto
replacing_image(ImageBuf& imagebuf, Body&& body) -> decltype(body())
{
    const PixelReads allocated(imagebuf);
    try {
        return body();
    } catch (...) {
        clear_image(imagebuf);
        throw;
    }
}

}  // namespace oiio::detail
