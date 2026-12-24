#pragma once

// What to do with an ImageBuf that an exception leaves half read or half built.
// Used inside the guards of ffi_guard.h.
//
// Not part of ffi_imagebuf.h: the generated bridge code includes that header by
// another path, which defeats `#pragma once` for anything it defines.

#include <OpenImageIO/deepdata.h>
#include <OpenImageIO/imagebuf.h>
#include <OpenImageIO/imageio.h>
#include <OpenImageIO/paramlist.h>
#include <OpenImageIO/strutil.h>
#include <OpenImageIO/ustring.h>

#include <array>
#include <cstddef>
#include <exception>
#include <new>
#include <optional>
#include <stdexcept>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

namespace oiio::detail {

using OIIO::DeepData;
using OIIO::ImageBuf;
using OIIO::ImageSpec;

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
// would go through a null pointer.
//
// pixels_read() is set once the file has filled them, but alone it does not
// say so: the copy constructor also sets it on the copy of any deep buffer,
// read or not (imagebuf.cpp:580 at v3.2.3.0). Both marks together do.
//
// A deep buffer is not marked valid too early, but it keeps the DeepData the
// reader was filling, whose arrays can be too short. The next read may fail
// before it replaces them, and OpenImageIO then indexes them all the same.
//
// Changes made to the specification since the file was opened are lost, unless
// the caller restores them (KeptSpec below), and so are a configuration and a
// proxy, which the safe crate never sets.
inline void
discard_unread_pixels(const ImageBuf& imagebuf) noexcept
{
    if (imagebuf.pixels_valid() ? imagebuf.pixels_read()
                                : !holds_deep(imagebuf))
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

// The specification of a deep buffer, kept while its file is read.
//
// Reading deep samples puts the file's own specification back
// (`m_spec = m_nativespec`, imagebuf.cpp:1402 at v3.2.3.0), and with it any
// orientation, window, origin or attribute set since the file was opened. A
// flat read leaves those alone.
class KeptSpec {
public:
    explicit KeptSpec(const ImageBuf& imagebuf)
    {
        if (holds_deep(imagebuf))
            m_spec.emplace(imagebuf.spec());
    }

    // The layout of the samples comes from the read, and the rest from before.
    void restore(const ImageBuf& imagebuf) noexcept
    {
        static_assert(std::is_nothrow_swappable_v<std::vector<std::string>>
                      && std::is_nothrow_swappable_v<OIIO::ParamValueList>);
        if (!m_spec || !holds_deep(imagebuf))
            return;
        ImageSpec& spec = const_cast<ImageBuf&>(imagebuf).specmod();
        if (spec.width != m_spec->width || spec.height != m_spec->height
            || spec.depth != m_spec->depth
            || spec.nchannels != m_spec->nchannels)
            return;
        spec.x             = m_spec->x;
        spec.y             = m_spec->y;
        spec.z             = m_spec->z;
        spec.full_x        = m_spec->full_x;
        spec.full_y        = m_spec->full_y;
        spec.full_z        = m_spec->full_z;
        spec.full_width    = m_spec->full_width;
        spec.full_height   = m_spec->full_height;
        spec.full_depth    = m_spec->full_depth;
        spec.alpha_channel = m_spec->alpha_channel;
        spec.z_channel     = m_spec->z_channel;
        std::swap(spec.channelnames, m_spec->channelnames);
        std::swap(spec.extra_attribs, m_spec->extra_attribs);
    }

private:
    std::optional<ImageSpec> m_spec;
};

// Whether OpenImageIO can open the file a buffer names.
inline bool
file_opens(const ImageBuf& imagebuf)
{
    const std::string pending = OIIO::geterror();
    const bool opens = OIIO::ImageInput::open(imagebuf.uname().string())
                       != nullptr;
    static_cast<void>(OIIO::geterror());
    if (!pending.empty())
        OIIO::errorfmt("{}", pending);
    return opens;
}

// Read the pixels of an unread buffer from its file, once, and return whether
// it can be used. A failure leaves the reason on the buffer.
//
// The samples a failed read left are freed: OpenImageIO sizes them before it
// fills them, and would hand them out. The exception is a deep image in memory
// that has a name, such as ImageBuf::copy makes of one read from a file.
// OpenImageIO marks it as still to be read, but the samples it has are its own,
// and a file that cannot be opened has not touched them.
inline bool
read_from_file(const ImageBuf& imagebuf)
{
    KeptSpec spec(imagebuf);
    try {
        if (!imagebuf.deep()) {
            static_cast<void>(imagebuf.localpixels());
            return imagebuf.pixels_valid();
        }
        const DeepData* deep = imagebuf.deepdata();
        if (imagebuf.pixels_valid()) {
            spec.restore(imagebuf);
            return true;
        }
        if (deep == nullptr || deep->pixels() == 0)
            return false;
        if (deep_arrays_complete(*deep) && !file_opens(imagebuf))
            return true;
        const_cast<DeepData*>(deep)->free();
        return false;
    } catch (...) {
        discard_unread_pixels(imagebuf);
        spec.restore(imagebuf);
        throw;
    }
}

// Put a message that was waiting on the buffer back there. Losing it is better
// than failing the call that is about to report another.
inline void
keep_message(const ImageBuf& imagebuf, const std::string& message) noexcept
{
    if (message.empty())
        return;
    try {
        imagebuf.errorfmt("{}", message);
    } catch (...) {
    }
}

// Read the file of a buffer that is still to be read, and throw the reason if
// it cannot be.
//
// OpenImageIO records a failed read and carries on, with whatever the
// allocation held for pixels. An allocation failure inside a reader can end up
// there too: OpenEXR's C++ reader, in use when openexr:core is 0, catches its
// own (exrinput.cpp:1859 at v3.2.3.0) and returns false.
//
// Messages already on the buffer stay there, except an earlier report of the
// same failure, which would otherwise be repeated on every access.
inline void
require_pixels(const ImageBuf& imagebuf)
{
    if (imagebuf.pixels_valid() || imagebuf.uname().empty())
        return;
    std::string waiting = imagebuf.geterror(true);
    bool usable         = false;
    std::string why;
    try {
        usable = read_from_file(imagebuf);
        why    = imagebuf.geterror(true);
    } catch (...) {
        keep_message(imagebuf, waiting);
        throw;
    }
    if (usable) {
        keep_message(imagebuf, waiting);
        return;
    }
    const std::size_t repeated = why.empty() ? std::string::npos
                                             : waiting.rfind(why);
    if (repeated != std::string::npos) {
        const std::size_t line  = waiting.rfind('\n', repeated);
        const std::size_t begin = line == std::string::npos ? 0 : line;
        waiting.erase(begin, repeated + why.size() - begin);
    }
    keep_message(imagebuf, waiting);
    throw std::runtime_error(why.empty()
                                 ? "the pixels could not be read"
                                 : "the pixels could not be read: " + why);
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
// ImageBufAlgo do, and reads the files at once. A file that cannot be read
// throws.
//
// Left to itself, OpenImageIO reads a source in whichever thread touches it
// first. For an image large enough to split that is mostly a pool thread, where
// an exception is dropped, and 3.1 then works on pixels that were never filled
// and reports success. Nor do the kernels ask whether the read succeeded.
//
// A destination that the operation replaces without looking at it goes in a
// PixelReads instead, so that its file is not read for nothing.
template<std::size_t Count>
class ReadFirst {
public:
    template<typename... Buffers>
    explicit ReadFirst(const Buffers&... buffers)
        : m_reads([&] {
            (require_pixels(buffers), ...);
            return PixelReads<Count>(buffers...);
        }())
    {
    }

private:
    PixelReads<Count> m_reads;
};

template<typename... Buffers>
explicit ReadFirst(const Buffers&...) -> ReadFirst<sizeof...(Buffers)>;

// ReadFirst around a single call that leaves the buffer the image it has. The
// point reads and writes come through here, so a buffer that has its pixels
// costs one test.
template<typename Body>
auto
reading_pixels(const ImageBuf& imagebuf, Body&& body) -> decltype(body())
{
    if (imagebuf.pixels_valid())
        return body();
    require_pixels(imagebuf);
    try {
        return body();
    } catch (...) {
        discard_unread_pixels(imagebuf);
        throw;
    }
}

// The samples of a deep buffer, held elsewhere while a read may replace them.
// DeepData has a move constructor and no move assignment.
class HeldSamples {
public:
    explicit HeldSamples(DeepData& deep) noexcept
        : m_deep(deep)
        , m_samples(std::move(deep))
    {
    }

    // Whether anything has been read in their place.
    bool replaced() const noexcept { return m_deep.initialized(); }

    void put_back() noexcept
    {
        m_deep.~DeepData();
        new (&m_deep) DeepData(std::move(m_samples));
    }

    HeldSamples(const HeldSamples&)            = delete;
    HeldSamples& operator=(const HeldSamples&) = delete;

private:
    DeepData& m_deep;
    DeepData m_samples;
};

// Run a call that may read the file again over pixels the buffer already has,
// and returns whether it succeeded.
//
// OpenImageIO reads deep samples straight into the DeepData in use. The ones
// the buffer has are therefore moved out of the way, and come back if the read
// fails without having gone to another subimage or level, where OpenImageIO
// itself still calls them valid. In every other case a deep buffer goes back
// to its file, and so does a flat one after an exception.
template<typename Body>
bool
replacing_pixels(const ImageBuf& imagebuf, Body&& body)
{
    const int subimage  = imagebuf.subimage();
    const int miplevel  = imagebuf.miplevel();
    const bool was_deep = holds_deep(imagebuf);
    KeptSpec spec(imagebuf);
    std::optional<HeldSamples> held;
    if (was_deep && imagebuf.pixels_valid())
        held.emplace(*const_cast<ImageBuf&>(imagebuf).deepdata());

    const auto undo = [&]() noexcept {
        if (held && imagebuf.pixels_valid()) {
            held->put_back();
            return;
        }
        return_to_file(imagebuf, subimage, miplevel);
        spec.restore(imagebuf);
    };
    try {
        const bool succeeded = body();
        if (!succeeded) {
            if (was_deep || holds_deep(imagebuf))
                undo();
        } else if (held && !held->replaced() && holds_deep(imagebuf)) {
            held->put_back();
        }
        return succeeded;
    } catch (...) {
        undo();
        throw;
    }
}

// The same for a call that reads a given subimage and level. A deep buffer
// still to be read at that level has no pixels to lose, only what was changed
// in its specification, and read_from_file keeps that.
template<typename Body>
bool
reading_level(const ImageBuf& imagebuf, int subimage, int miplevel, Body&& body)
{
    if (!imagebuf.pixels_valid() && !imagebuf.uname().empty()
        && holds_deep(imagebuf) && subimage == imagebuf.subimage()
        && miplevel == imagebuf.miplevel())
        return read_from_file(imagebuf) && imagebuf.pixels_valid();
    return replacing_pixels(imagebuf, std::forward<Body>(body));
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

// Whether `imagebuf` is a deep image that ImageBuf::copy made of one with a
// name. It holds the samples, and OpenImageIO still counts it as unread
// (imagebuf.cpp:2445-2449 at v3.2.3.0): the next access reads subimage 0 of the
// file over them.
inline bool
is_unread_deep_copy(const ImageBuf& imagebuf) noexcept
{
    return !imagebuf.pixels_valid() && !imagebuf.uname().empty()
           && holds_deep(imagebuf);
}

// Make `dst` a copy of `src`, a deep image that has its samples.
//
// The copy constructor keeps the mark that says the samples are there, which
// ImageBuf::copy and the copy assignment do not. What is particular to a buffer
// and not to its image is left as ImageBuf::copy leaves it.
inline void
copy_deep_image(ImageBuf& dst, const ImageBuf& src)
{
    if (&dst == &src)
        return;
    // First, so that the old image and the new one are not held together.
    dst.clear();
    ImageBuf copy(src);
    copy.threads(dst.threads());
    copy.set_write_format(OIIO::cspan<OIIO::TypeDesc>());
    copy.set_write_tiles(0, 0, 0);
    dst = std::move(copy);
}

}  // namespace oiio::detail
