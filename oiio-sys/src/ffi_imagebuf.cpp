#include "ffi_imagebuf.h"
#include "ffi_guard.h"
#include "ffi_jpeg2000_guard.h"
#include "ffi_pixel.h"
#include "ffi_pixel_read_guard.h"
#include "oiio-sys/src/imagebuf.rs.h"
#include <OpenImageIO/imagebuf.h>
#include <OpenImageIO/imagebufalgo.h>
#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <limits>
#include <memory>
#include <stdexcept>
#include <stdio.h>

namespace oiio {
namespace {
// What the specification shims refer to when the header cannot be read. The
// reason is on the buffer.
const ImageSpec&
no_spec() noexcept
{
    static const ImageSpec none;
    return none;
}

// The same for a specification the caller may write to: what it writes is
// lost, and no other call sees it.
ImageSpec&
discarded_spec() noexcept
{
    thread_local ImageSpec discarded;
    discarded = ImageSpec();
    return discarded;
}
}  // namespace

#pragma region ImageBuf
std::unique_ptr<ImageBuf>
imagebuf_default()
{
    return detail::guarded<std::unique_ptr<ImageBuf>>(
        detail::no_channel, "create image",
        [&] { return std::make_unique<ImageBuf>(); });
}

std::unique_ptr<ImageBuf>
imagebuf_new_from_file(rust::Str name, int subimage, int miplevel,
                       std::shared_ptr<ImageCache> imagecache,
                       const ImageSpec* config,
                       IOProxy* ioproxy)
{
    return detail::guarded<std::unique_ptr<ImageBuf>>(
        detail::library_error, "open image", [&] {
            std::string_view c_name(name.data(), name.size());
            return std::make_unique<ImageBuf>(c_name, subimage, miplevel,
                                              std::move(imagecache), config,
                                              ioproxy);
        });
}

std::unique_ptr<ImageBuf>
imagebuf_new_from_spec(const ImageSpec& spec, InitializePixels zero)
{
    return detail::guarded<std::unique_ptr<ImageBuf>>(
        detail::no_channel, "create image",
        [&] { return std::make_unique<ImageBuf>(spec, zero); });
}

std::unique_ptr<ImageBuf>
imagebuf_new_from_spec_checked(const ImageSpec& spec, rust::String& error)
{
    // Deliberately InitializePixels::No. When the allocation fails OpenImageIO
    // does not propagate the bad_alloc: ImageBufImpl::new_pixels catches it,
    // records the error on the buffer, leaves the pixels null and comments
    // that it hopes this is "handled well downstream". With Yes, downstream is
    // ImageBufAlgo::zero, which asserts on localpixels() and then divides by
    // zero, so the constructor never returns and there is nothing to check.
    // Allocating first and zeroing afterwards gives us the chance.
    //
    // The flat allocation is caught by new_pixels and reported through
    // localpixels(), but the deep allocation is not: realloc's deep branch
    // calls DeepData::init, which resizes three per-pixel vectors with no
    // try/catch of its own, so a deep spec too large for the machine throws
    // straight out of the constructor.
    return detail::guarded<std::unique_ptr<ImageBuf>>(
        error, "allocate image", [&]() -> std::unique_ptr<ImageBuf> {
            auto buffer
                = std::make_unique<ImageBuf>(spec, OIIO::InitializePixels::No);

            // A deep image legitimately has no flat storage: realloc passes
            // size 0 and the samples live in the DeepData. Only a flat image
            // must have pixels.
            if (!spec.deep && buffer->localpixels() == nullptr) {
                std::string recorded = buffer->geterror(true);
                if (recorded.empty())
                    recorded = OIIO::Strutil::fmt::format(
                        "OpenImageIO could not allocate {} bytes for the image",
                        spec.image_bytes());
                error = rust::String::lossy(recorded.data(), recorded.size());
                return {};
            }
            if (buffer->has_error()) {
                const std::string recorded = buffer->geterror(true);
                error = rust::String::lossy(recorded.data(), recorded.size());
                return {};
            }

            if (!spec.deep && !OIIO::ImageBufAlgo::zero(*buffer)) {
                const std::string recorded = buffer->geterror(true);
                error = rust::String::lossy(
                    recorded.empty() ? "OpenImageIO could not clear the image"
                                     : recorded.c_str());
                return {};
            }
            return buffer;
        });
}

std::unique_ptr<ImageBuf>
imagebuf_new_from_buffer(const ImageSpec& spec, uint8_t* buffer,
                         int64_t xstride, int64_t ystride, int64_t zstride)
{
    return detail::guarded<std::unique_ptr<ImageBuf>>(
        detail::no_channel, "wrap pixels", [&] {
            return std::make_unique<ImageBuf>(spec, buffer, xstride, ystride,
                                              zstride);
        });
}

std::unique_ptr<ImageBuf>
imagebuf_clone_checked(const ImageBuf& imagebuf, rust::String& error)
{
    // The copy constructor catches its own allocation failure, records an
    // error on the copy, and returns it anyway — with the source's
    // pixels_valid flag still set and its pixels null, a shape whose first
    // read divides by a zero tile width or dereferences a null cache. Check
    // the error state here so the broken copy never crosses into Rust. It does
    // not catch a throw while copying the specification's own storage.
    return detail::guarded<std::unique_ptr<ImageBuf>>(
        error, "copy image", [&]() -> std::unique_ptr<ImageBuf> {
            // The copy of a deep image goes back to subimage 0, read or not
            // (imagebuf.cpp:568-581 at v3.2.3.0), and one that was not read yet
            // would then take its samples from there.
            if (detail::holds_deep(imagebuf)
                && (imagebuf.subimage() > 0 || imagebuf.miplevel() > 0))
                detail::require_pixels(imagebuf);
            auto copy = std::make_unique<ImageBuf>(imagebuf);
            if (copy->has_error()) {
                const std::string recorded = copy->geterror(true);
                error = rust::String::lossy(
                    recorded.empty() ? "OpenImageIO could not copy the image"
                                     : recorded.c_str());
                return {};
            }
            return copy;
        });
}

void
imagebuf_reset(ImageBuf& imagebuf)
{
    detail::guarded<void>(imagebuf, "reset image", [&] { imagebuf.reset(); });
}

void
imagebuf_reset_from_file(ImageBuf& imagebuf, rust::Str name, int subimage,
                         int miplevel, std::shared_ptr<ImageCache> imagecache,
                         const ImageSpec* config, IOProxy* ioproxy)
{
    detail::guarded<void>(imagebuf, "open image", [&] {
        std::string_view c_name(name.data(), name.size());
        imagebuf.reset(c_name, subimage, miplevel, std::move(imagecache),
                       config, ioproxy);
    });
}

void
imagebuf_reset_from_spec(ImageBuf& imagebuf, const ImageSpec& spec,
                         InitializePixels zero)
{
    detail::guarded<void>(imagebuf, "allocate image", [&] {
        detail::replacing_image(imagebuf, [&] { imagebuf.reset(spec, zero); });
    });
}

void
imagebuf_reset_from_buffer(ImageBuf& imagebuf, const ImageSpec& spec,
                           uint8_t* buffer, int64_t xstride, int64_t ystride,
                           int64_t zstride)
{
    detail::guarded<void>(
        imagebuf, "wrap pixels",
        [&] { imagebuf.reset(spec, buffer, xstride, ystride, zstride); });
}

bool
imagebuf_make_writeable(ImageBuf& imagebuf, bool keep_cache_type)
{
    return detail::guarded<bool>(imagebuf, "read pixels", [&] {
        return detail::replacing_pixels(imagebuf, [&] {
            return imagebuf.make_writable(keep_cache_type);
        });
    });
}


bool
imagebuf_read(ImageBuf& imagebuf, int subimage, int miplevel, bool force,
              TypeDesc convert)
{
    return detail::guarded<bool>(imagebuf, "read pixels", [&] {
        return detail::reading_level(imagebuf, subimage, miplevel, [&] {
            return imagebuf.read(subimage, miplevel, force, convert);
        });
    });
}

bool
imagebuf_read_subset(ImageBuf& imagebuf, int subimage, int miplevel,
                     int chbegin, int chend, bool force, TypeDesc convert)
{
    return detail::guarded<bool>(imagebuf, "read pixels", [&] {
        return detail::reading_level(imagebuf, subimage, miplevel, [&] {
            return imagebuf.read(subimage, miplevel, chbegin, chend, force,
                                 convert);
        });
    });
}

bool
imagebuf_init_spec(ImageBuf& imagebuf, rust::Str filename, int subimage,
                   int miplevel)
{
    return detail::guarded<bool>(imagebuf, "read image header", [&] {
        std::string_view c_filename(filename.data(), filename.size());
        return imagebuf.init_spec(c_filename, subimage, miplevel);
    });
}

namespace {
// Sets a buffer's oiio:BitsPerSample aside for one explicit-format write and
// puts it back afterwards, in the same place among the buffer's attributes.
//
// A buffer read from a 10-bit DPX or Cineon file carries
// oiio:BitsPerSample=10. ImageBuf::write copies every attribute into the
// writer's spec and changes only the format (imagebuf.cpp:1797 and 1809-1811
// at v3.2.3.0, 1770 at v3.1.12.0), and the TIFF writer honours that attribute
// for uint16 (tiffoutput.cpp:587 and 600-607 at v3.2.3.0). So a request for a
// 16-bit file wrote a 10-bit one, and every value off the 10-bit grid came back
// rounded to it. oiiotool drops the attribute whenever it is given an output
// format (oiiotool.cpp:889-892 at v3.2.3.0); an explicit format here means
// the same. A write with no format keeps the source's depth, as a plain
// oiiotool copy does.
//
// The attribute is moved out and back, ParamValue's moves are noexcept, and
// the list keeps its capacity across the erase, so the restore has no need to
// allocate; it still catches, because it runs in a destructor.
class BitsPerSampleSetAside {
public:
    BitsPerSampleSetAside(ImageBuf& imagebuf, TypeDesc dtype)
        : m_imagebuf(imagebuf)
    {
        if (dtype == OIIO::TypeUnknown)
            return;
        OIIO::ParamValueList& attribs = imagebuf.specmod().extra_attribs;
        auto found = attribs.find("oiio:BitsPerSample", OIIO::TypeUnknown,
                                  false);
        if (found == attribs.end())
            return;
        if (found->get_int(0) == static_cast<int>(dtype.basesize() * 8))
            return;
        m_index = static_cast<std::size_t>(found - attribs.begin());
        m_saved = std::move(*found);
        attribs.erase(found);
        m_active = true;
    }

    ~BitsPerSampleSetAside()
    {
        if (!m_active)
            return;
        try {
            OIIO::ParamValueList& attribs
                = m_imagebuf.specmod().extra_attribs;
            // A write that re-read the buffer from its own file has put the
            // attribute back already; a second copy would be a duplicate.
            if (attribs.find("oiio:BitsPerSample", OIIO::TypeUnknown, false)
                != attribs.end())
                return;
            const std::size_t index = std::min(m_index, attribs.size());
            const auto at = static_cast<std::ptrdiff_t>(index);
            attribs.insert(attribs.begin() + at, std::move(m_saved));
        } catch (...) {
        }
    }

    BitsPerSampleSetAside(const BitsPerSampleSetAside&)            = delete;
    BitsPerSampleSetAside& operator=(const BitsPerSampleSetAside&) = delete;

private:
    ImageBuf& m_imagebuf;
    OIIO::ParamValue m_saved;
    std::size_t m_index = 0;
    bool m_active       = false;
};

bool
write_file(ImageBuf& imagebuf, rust::Str filename, TypeDesc dtype,
           rust::Str fileformat)
{
    std::string_view c_filename(filename.data(), filename.size());
    std::string_view c_fileformat(fileformat.data(), fileformat.size());
    // ImageBuf::write opens, writes and closes a writer of its own and
    // returns what close() said (imagebuf.cpp:1850-1862 at v3.2.3.0; v3.1.12.0
    // ignores close() altogether). A JPEG-2000 encode that fails reports
    // success to it, and the message dies with that writer, so the failures
    // that can be known in advance are refused here (ffi_jpeg2000_guard.h).
    // The writer is found the way ImageBuf::write finds it: by the format,
    // or by the file name when no format is given, and an empty file name
    // means the buffer's own (imagebuf.cpp:1752-1758 at v3.2.3.0).
    const std::string_view target = c_filename.empty()
                                        ? std::string_view(imagebuf.name())
                                        : c_filename;
    const std::string_view lookup = c_fileformat.empty() ? target
                                                         : c_fileformat;
    if (!lookup.empty()) {
        auto probe = ImageOutput::create(lookup);
        if (!probe) {
            // ImageBuf::write fails the same lookup and records the message
            // itself; take this one so it is not reported twice.
            OIIO::geterror(true);
        } else if (std::string_view(probe->format_name()) == "jpeg2000") {
            const std::string reason
                = oiio::jpeg2000_guard::refusal(target, imagebuf.spec(),
                                                true);
            if (!reason.empty()) {
                imagebuf.errorfmt("{}", reason);
                return false;
            }
        }
    }
    // An explicit format is the bit depth the caller asked for; a depth the
    // buffer inherited from its source does not override it.
    BitsPerSampleSetAside set_aside(imagebuf, dtype);
    return imagebuf.write(c_filename, dtype, c_fileformat);
}
}  // namespace

bool
imagebuf_write(ImageBuf& imagebuf, rust::Str filename, TypeDesc dtype,
               rust::Str fileformat)
{
    return detail::guarded<bool>(imagebuf, "write file", [&] {
        return detail::reading_pixels(imagebuf, [&] {
            return write_file(imagebuf, filename, dtype, fileformat);
        });
    });
}

void
imagebuf_set_write_format(ImageBuf& imagebuf, TypeDesc format)
{
    detail::guarded<void>(imagebuf, "store write format",
                          [&] { imagebuf.set_write_format(format); });
}

void
imagebuf_set_write_format_from_channel_names(ImageBuf& imagebuf,
                                             rust::Slice<const TypeDesc> format)
{
    detail::guarded<void>(imagebuf, "store write format", [&] {
        OIIO::cspan<TypeDesc> c_format(format.data(), format.size());
        imagebuf.set_write_format(c_format);
    });
}

void
imagebuf_set_write_tiles(ImageBuf& imagebuf, int width, int height, int depth)
{
    detail::guarded<void>(
        imagebuf, "store tile size",
        [&] { imagebuf.set_write_tiles(width, height, depth); });
}

void
imagebuf_set_write_ioproxy(ImageBuf& imagebuf, IOProxy* ioproxy)
{
    detail::guarded<void>(imagebuf, "store proxy",
                          [&] { imagebuf.set_write_ioproxy(ioproxy); });
}

bool
imagebuf_write_to_imageoutput(ImageBuf& imagebuf, ImageOutput* out)
{
    return detail::guarded<bool>(imagebuf, "write pixels", [&] {
        return detail::reading_pixels(imagebuf, [&] {
            return imagebuf.write(out);
        });
    });
}

void
imagebuf_copy_metadata(ImageBuf& imagebuf, const ImageBuf& src)
{
    detail::guarded<void>(imagebuf, "copy attributes",
                          [&] { imagebuf.copy_metadata(src); });
}

bool
imagebuf_copy_pixels(ImageBuf& imagebuf, const ImageBuf& src)
{
    return detail::guarded<bool>(imagebuf, "copy pixels", [&] {
        const detail::ReadFirst reads(imagebuf, src);
        return imagebuf.copy_pixels(src);
    });
}

bool
imagebuf_copy(ImageBuf& imagebuf, const ImageBuf& src, TypeDesc format)
{
    return detail::guarded<bool>(imagebuf, "copy image", [&] {
        const detail::ReadFirst reads(src);
        return detail::replacing_image(imagebuf, [&] {
            if (detail::holds_deep(src)) {
                detail::copy_deep_image(imagebuf, src);
                return true;
            }
            return imagebuf.copy(src, format);
        });
    });
}

std::unique_ptr<ImageBuf>
imagebuf_copy_to_imagebuf(const ImageBuf& imagebuf, TypeDesc format)
{
    return detail::guarded<std::unique_ptr<ImageBuf>>(
        imagebuf, "copy image", [&] {
            return detail::reading_pixels(imagebuf, [&] {
                if (detail::holds_deep(imagebuf)) {
                    auto copy = std::make_unique<ImageBuf>();
                    detail::copy_deep_image(*copy, imagebuf);
                    return copy;
                }
                return std::make_unique<ImageBuf>(imagebuf.copy(format));
            });
        });
}

void
imagebuf_swap(ImageBuf& imagebuf, ImageBuf& other)
{
    detail::guarded<void>(imagebuf, "swap images",
                          [&] { imagebuf.swap(other); });
}

float
imagebuf_getchannel(const ImageBuf& imagebuf, int x, int y, int z, int c,
                    WrapMode wrap)
{
    return detail::guarded<float>(imagebuf, "read pixel", [&] {
        return detail::reading_pixels(imagebuf, [&] {
            return imagebuf.getchannel(x, y, z, c, wrap);
        });
    });
}

void
imagebuf_getpixel(const ImageBuf& imagebuf, int x, int y, int z, float* pixel,
                  int maxchannels, WrapMode wrap)
{
    detail::guarded<void>(imagebuf, "read pixel", [&] {
        detail::reading_pixels(imagebuf, [&] {
            imagebuf.getpixel(x, y, z, pixel, maxchannels, wrap);
        });
    });
}

void
imagebuf_interppixel(const ImageBuf& imagebuf, float x, float y, float* pixel,
                     WrapMode wrap)
{
    detail::guarded<void>(imagebuf, "interpolate pixel", [&] {
        detail::reading_pixels(imagebuf, [&] {
            imagebuf.interppixel(x, y, pixel, wrap);
        });
    });
}

void
imagebuf_interppixel_NDC(const ImageBuf& imagebuf, float s, float t,
                         float* pixel, WrapMode wrap)
{
    detail::guarded<void>(imagebuf, "interpolate pixel", [&] {
        detail::reading_pixels(imagebuf, [&] {
            imagebuf.interppixel_NDC(s, t, pixel, wrap);
        });
    });
}

void
imagebuf_interppixel_bicubic(const ImageBuf& imagebuf, float x, float y,
                             float* pixel, WrapMode wrap)
{
    detail::guarded<void>(imagebuf, "interpolate pixel", [&] {
        detail::reading_pixels(imagebuf, [&] {
            imagebuf.interppixel_bicubic(x, y, pixel, wrap);
        });
    });
}

void
imagebuf_interppixel_bicubic_NDC(const ImageBuf& imagebuf, float s, float t,
                                 float* pixel, WrapMode wrap)
{
    detail::guarded<void>(imagebuf, "interpolate pixel", [&] {
        detail::reading_pixels(imagebuf, [&] {
            imagebuf.interppixel_bicubic_NDC(s, t, pixel, wrap);
        });
    });
}

void
imagebuf_setpixel(ImageBuf& imagebuf, int x, int y, int z,
                  rust::Slice<const float> pixel)
{
    detail::guarded<void>(imagebuf, "store pixel", [&] {
        detail::reading_pixels(imagebuf, [&] {
            OIIO::cspan<float> c_pixel(pixel.data(), pixel.size());
            imagebuf.setpixel(x, y, z, c_pixel);
        });
    });
}

void
imagebuf_setpixel_i(ImageBuf& imagebuf, int i, rust::Slice<const float> pixel)
{
    detail::guarded<void>(imagebuf, "store pixel", [&] {
        // ImageBuf::setpixel(int i, ..) resolves the linear index with
        // `i % spec().width` and `i / spec().width`, so an image with no pixels
        // divides by zero. Out-of-range coordinates are absorbed by the
        // iterator it delegates to, but the division happens first.
        const OIIO::ImageSpec& spec = imagebuf.spec();
        if (spec.width <= 0 || spec.height <= 0)
            return;
        if (i < 0 || int64_t(i) >= int64_t(spec.width) * int64_t(spec.height))
            return;
        detail::reading_pixels(imagebuf, [&] {
            OIIO::cspan<float> c_pixel(pixel.data(), pixel.size());
            imagebuf.setpixel(i, c_pixel);
        });
    });
}

void
imagebuf_setpixel_with_coordinates(ImageBuf& imagebuf, int x, int y, int z,
                                   const float* pixel, int maxchannels)
{
    detail::guarded<void>(imagebuf, "store pixel", [&] {
        detail::reading_pixels(imagebuf, [&] {
            imagebuf.setpixel(x, y, z, pixel, maxchannels);
        });
    });
}

bool
imagebuf_get_pixels(const ImageBuf& imagebuf, ROI roi, TypeDesc format,
                    uint8_t* result, int64_t xstride, int64_t ystride,
                    int64_t zstride)
{
    return detail::guarded<bool>(imagebuf, "copy pixels", [&] {
        return detail::reading_pixels(imagebuf, [&] {
            return imagebuf.get_pixels(roi, format, result, xstride, ystride,
                                       zstride);
        });
    });
}

bool
imagebuf_set_pixels(ImageBuf& imagebuf, ROI roi, TypeDesc format,
                    const uint8_t* data, int64_t xstride, int64_t ystride,
                    int64_t zstride)
{
    return detail::guarded<bool>(imagebuf, "store pixels", [&] {
        return detail::reading_pixels(imagebuf, [&] {
            return imagebuf.set_pixels(roi, format, data, xstride, ystride,
                                       zstride);
        });
    });
}

namespace {
// Shared validation for the bounded pixel calls: the region must be non-empty
// and the buffer must hold exactly one contiguous value per channel, pixel,
// row and slice of it.
inline bool
bounded_roi_layout(const ROI& roi, TypeDesc format, std::size_t buffer_bytes,
                   detail::PixelLayout& layout)
{
    const int64_t width    = static_cast<int64_t>(roi.xend) - roi.xbegin;
    const int64_t height   = static_cast<int64_t>(roi.yend) - roi.ybegin;
    const int64_t depth    = static_cast<int64_t>(roi.zend) - roi.zbegin;
    const int64_t channels = static_cast<int64_t>(roi.chend) - roi.chbegin;
    return detail::bounded_pixel_layout(channels, width, height, depth, format,
                                        buffer_bytes, layout);
}
}  // namespace

bool
imagebuf_get_pixels_span(const ImageBuf& imagebuf, const ROI& roi,
                         TypeDesc format, rust::Slice<uint8_t> result)
{
    return detail::guarded<bool>(imagebuf, "copy pixels", [&] {
        detail::PixelLayout layout;
        if (!bounded_roi_layout(roi, format, result.size(), layout))
            return false;
        return detail::reading_pixels(imagebuf, [&] {
            return imagebuf.get_pixels(roi, format, result.data(),
                                       layout.x_stride, layout.y_stride,
                                       layout.z_stride);
        });
    });
}

bool
imagebuf_set_pixels_span(ImageBuf& imagebuf, const ROI& roi, TypeDesc format,
                         rust::Slice<const uint8_t> data)
{
    return detail::guarded<bool>(imagebuf, "store pixels", [&] {
        detail::PixelLayout layout;
        if (!bounded_roi_layout(roi, format, data.size(), layout))
            return false;
        return detail::reading_pixels(imagebuf, [&] {
            return imagebuf.set_pixels(roi, format, data.data(),
                                       layout.x_stride, layout.y_stride,
                                       layout.z_stride);
        });
    });
}

bool
imagebuf_initialized(const ImageBuf& imagebuf) noexcept
{
    return imagebuf.initialized();
}

IBStorage
imagebuf_storage(const ImageBuf& imagebuf) noexcept
{
    return imagebuf.storage();
}

const ImageSpec&
imagebuf_spec(const ImageBuf& imagebuf)
{
    return detail::guarded<const ImageSpec&>(
        imagebuf, "read image header", no_spec(),
        [&]() -> const ImageSpec& { return imagebuf.spec(); });
}

ImageSpec&
imagebuf_specmod(ImageBuf& imagebuf)
{
    return detail::guarded<ImageSpec&>(
        imagebuf, "read image header", discarded_spec(),
        [&]() -> ImageSpec& { return imagebuf.specmod(); });
}

const ImageSpec&
imagebuf_nativespec(const ImageBuf& imagebuf)
{
    return detail::guarded<const ImageSpec&>(
        imagebuf, "read image header", no_spec(),
        [&]() -> const ImageSpec& { return imagebuf.nativespec(); });
}

bool
imagebuf_has_thumbnail(const ImageBuf& imagebuf)
{
    return detail::guarded<bool>(imagebuf, "read image header",
                                 [&] { return imagebuf.has_thumbnail(); });
}

std::shared_ptr<ImageBuf>
imagebuf_get_thumbnail(const ImageBuf& imagebuf)
{
    return detail::guarded<std::shared_ptr<ImageBuf>>(
        imagebuf, "read image header",
        [&] { return imagebuf.get_thumbnail(); });
}

void
imagebuf_set_thumbnail(ImageBuf& imagebuf, const ImageBuf& thumb)
{
    detail::guarded<void>(imagebuf, "store thumbnail",
                          [&] { imagebuf.set_thumbnail(thumb); });
}

void
imagebuf_clear_thumbnail(ImageBuf& imagebuf)
{
    detail::guarded<void>(imagebuf, "remove thumbnail",
                          [&] { imagebuf.clear_thumbnail(); });
}

// Both of these return a string_view. Handing that straight to rust::Str
// selects its std::string constructor, which materialises a temporary and
// leaves the returned Str pointing at freed memory. Constructing from the
// view's own data and size keeps the pointer inside the ImageBuf, whose
// lifetime the Rust signature already borrows.
rust::Str
imagebuf_name(const ImageBuf& imagebuf)
{
    return detail::guarded<rust::Str>(imagebuf, "read file name", [&] {
        const OIIO::string_view name = imagebuf.name();
        return rust::Str(name.data(), name.size());
    });
}

rust::Str
imagebuf_file_format_name(const ImageBuf& imagebuf)
{
    return detail::guarded<rust::Str>(imagebuf, "read image header", [&] {
        const OIIO::string_view format = imagebuf.file_format_name();
        return rust::Str(format.data(), format.size());
    });
}

int
imagebuf_subimage(const ImageBuf& imagebuf) noexcept
{
    return imagebuf.subimage();
}

int
imagebuf_nsubimages(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.nsubimages(); });
}

int
imagebuf_miplevel(const ImageBuf& imagebuf) noexcept
{
    return imagebuf.miplevel();
}

int
imagebuf_nmiplevels(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.nmiplevels(); });
}

int
imagebuf_nchannels(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.nchannels(); });
}

int
imagebuf_xbegin(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.xbegin(); });
}

int
imagebuf_ybegin(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.ybegin(); });
}

int
imagebuf_zbegin(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.zbegin(); });
}

int
imagebuf_xend(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.xend(); });
}

int
imagebuf_yend(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.yend(); });
}

int
imagebuf_zend(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.zend(); });
}

int
imagebuf_xmin(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.xmin(); });
}

int
imagebuf_ymin(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.ymin(); });
}

int
imagebuf_zmin(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.zmin(); });
}

int
imagebuf_xmax(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.xmax(); });
}

int
imagebuf_ymax(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.ymax(); });
}

int
imagebuf_zmax(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.zmax(); });
}

int
imagebuf_orientation(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.orientation(); });
}

void
imagebuf_set_orientation(ImageBuf& imagebuf, int orient)
{
    detail::guarded<void>(imagebuf, "store orientation",
                          [&] { imagebuf.set_orientation(orient); });
}

int
imagebuf_oriented_width(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.oriented_width(); });
}

int
imagebuf_oriented_height(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.oriented_height(); });
}

int
imagebuf_oriented_x(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.oriented_x(); });
}

int
imagebuf_oriented_y(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.oriented_y(); });
}

int
imagebuf_oriented_full_width(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.oriented_full_width(); });
}

int
imagebuf_oriented_full_height(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(
        imagebuf, "read image header",
        [&] { return imagebuf.oriented_full_height(); });
}

int
imagebuf_oriented_full_x(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.oriented_full_x(); });
}

int
imagebuf_oriented_full_y(const ImageBuf& imagebuf)
{
    return detail::guarded<int>(imagebuf, "read image header",
                                [&] { return imagebuf.oriented_full_y(); });
}

// ImageBuf::set_origin stores the origin as given (imagebuf.cpp:3205-3211 at
// v3.2.3.0), and every later end is computed as origin plus size in int:
// ImageBuf::xend and the pixel iterators among them (:3043, :3620). An origin
// within the size of INT_MAX makes that signed overflow, and the end wraps to
// below the beginning. Such an origin is refused here and the buffer is left
// as it was, with the reason recorded on it for geterror. The bound is the
// one ImageSpec::to_sys applies on the Rust side, not a workaround for a
// defect a release could fix, so it is not version-gated.
void
imagebuf_set_origin(ImageBuf& imagebuf, int x, int y, int z)
{
    detail::guarded<void>(imagebuf, "store origin", [&] {
        const ImageSpec& spec = imagebuf.spec();
        const int64_t origin[3] = { x, y, z };
        const int64_t size[3]   = { spec.width, spec.height, spec.depth };
        const char* axis[3]     = { "x", "y", "z" };
        for (int i = 0; i < 3; ++i) {
            if (origin[i] + size[i] > std::numeric_limits<int>::max()) {
                imagebuf.errorfmt("set origin: the data window would end past "
                                  "i32::MAX on {}: origin {} plus size {}",
                                  axis[i], origin[i], size[i]);
                return;
            }
        }
        imagebuf.set_origin(x, y, z);
    });
}

void
imagebuf_set_full(ImageBuf& imagebuf, int xbegin, int xend, int ybegin,
                  int yend, int zbegin, int zend)
{
    detail::guarded<void>(
        imagebuf, "store display window",
        [&] { imagebuf.set_full(xbegin, xend, ybegin, yend, zbegin, zend); });
}

ROI
imagebuf_roi(const ImageBuf& imagebuf)
{
    return detail::guarded<ROI>(imagebuf, "read image header",
                                [&] { return imagebuf.roi(); });
}

ROI
imagebuf_roi_full(const ImageBuf& imagebuf)
{
    return detail::guarded<ROI>(imagebuf, "read image header",
                                [&] { return imagebuf.roi_full(); });
}

void
imagebuf_set_roi_full(ImageBuf& imagebuf, const ROI& newroi)
{
    detail::guarded<void>(imagebuf, "store display window",
                          [&] { imagebuf.set_roi_full(newroi); });
}

bool
imagebuf_contains_roi(const ImageBuf& imagebuf, ROI roi)
{
    return detail::guarded<bool>(imagebuf, "read image header",
                                 [&] { return imagebuf.contains_roi(roi); });
}

bool
imagebuf_pixels_valid(const ImageBuf& imagebuf) noexcept
{
    return imagebuf.pixels_valid();
}

TypeDesc
imagebuf_pixeltype(const ImageBuf& imagebuf)
{
    return detail::guarded<TypeDesc>(imagebuf, "read image header",
                                     [&] { return imagebuf.pixeltype(); });
}

uint8_t*
imagebuf_localpixels_mut(ImageBuf& imagebuf)
{
    return detail::guarded<uint8_t*>(imagebuf, "read pixels", [&] {
        return detail::reading_pixels(imagebuf, [&] {
            return (uint8_t*)(imagebuf.localpixels());
        });
    });
}

const uint8_t*
imagebuf_localpixels(const ImageBuf& imagebuf)
{
    return detail::guarded<const uint8_t*>(imagebuf, "read pixels", [&] {
        return detail::reading_pixels(imagebuf, [&] {
            return (const uint8_t*)(imagebuf.localpixels());
        });
    });
}


int64_t
imagebuf_pixel_stride(const ImageBuf& imagebuf)
{
    return detail::guarded<int64_t>(imagebuf, "read pixel stride",
                                    [&] { return imagebuf.pixel_stride(); });
}

int64_t
imagebuf_scanline_stride(const ImageBuf& imagebuf)
{
    return detail::guarded<int64_t>(imagebuf, "read scanline stride",
                                    [&] { return imagebuf.scanline_stride(); });
}

int64_t
imagebuf_z_stride(const ImageBuf& imagebuf)
{
    return detail::guarded<int64_t>(imagebuf, "read plane stride",
                                    [&] { return imagebuf.z_stride(); });
}

bool
imagebuf_contiguous(const ImageBuf& imagebuf)
{
    return detail::guarded<bool>(imagebuf, "read pixels", [&] {
        return detail::reading_pixels(imagebuf, [&] {
            return imagebuf.contiguous();
        });
    });
}

bool
imagebuf_cachedpixels(const ImageBuf& imagebuf) noexcept
{
    return imagebuf.cachedpixels();
}

std::shared_ptr<ImageCache>
imagebuf_imagecache(const ImageBuf& imagebuf) noexcept
{
    return imagebuf.imagecache();
}

const uint8_t*
imagebuf_pixeladdr(const ImageBuf& imagebuf, int x, int y, int z, int ch)
{
    return detail::guarded<const uint8_t*>(imagebuf, "read pixels", [&] {
        return detail::reading_pixels(imagebuf, [&] {
            return (const uint8_t*)(imagebuf.pixeladdr(x, y, z, ch));
        });
    });
}

uint8_t*
imagebuf_pixeladdr_mut(const ImageBuf& imagebuf, int x, int y, int z, int ch)
{
    return detail::guarded<uint8_t*>(imagebuf, "read pixels", [&] {
        return detail::reading_pixels(imagebuf, [&] {
            return (uint8_t*)(imagebuf.pixeladdr(x, y, z, ch));
        });
    });
}

int
imagebuf_pixelindex(const ImageBuf& imagebuf, int x, int y, int z,
                    bool check_range)
{
    return detail::guarded<int>(
        imagebuf, "read image header", -1,
        [&] { return imagebuf.pixelindex(x, y, z, check_range); });
}

bool
imagebuf_merge_metadata(ImageBuf& imagebuf, const ImageBuf& src,
                        bool override_existing, rust::Str pattern,
                        rust::String& error)
{
    // The pattern is handed to std::regex, whose constructor throws
    // regex_error on an invalid expression.
    return detail::guarded<bool>(error, "merge attributes", [&] {
        imagebuf.merge_metadata(src, override_existing,
                                OIIO::string_view(pattern.data(),
                                                  pattern.size()));
        return true;
    });
}

int
imagebuf_threads(const ImageBuf& imagebuf) noexcept
{
    return imagebuf.threads();
}

// OpenImageIO declares threads(int) const over a plain mutable int, so the
// setter compiles against a const reference too; the bridge requires the
// exclusive borrow instead, which is what makes the unsynchronized int sound
// from Rust.
void
imagebuf_set_threads(ImageBuf& imagebuf, int count) noexcept
{
    imagebuf.threads(count);
}

void
imagebuf_error(const ImageBuf& imagebuf, rust::Str message)
{
    detail::guarded<void>(imagebuf, "record error", [&] {
        std::string_view c_message(message.data(), message.size());
        imagebuf.error(c_message);
    });
}

bool
imagebuf_has_error(const ImageBuf& imagebuf) noexcept
{
    return imagebuf.has_error();
}

rust::String
imagebuf_geterror(const ImageBuf& imagebuf, bool clear)
{
    // OpenImageIO builds its error text from the file: a damaged EXR whose
    // attribute name is arbitrary bytes comes back quoted verbatim. Never
    // assume UTF-8.
    return detail::guarded_message("read error message", [&] {
        const std::string message = imagebuf.geterror(clear);
        return rust::String::lossy(message.data(), message.size());
    });
}

// A header that cannot be read answers that the image is deep. The flat pixel
// calls are refused then, and they are the ones that would go through a null
// pointer if the header came back deep on the next attempt. The deep calls
// check it again and do nothing to a flat image.
bool
imagebuf_deep(const ImageBuf& imagebuf)
{
    return detail::guarded<bool>(imagebuf, "read image header", true,
                                 [&] { return imagebuf.deep(); });
}

int
imagebuf_deep_samples(const ImageBuf& imagebuf, int x, int y, int z)
{
    return detail::guarded<int>(imagebuf, "read deep samples", [&] {
        return detail::reading_pixels(imagebuf, [&] {
            return imagebuf.deep_samples(x, y, z);
        });
    });
}

const uint8_t*
imagebuf_deep_pixel_ptr(const ImageBuf& imagebuf, int x, int y, int z, int c,
                        int s)
{
    return detail::guarded<const uint8_t*>(imagebuf, "read deep samples", [&] {
        return detail::reading_pixels(imagebuf, [&] {
            return (const uint8_t*)(imagebuf.deep_pixel_ptr(x, y, z, c, s));
        });
    });
}

float
imagebuf_deep_value(const ImageBuf& imagebuf, int x, int y, int z, int c, int s)
{
    return detail::guarded<float>(imagebuf, "read deep samples", [&] {
        return detail::reading_pixels(imagebuf, [&] {
            return imagebuf.deep_value(x, y, z, c, s);
        });
    });
}

uint32_t
imagebuf_deep_value_uint(const ImageBuf& imagebuf, int x, int y, int z, int c,
                         int s)
{
    return detail::guarded<uint32_t>(imagebuf, "read deep samples", [&] {
        return detail::reading_pixels(imagebuf, [&] {
            return imagebuf.deep_value_uint(x, y, z, c, s);
        });
    });
}

// The deep mutators below reach DeepData's deferred sample allocation, a vector
// resize sized from the recorded sample counts, which throws when a count is
// too large for the machine.
bool
imagebuf_set_deep_samples(ImageBuf& imagebuf, int x, int y, int z, int nsamples,
                          rust::String& error)
{
    return detail::guarded<bool>(error, "set deep samples", [&] {
        detail::reading_pixels(imagebuf, [&] {
            imagebuf.set_deep_samples(x, y, z, nsamples);
        });
        return true;
    });
}

bool
imagebuf_deep_insert_samples(ImageBuf& imagebuf, int x, int y, int z,
                             int samplepos, int nsamples, rust::String& error)
{
    return detail::guarded<bool>(error, "insert deep samples", [&] {
        detail::reading_pixels(imagebuf, [&] {
            imagebuf.deep_insert_samples(x, y, z, samplepos, nsamples);
        });
        return true;
    });
}

void
imagebuf_deep_erase_samples(ImageBuf& imagebuf, int x, int y, int z,
                            int samplepos, int nsamples)
{
    detail::guarded<void>(imagebuf, "erase deep samples", [&] {
        detail::reading_pixels(imagebuf, [&] {
            imagebuf.deep_erase_samples(x, y, z, samplepos, nsamples);
        });
    });
}

bool
imagebuf_set_deep_value(ImageBuf& imagebuf, int x, int y, int z, int c, int s,
                        float value, rust::String& error)
{
    return detail::guarded<bool>(error, "store deep sample", [&] {
        detail::reading_pixels(imagebuf, [&] {
            imagebuf.set_deep_value(x, y, z, c, s, value);
        });
        return true;
    });
}

bool
imagebuf_set_deep_value_uint(ImageBuf& imagebuf, int x, int y, int z, int c,
                             int s, uint32_t value, rust::String& error)
{
    return detail::guarded<bool>(error, "store deep sample", [&] {
        detail::reading_pixels(imagebuf, [&] {
            imagebuf.set_deep_value(x, y, z, c, s, value);
        });
        return true;
    });
}

bool
imagebuf_copy_deep_pixel(ImageBuf& imagebuf, int x, int y, int z,
                         const ImageBuf& src, int srcx, int srcy, int srcz)
{
    // Copying sizes the destination pixel, which can reach the deep storage
    // resize; false already means the copy did not happen.
    return detail::guarded<bool>(imagebuf, "copy deep pixel", [&] {
        return detail::reading_pixels(imagebuf, [&] {
            return detail::reading_pixels(src, [&] {
                return imagebuf.copy_deep_pixel(x, y, z, src, srcx, srcy, srcz);
            });
        });
    });
}

DeepData*
imagebuf_deepdata_mut(ImageBuf& imagebuf)
{
    return detail::guarded<DeepData*>(imagebuf, "read deep samples", [&] {
        return detail::reading_pixels(imagebuf, [&] {
            return imagebuf.deepdata();
        });
    });
}

const DeepData*
imagebuf_deepdata(const ImageBuf& imagebuf)
{
    return detail::guarded<const DeepData*>(imagebuf, "read deep samples", [&] {
        return detail::reading_pixels(imagebuf, [&] {
            return imagebuf.deepdata();
        });
    });
}

void
imagebuf_lock(const ImageBuf& imagebuf)
{
    detail::guarded<void>(imagebuf, "lock image", [&] { imagebuf.lock(); });
}

void
imagebuf_unlock(const ImageBuf& imagebuf)
{
    detail::guarded<void>(imagebuf, "unlock image", [&] { imagebuf.unlock(); });
}

WrapMode
wrapmode_from_string(rust::Str name)
{
    return detail::guarded<WrapMode>(detail::no_channel, "find wrap mode", [&] {
        std::string_view c_name(name.data(), name.size());
        return OIIO::ImageBuf::WrapMode_from_string(c_name);
    });
}

#pragma endregion ImageBuf

#pragma region ImageBuf::IteratorBase

int
imagebuf_iterator_x(const ImageBufIteratorBase& iterator) noexcept
{
    return iterator.x();
}

int
imagebuf_iterator_y(const ImageBufIteratorBase& iterator) noexcept
{
    return iterator.y();
}

int
imagebuf_iterator_z(const ImageBufIteratorBase& iterator) noexcept
{
    return iterator.z();
}

bool
imagebuf_iterator_valid(const ImageBufIteratorBase& iterator) noexcept
{
    return iterator.valid();
}

bool
imagebuf_iterator_valid_coordianates(const ImageBufIteratorBase& iterator,
                                     int x, int y, int z) noexcept
{
    return iterator.valid(x, y, z);
}

bool
imagebuf_iterator_exists(const ImageBufIteratorBase& iterator) noexcept
{
    return iterator.exists();
}

bool
imagebuf_iterator_done(const ImageBufIteratorBase& iterator) noexcept
{
    return iterator.done();
}

int
imagebuf_iterator_deep_samples(const ImageBufIteratorBase& iterator)
{
    return detail::guarded<int>(detail::no_channel, "read deep samples",
                                [&] { return iterator.deep_samples(); });
}

WrapMode
imagebuf_iterator_wrap(const ImageBufIteratorBase& iterator) noexcept
{
    return iterator.wrap();
}

void
imagebuf_iterator_pos(ImageBufIteratorBase& iterator, int x, int y, int z)
{
    detail::guarded<void>(detail::no_channel, "move iterator",
                          [&] { iterator.pos(x, y, z); });
}

void
imagebuf_iterator_next(ImageBufIteratorBase& iterator)
{
    detail::guarded<void>(detail::no_channel, "move iterator",
                          [&] { iterator++; });
}

ROI
imagebuf_iterator_range(const ImageBufIteratorBase& iterator) noexcept
{
    return iterator.range();
}

void
imagebuf_iterator_rerange(ImageBufIteratorBase& iterator, int xbegin, int xend,
                          int ybegin, int yend, int zbegin, int zend,
                          WrapMode wrap)
{
    detail::guarded<void>(detail::no_channel, "move iterator", [&] {
        iterator.rerange(xbegin, xend, ybegin, yend, zbegin, zend, wrap);
    });
}

const uint8_t*
imagebuf_iterator_rawptr(const ImageBufIteratorBase& iterator) noexcept
{
    return (const uint8_t*)(iterator.rawptr());
}

float
imagebuf_iterator_deep_value(const ImageBufIteratorBase& iterator, int c, int s)
{
    return detail::guarded<float>(detail::no_channel, "read deep samples",
                                  [&] { return iterator.deep_value(c, s); });
}

uint32_t
imagebuf_iterator_deep_value_uint(const ImageBufIteratorBase& iterator, int c,
                                  int s)
{
    return detail::guarded<uint32_t>(
        detail::no_channel, "read deep samples",
        [&] { return iterator.deep_value_uint(c, s); });
}

bool
imagebuf_iterator_localpixels(const ImageBufIteratorBase& iterator) noexcept
{
    return iterator.localpixels();
}

bool
imagebuf_iterator_has_error(const ImageBufIteratorBase& iterator) noexcept
{
    return iterator.has_error();
}

void
imagebuf_iterator_clear_error(ImageBufIteratorBase& iterator) noexcept
{
    iterator.clear_error();
}
#pragma endregion ImageBuf::IteratorBase
}  // namespace oiio
