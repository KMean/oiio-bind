#include "ffi_imagecache.h"
#include "ffi_guard.h"
#include "ffi_pixel.h"
#include "ffi_ripmap_guard.h"
#include "ffi_version.h"

#include <OpenImageIO/thread.h>
#include <algorithm>
#include <atomic>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <stdexcept>
#include <string>
#include <utility>

namespace oiio {
namespace detail {
namespace {
// Locking a spin_mutex does not throw. It guards the list and the marks;
// `failed_caches` lets a call skip both while nothing has failed.
OIIO::spin_mutex records_mutex;
CacheRecord* records  = nullptr;
bool untracked_failed = false;
std::atomic<int> failed_caches { 0 };
std::atomic<std::uint64_t> epoch { 1 };

struct CacheNote {
    const ImageCache* cache;
    std::size_t size;
    char text[256];
};
thread_local CacheNote cache_note {};
thread_local RefusalMemo last_refusal {};
}  // namespace

CacheRecord::CacheRecord(std::shared_ptr<const void> owner,
                         const ImageCache* cache) noexcept
    : m_owner(std::move(owner))
    , m_cache(cache)
{
    const std::lock_guard<OIIO::spin_mutex> lock(records_mutex);
    m_next = records;
    if (m_next != nullptr)
        m_next->m_previous = this;
    records = this;
    ++epoch;
}

// The owner is released after this body, so the address cannot be in use again
// while the record is still listed.
CacheRecord::~CacheRecord()
{
    const std::lock_guard<OIIO::spin_mutex> lock(records_mutex);
    if (m_previous != nullptr)
        m_previous->m_next = m_next;
    else
        records = m_next;
    if (m_next != nullptr)
        m_next->m_previous = m_previous;
    if (m_failed)
        --failed_caches;
    ++epoch;
}

bool*
CacheRecord::failed_flag(const ImageCache* cache) noexcept
{
    for (CacheRecord* at = records; at != nullptr; at = at->m_next)
        if (at->m_cache == cache)
            return &at->m_failed;
    return &untracked_failed;
}

bool
any_cache_failed() noexcept
{
    return failed_caches != 0;
}

bool
cache_failed(const ImageCache* cache) noexcept
{
    const std::lock_guard<OIIO::spin_mutex> lock(records_mutex);
    return *CacheRecord::failed_flag(cache);
}

void
mark_cache_failed(const ImageCache* cache) noexcept
{
    const std::lock_guard<OIIO::spin_mutex> lock(records_mutex);
    bool* const failed = CacheRecord::failed_flag(cache);
    if (!*failed) {
        *failed = true;
        ++failed_caches;
        ++epoch;
    }
}

std::uint64_t
cache_epoch() noexcept
{
    return epoch;
}

RefusalMemo&
refusal_memo() noexcept
{
    return last_refusal;
}

bool
file_opens_unwind() noexcept
{
    return library_unwinds_file_opens();
}

void
clear_cache_note() noexcept
{
    cache_note.size = 0;
}

void
note_cache_failure(const ImageCache* cache, const char* reason) noexcept
{
    cache_note.cache = cache;
    cache_note.size  = 0;
    while (*reason != '\0' && cache_note.size < sizeof(cache_note.text))
        cache_note.text[cache_note.size++] = *reason++;
}

bool
has_cache_note(const ImageCache* cache) noexcept
{
    return cache_note.size != 0 && cache_note.cache == cache;
}

rust::String
with_cache_note(const ImageCache* cache, std::string recorded, bool clear)
{
    if (has_cache_note(cache)) {
        if (!recorded.empty())
            recorded += '\n';
        recorded.append(cache_note.text, cache_note.size);
        if (clear)
            clear_cache_note();
    }
    return rust::String::lossy(recorded.data(), recorded.size());
}
}  // namespace detail

namespace {
// What OpenImageIO recorded, without the note of an exception: the shims with
// an error parameter put that one there themselves.
rust::String
take_cache_error(ImageCache& imagecache)
{
    return rust::String::lossy(imagecache.geterror(true));
}

// Such a name must be stopped before find_file: the regex throw inside the
// ImageCacheFile constructor leaks a manually held file-cache bin lock on
// libraries before 3.2.3 (see ffi_pixel.h).
bool
malformed_name(rust::Str filename)
{
    return detail::malformed_udim_pattern(
        OIIO::string_view(filename.data(), filename.size()));
}

constexpr const char* malformed_name_message = OIIO_BIND_INVALID
    "the UDIM-like name cannot form a valid tile pattern";

// Whether get_image_info answers this from the pixels: the average and constant
// colours, which it reads from the tiles of the smallest level when the header
// does not have them.
bool
reads_tiles(rust::Str dataname)
{
    const std::string_view name(dataname.data(), dataname.size());
    return name.substr(0, 7) == "average" || name.substr(0, 8) == "constant";
}

// The name, for a shim that has no other answer to a malformed one. It throws
// before use_cache, so the cache stays in use.
OIIO::ustring
checked_name(rust::Str filename)
{
    if (malformed_name(filename))
        throw std::invalid_argument(malformed_name_message);
    return OIIO::ustring(filename.data(), filename.size());
}

// ImageCache::get_pixels promises zeros for pixels outside the data window
// (imagecache.h:938-940 at v3.2.3.0), but a contiguous read of every cached
// channel copies a whole span per tile, clipped to the tile and to xend and
// not to the window (imagecache.cpp:3717 at v3.2.3.0, :3673 at v3.1.12.0).
// The span jumps the loop past the per-pixel zeroing of columns right of
// the window (:3691, :3647), so those columns carry the tile's padding: the
// file's own bytes for TIFF, uninitialised memory for OpenEXR and autotiled
// scanline files. The shims always pass a contiguous span, so zero those
// columns after the read. Rows and planes outside the window, and reads
// that never took the span branch, are zero already, so the repair writes
// zeros only where zeros were promised.
void
zero_past_window(const ImageSpec& dims, const ROI& roi,
                 const detail::PixelLayout& layout,
                 rust::Slice<uint8_t> result)
{
    const int64_t window_end = static_cast<int64_t>(dims.x) + dims.width;
    if (roi.xend <= window_end)
        return;
    const int64_t first   = std::max<int64_t>(roi.xbegin, window_end)
                          - roi.xbegin;
    const int64_t columns = static_cast<int64_t>(roi.xend) - roi.xbegin
                            - first;
    uint8_t* const base = result.data();
    for (uint32_t z = 0; z < layout.depth; ++z)
        for (uint32_t y = 0; y < layout.height; ++y)
            std::memset(base + z * layout.z_stride + y * layout.y_stride
                            + first * layout.x_stride,
                        0, std::size_t(columns * layout.x_stride));
}

// Whether `miplevel` is an OpenEXR RIPMAP level, which the cache describes
// at the size of level 0 and fills from tiles it never wrote; see
// ffi_ripmap_guard.h. `file` is the file name, or the handle and per-thread
// record, exactly as the cache's own overloads take them. A level the cache
// cannot describe is left to the call being guarded, which reports it in its
// own words.
template<typename... File>
bool
refuse_ripmap_level(ImageCache& imagecache, int subimage, int miplevel,
                    rust::String& error, File... file)
{
    if (miplevel <= 0)
        return false;
    OIIO::ustring format;
    ImageSpec top;
    ImageSpec level;
    const bool described
        = imagecache.get_image_info(file..., subimage, 0,
                                    OIIO::ustring("fileformat"),
                                    OIIO::TypeString, &format)
          && imagecache.get_cache_dimensions(file..., top, subimage, 0)
          && imagecache.get_cache_dimensions(file..., level, subimage,
                                             miplevel);
    if (!described) {
        (void)imagecache.geterror(true);
        return false;
    }
    if (!ripmap_guard::misdescribed_level(format.string(), miplevel, top,
                                          level))
        return false;
    error = rust::String::lossy(ripmap_guard::refusal(miplevel));
    return true;
}

// The layout of a contiguous buffer of `buffer_bytes` for `roi`.
bool
roi_layout(const ROI& roi, TypeDesc format, std::size_t buffer_bytes,
           detail::PixelLayout& layout) noexcept
{
    const int64_t width    = static_cast<int64_t>(roi.xend) - roi.xbegin;
    const int64_t height   = static_cast<int64_t>(roi.yend) - roi.ybegin;
    const int64_t depth    = static_cast<int64_t>(roi.zend) - roi.zbegin;
    const int64_t channels = static_cast<int64_t>(roi.chend) - roi.chbegin;
    return detail::bounded_pixel_layout(channels, width, height, depth, format,
                                        buffer_bytes, layout);
}

// The read behind the two by-name span shims.
bool
read_span(ImageCache& imagecache, OIIO::ustring c_filename, int subimage,
          int miplevel, const ROI& roi, TypeDesc format,
          const detail::PixelLayout& layout, rust::Slice<uint8_t> result)
{
    const auto output = detail::writable_byte_span(result, layout);
    if (!imagecache.get_pixels(c_filename, subimage, miplevel, roi, format,
                               output))
        return false;
    // The window this read was clipped against; see zero_past_window. A
    // read the repair cannot be checked for is reported as failed rather
    // than returned with padding in it.
    ImageSpec dims;
    if (!imagecache.get_cache_dimensions(c_filename, dims, subimage, miplevel))
        return false;
    zero_past_window(dims, roi, layout, result);
    return true;
}

// Null when the cache cannot describe the file; it says why itself.
std::unique_ptr<ImageSpec>
native_spec_copy(ImageCache& imagecache, OIIO::ustring c_filename, int subimage)
{
    auto spec = std::make_unique<ImageSpec>();
    if (!imagecache.get_imagespec(c_filename, *spec, subimage))
        return {};
    return spec;
}
}  // namespace

std::shared_ptr<ImageCache>
imagecache_create(bool shared)
{
    return detail::guarded<std::shared_ptr<ImageCache>>(
        detail::library_error, "create image cache", [&] {
            std::shared_ptr<ImageCache> cache = OIIO::ImageCache::create(
                shared);
            // OpenImageIO keeps the shared cache alive by itself, so a record
            // that went away with this pointer would lose its mark.
            if (!cache || shared)
                return cache;
            const ImageCache* const address = cache.get();
            return detail::track_cache(std::move(cache), address);
        });
}

void
imagecache_destroy(std::shared_ptr<ImageCache> imagecache, bool teardown)
{
    detail::guarded<void>(detail::no_channel, "destroy image cache", [&] {
        if (imagecache)
            detail::use_cache(*imagecache, [&] {
                OIIO::ImageCache::destroy(imagecache, teardown);
            });
    });
}

bool
imagecache_attribute(ImageCache& imagecache, rust::Str name, TypeDesc type,
                     const uint8_t* val)
{
    return detail::guarded<bool>(detail::no_channel, "store setting", [&] {
        const std::string_view c_name(name.data(), name.size());
        return detail::use_cache(imagecache, [&] {
            return imagecache.attribute(c_name, type, val);
        });
    });
}

bool
imagecache_attribute_int(ImageCache& imagecache, rust::Str name, int val)
{
    return detail::guarded<bool>(detail::no_channel, "store setting", [&] {
        const std::string_view c_name(name.data(), name.size());
        return detail::use_cache(imagecache, [&] {
            return imagecache.attribute(c_name, val);
        });
    });
}

bool
imagecache_attribute_int_with_error(ImageCache& imagecache, rust::Str name,
                                    int val, rust::String& error)
{
    return detail::guarded<bool>(error, "store setting", [&] {
        const std::string_view c_name(name.data(), name.size());
        if (detail::use_cache(imagecache, [&] {
                return imagecache.attribute(c_name, val);
            }))
            return true;
        error = take_cache_error(imagecache);
        return false;
    });
}

bool
imagecache_attribute_float(ImageCache& imagecache, rust::Str name, float val)
{
    return detail::guarded<bool>(detail::no_channel, "store setting", [&] {
        const std::string_view c_name(name.data(), name.size());
        return detail::use_cache(imagecache, [&] {
            return imagecache.attribute(c_name, val);
        });
    });
}

bool
imagecache_attribute_float_with_error(ImageCache& imagecache, rust::Str name,
                                      float val, rust::String& error)
{
    return detail::guarded<bool>(error, "store setting", [&] {
        const std::string_view c_name(name.data(), name.size());
        if (detail::use_cache(imagecache, [&] {
                return imagecache.attribute(c_name, val);
            }))
            return true;
        error = take_cache_error(imagecache);
        return false;
    });
}

bool
imagecache_attribute_double(ImageCache& imagecache, rust::Str name, double val)
{
    return detail::guarded<bool>(detail::no_channel, "store setting", [&] {
        const std::string_view c_name(name.data(), name.size());
        return detail::use_cache(imagecache, [&] {
            return imagecache.attribute(c_name, val);
        });
    });
}

bool
imagecache_attribute_str(ImageCache& imagecache, rust::Str name, rust::Str val)
{
    return detail::guarded<bool>(detail::no_channel, "store setting", [&] {
        const std::string_view c_name(name.data(), name.size());
        const std::string_view c_val(val.data(), val.size());
        return detail::use_cache(imagecache, [&] {
            return imagecache.attribute(c_name, c_val);
        });
    });
}

bool
imagecache_getattribute(ImageCache& imagecache, rust::Str name, TypeDesc type,
                        const uint8_t* val)
{
    return detail::guarded<bool>(detail::no_channel, "read setting", [&] {
        const std::string_view c_name(name.data(), name.size());
        return detail::use_cache(imagecache, [&] {
            return imagecache.getattribute(c_name, type, (void*)val);
        });
    });
}

// The settings of one value are read from the cache object and not from its
// files, so they can still be read after an exception.
bool
imagecache_getattribute_int(ImageCache& imagecache, rust::Str name, int& val)
{
    return detail::guarded<bool>(detail::no_channel, "read setting", [&] {
        const std::string_view c_name(name.data(), name.size());
        return imagecache.getattribute(c_name, val);
    });
}

bool
imagecache_getattribute_float(ImageCache& imagecache, rust::Str name,
                              float& val)
{
    return detail::guarded<bool>(detail::no_channel, "read setting", [&] {
        const std::string_view c_name(name.data(), name.size());
        return imagecache.getattribute(c_name, val);
    });
}

bool
imagecache_getattribute_double(ImageCache& imagecache, rust::Str name,
                               double& val)
{
    return detail::guarded<bool>(detail::no_channel, "read setting", [&] {
        const std::string_view c_name(name.data(), name.size());
        return imagecache.getattribute(c_name, val);
    });
}

bool
imagecache_getattribute_string(ImageCache& imagecache, rust::Str name,
                               std::string& val)
{
    return detail::guarded<bool>(detail::no_channel, "read setting", [&] {
        const std::string_view c_name(name.data(), name.size());
        return imagecache.getattribute(c_name, val);
    });
}

TypeDesc
imagecache_getattributetype(ImageCache& imagecache, rust::Str name)
{
    return detail::guarded<TypeDesc>(
        detail::no_channel, "read setting type", [&] {
            const std::string_view c_name(name.data(), name.size());
            return imagecache.getattributetype(c_name);
        });
}

Perthread*
imagecache_get_perthread_info(ImageCache& imagecache, Perthread* thread_info)
{
    return detail::guarded<Perthread*>(
        detail::no_channel, "find thread state", [&] {
            return detail::use_cache(imagecache, [&] {
                return imagecache.get_perthread_info(thread_info);
            });
        });
}

Perthread*
imagecache_create_thread_info(ImageCache& imagecache)
{
    return detail::guarded<Perthread*>(
        detail::no_channel, "create thread state", [&] {
            return detail::use_cache(imagecache, [&] {
                return imagecache.create_thread_info();
            });
        });
}

// Not through use_cache: what was borrowed before an exception still has to be
// given back, and releasing it only drops references.
void
imagecache_destroy_thread_info(ImageCache& imagecache, Perthread* thread_info)
{
    detail::guarded<void>(detail::no_channel, "release thread state",
                          [&] { imagecache.destroy_thread_info(thread_info); });
}

ImageHandle*
imagecache_get_image_handle(ImageCache& imagecache, rust::Str filename,
                            Perthread* thread_info, const TextureOpt* options)
{
    return detail::guarded<ImageHandle*>(
        detail::no_channel, "resolve image name", [&]() -> ImageHandle* {
            return detail::noting_failure(imagecache, [&]() -> ImageHandle* {
                if (malformed_name(filename))
                    return nullptr;
                const OIIO::ustring c_filename(filename.data(),
                                               filename.size());
                return detail::use_open(imagecache, [&] {
                    return imagecache.get_image_handle(c_filename, thread_info,
                                                       options);
                });
            });
        });
}

bool
imagecache_good(ImageCache& imagecache, ImageHandle* file) noexcept
{
    return imagecache.good(file);
}

rust::String
imagecache_filename_from_handle(ImageCache& imagecache, ImageHandle* handle)
{
    return detail::guarded<rust::String>(
        detail::no_channel, "name image handle", [&] {
            const OIIO::ustring name = imagecache.filename_from_handle(handle);
            return rust::String::lossy(name.data(), name.size());
        });
}

// False alone means that the file has no answer. After an exception
// imagecache_geterror gives the reason.
bool
imagecache_get_image_info(ImageCache& imagecache, rust::Str filename,
                          int subimage, int miplevel, rust::Str dataname,
                          TypeDesc datatype, uint8_t* data)
{
    return detail::guarded<bool>(detail::no_channel, "query image", [&] {
        return detail::noting_failure(imagecache, [&] {
            if (malformed_name(filename))
                return false;
            const OIIO::ustring c_filename(filename.data(), filename.size());
            const OIIO::ustring c_dataname(dataname.data(), dataname.size());
            const auto query = [&] {
                return imagecache.get_image_info(c_filename, subimage, miplevel,
                                                 c_dataname, datatype,
                                                 (void*)data);
            };
            return reads_tiles(dataname) ? detail::use_cache(imagecache, query)
                                         : detail::use_open(imagecache, query);
        });
    });
}

bool
imagecache_get_image_info_with_handle(ImageCache& imagecache, ImageHandle* file,
                                      Perthread* thread_info, int subimage,
                                      int miplevel, rust::Str dataname,
                                      TypeDesc datatype, uint8_t* data)
{
    return detail::guarded<bool>(detail::no_channel, "query image", [&] {
        return detail::noting_failure(imagecache, [&] {
            const OIIO::ustring c_dataname(dataname.data(), dataname.size());
            const auto query = [&] {
                return imagecache.get_image_info(file, thread_info, subimage,
                                                 miplevel, c_dataname, datatype,
                                                 (void*)data);
            };
            return reads_tiles(dataname) ? detail::use_cache(imagecache, query)
                                         : detail::use_open(imagecache, query);
        });
    });
}

bool
imagecache_get_imagespec(ImageCache& imagecache, rust::Str filename,
                         ImageSpec& spec, int subimage, int miplevel,
                         bool native)
{
    return detail::guarded<bool>(detail::no_channel, "read image header", [&] {
        const OIIO::ustring c_filename = checked_name(filename);
        return detail::use_open(imagecache, [&] {
            return imagecache.get_imagespec(c_filename, spec, subimage,
                                            miplevel, native);
        });
    });
}

std::unique_ptr<ImageSpec>
imagecache_get_imagespec_copy(ImageCache& imagecache, rust::Str filename,
                              int subimage)
{
    return detail::guarded<std::unique_ptr<ImageSpec>>(
        detail::no_channel, "read image header",
        [&]() -> std::unique_ptr<ImageSpec> {
            if (malformed_name(filename))
                return {};
            const OIIO::ustring c_filename(filename.data(), filename.size());
            return detail::use_open(imagecache, [&] {
                return native_spec_copy(imagecache, c_filename, subimage);
            });
        });
}

std::unique_ptr<ImageSpec>
imagecache_get_imagespec_copy_with_error(ImageCache& imagecache,
                                         rust::Str filename, int subimage,
                                         rust::String& error)
{
    return detail::guarded<std::unique_ptr<ImageSpec>>(
        error, "read image header", [&] {
            std::unique_ptr<ImageSpec> spec;
            if (!malformed_name(filename)) {
                const OIIO::ustring c_filename(filename.data(),
                                               filename.size());
                spec = detail::use_open(imagecache, [&] {
                    return native_spec_copy(imagecache, c_filename, subimage);
                });
            }
            if (!spec)
                error = take_cache_error(imagecache);
            return spec;
        });
}

std::unique_ptr<ImageSpec>
imagecache_get_cache_dimensions_copy(ImageCache& imagecache,
                                     rust::Str filename, int subimage,
                                     int miplevel)
{
    return detail::guarded<std::unique_ptr<ImageSpec>>(
        detail::no_channel, "read image header",
        [&]() -> std::unique_ptr<ImageSpec> {
            if (malformed_name(filename))
                return {};
            const OIIO::ustring c_filename(filename.data(), filename.size());
            return detail::use_open(
                imagecache, [&]() -> std::unique_ptr<ImageSpec> {
                    ImageSpec native_spec;
                    if (!imagecache.get_imagespec(c_filename, native_spec,
                                                  subimage))
                        return {};

                    // get_cache_dimensions only overwrites the compact
                    // ImageDims prefix. Seed the object so the untouched
                    // format and semantic fields stay valid.
                    auto spec = std::make_unique<ImageSpec>(native_spec);
                    if (!imagecache.get_cache_dimensions(c_filename, *spec,
                                                         subimage, miplevel))
                        return {};
                    return spec;
                });
        });
}

std::unique_ptr<ImageSpec>
imagecache_get_image_spec_at_copy_with_error(ImageCache& imagecache,
                                             rust::Str filename, int subimage,
                                             int miplevel,
                                             rust::String& error)
{
    return detail::guarded<std::unique_ptr<ImageSpec>>(
        error, "read image header", [&]() -> std::unique_ptr<ImageSpec> {
            if (malformed_name(filename)) {
                error = rust::String::lossy(malformed_name_message);
                return {};
            }
            const OIIO::ustring c_filename(filename.data(), filename.size());
            return detail::use_open(
                imagecache, [&]() -> std::unique_ptr<ImageSpec> {
                    ImageSpec native_spec;
                    if (!imagecache.get_imagespec(c_filename, native_spec,
                                                  subimage)) {
                        error = take_cache_error(imagecache);
                        return {};
                    }

                    // Start with the native spec because get_cache_dimensions
                    // overwrites only the compact, mip-varying ImageDims
                    // prefix. This retains the native format, channel names,
                    // deep flag, and semantic channel indices.
                    auto cache_spec = std::make_unique<ImageSpec>(native_spec);
                    if (!imagecache.get_cache_dimensions(c_filename,
                                                         *cache_spec, subimage,
                                                         miplevel)) {
                        error = take_cache_error(imagecache);
                        return {};
                    }
                    // Every by-name read and tile borrow in the crate asks for
                    // this description first, so refusing here refuses them
                    // too.
                    if (refuse_ripmap_level(imagecache, subimage, miplevel,
                                            error, c_filename))
                        return {};
                    return cache_spec;
                });
        });
}

bool
imagecache_get_imagespec_with_handle(ImageCache& imagecache, ImageHandle* file,
                                     Perthread* thread_info, ImageSpec& spec,
                                     int subimage, int miplevel, bool native)
{
    return detail::guarded<bool>(detail::no_channel, "read image header", [&] {
        return detail::use_open(imagecache, [&] {
            return imagecache.get_imagespec(file, thread_info, spec, subimage,
                                            miplevel, native);
        });
    });
}

const ImageSpec*
imagecache_imagespec(ImageCache& imagecache, rust::Str filename, int subimage,
                     int miplevel, bool native)
{
    return detail::guarded<const ImageSpec*>(
        detail::no_channel, "read image header", [&] {
            const OIIO::ustring c_filename = checked_name(filename);
            return detail::use_open(imagecache, [&] {
                return imagecache.imagespec(c_filename, subimage, miplevel,
                                            native);
            });
        });
}

const ImageSpec*
imagecache_imagespec_with_handle(ImageCache& imagecache, ImageHandle* file,
                                 Perthread* thread_info, int subimage,
                                 int miplevel, bool native)
{
    return detail::guarded<const ImageSpec*>(
        detail::no_channel, "read image header", [&] {
            return detail::use_open(imagecache, [&] {
                return imagecache.imagespec(file, thread_info, subimage,
                                            miplevel, native);
            });
        });
}

// False alone means that the file has no thumbnail, so the reason for a throw
// goes on the thumbnail.
bool
imagecache_get_thumbnail(ImageCache& imagecache, rust::Str filename,
                         ImageBuf& thumbnail, int subimage)
{
    return detail::guarded<bool>(thumbnail, "decode thumbnail", [&] {
        if (malformed_name(filename))
            return false;
        const OIIO::ustring c_filename(filename.data(), filename.size());
        return detail::use_cache(imagecache, [&] {
            return imagecache.get_thumbnail(c_filename, thumbnail, subimage);
        });
    });
}

bool
imagecache_get_thumbnail_with_handle(ImageCache& imagecache, ImageHandle* file,
                                     Perthread* thread_info,
                                     ImageBuf& thumbnail, int subimage)
{
    return detail::guarded<bool>(thumbnail, "decode thumbnail", [&] {
        return detail::use_cache(imagecache, [&] {
            return imagecache.get_thumbnail(file, thread_info, thumbnail,
                                            subimage);
        });
    });
}

bool
imagecache_get_pixels(ImageCache& imagecache, rust::Str filename, int subimage,
                      int miplevel, int xbegin, int xend, int ybegin, int yend,
                      int zbegin, int zend, int chbegin, int chend,
                      TypeDesc format, const uint8_t* result, int64_t xstride,
                      int64_t ystride, int64_t zstride, int cache_chbegin,
                      int cache_chend)
{
    return detail::guarded<bool>(detail::no_channel, "read tiles", [&] {
        const OIIO::ustring c_filename = checked_name(filename);
        return detail::use_cache(imagecache, [&] {
            return imagecache.get_pixels(c_filename, subimage, miplevel, xbegin,
                                         xend, ybegin, yend, zbegin, zend,
                                         chbegin, chend, format, (void*)result,
                                         xstride, ystride, zstride,
                                         cache_chbegin, cache_chend);
        });
    });
}

bool
imagecache_get_pixels_span(ImageCache& imagecache, rust::Str filename,
                           int subimage, int miplevel, const ROI& roi,
                           TypeDesc format, rust::Slice<uint8_t> result)
{
    return detail::guarded<bool>(detail::no_channel, "read tiles", [&] {
        detail::PixelLayout layout;
        if (!roi_layout(roi, format, result.size(), layout))
            return false;
        const OIIO::ustring c_filename = checked_name(filename);
        return detail::use_cache(imagecache, [&] {
            return read_span(imagecache, c_filename, subimage, miplevel, roi,
                             format, layout, result);
        });
    });
}

bool
imagecache_get_pixels_span_with_error(
    ImageCache& imagecache, rust::Str filename, int subimage, int miplevel,
    const ROI& roi, TypeDesc format, rust::Slice<uint8_t> result,
    rust::String& error)
{
    return detail::guarded<bool>(error, "read tiles", [&] {
        detail::PixelLayout layout;
        if (!roi_layout(roi, format, result.size(), layout)) {
            error = rust::String::lossy(
                OIIO_BIND_INVALID
                "invalid pixel layout or destination buffer byte length");
            return false;
        }
        if (malformed_name(filename)) {
            error = rust::String::lossy(malformed_name_message);
            return false;
        }
        const OIIO::ustring c_filename(filename.data(), filename.size());
        const bool filled = detail::use_cache(imagecache, [&] {
            return read_span(imagecache, c_filename, subimage, miplevel, roi,
                             format, layout, result);
        });
        if (filled)
            return true;
        error = take_cache_error(imagecache);
        if (error.empty())
            error = rust::String::lossy(
                "the image cache could not describe the image it read");
        return false;
    });
}

int
imagecache_handle_is_deep(ImageCache& imagecache, ImageHandle* file,
                          Perthread* thread_info, int subimage)
{
    return detail::guarded<int>(detail::no_channel, "read header", -1, [&] {
        if (file == nullptr)
            return -1;
        return detail::use_open(imagecache, [&] {
            Perthread* const state = thread_info != nullptr
                                         ? imagecache.get_perthread_info(
                                             thread_info)
                                         : nullptr;
            ImageSpec spec;
            if (!imagecache.get_imagespec(file, state, spec, subimage)) {
                // Drain, so the failure is not left pending on the cache for an
                // unrelated call to pick up.
                (void)imagecache.geterror(true);
                return -1;
            }
            return spec.deep ? 1 : 0;
        });
    });
}

static bool
read_handle_span(ImageCache& imagecache, ImageHandle* file,
                 Perthread* thread_info, int subimage, int miplevel,
                 const ROI& roi, TypeDesc format, rust::Slice<uint8_t> result,
                 rust::String& error)
{
    // OpenImageIO's header is explicit that a caller-managed Perthread must be
    // passed back through get_perthread_info before each use, because that is
    // where the cache does its housekeeping: an invalidate sets a purge flag on
    // the record, and nothing acts on it until this call. Skipping it leaves
    // the two-tile microcache holding pre-invalidation tiles, which is stale
    // data, and becomes a heap over-read if the replacement file is tiled more
    // coarsely, since the old buffer gets indexed with the new dimensions.
    if (thread_info != nullptr)
        thread_info = imagecache.get_perthread_info(thread_info);

    // The by-name read validates against the spec before crossing over; the
    // handle read used to skip it entirely, so a channel range outside the
    // image reached ImageCacheTile::data, which returns NULL out of range and
    // is dereferenced without a check. Validate here rather than in Rust: the
    // handle is already resolved, so this costs no second name lookup.
    ImageSpec spec;
    if (!imagecache.get_imagespec(file, thread_info, spec, subimage)) {
        error = take_cache_error(imagecache);
        if (error.empty())
            error = rust::String::lossy(
                "the image cache could not describe the image");
        return false;
    }
    if (spec.deep) {
        error = rust::String::lossy(
            OIIO_BIND_UNSUPPORTED
            "the image cache cannot read flat pixels from a deep image");
        return false;
    }
    if (roi.chbegin < 0 || roi.chend > spec.nchannels) {
        error = rust::String::lossy(
            OIIO::Strutil::fmt::format(OIIO_BIND_INVALID
                                       "channel range {}..{} extends outside "
                                       "the image's {} channels",
                                       roi.chbegin, roi.chend, spec.nchannels));
        return false;
    }
    if (refuse_ripmap_level(imagecache, subimage, miplevel, error, file,
                            thread_info))
        return false;

    detail::PixelLayout layout;
    if (!roi_layout(roi, format, result.size(), layout)) {
        error = rust::String::lossy(
            OIIO_BIND_INVALID
            "invalid pixel layout or destination buffer byte length");
        return false;
    }

    const auto output = detail::writable_byte_span(result, layout);
    ImageSpec dims;
    if (imagecache.get_pixels(file, thread_info, subimage, miplevel, roi,
                              format, output)
        && imagecache.get_cache_dimensions(file, thread_info, dims, subimage,
                                           miplevel)) {
        // See zero_past_window.
        zero_past_window(dims, roi, layout, result);
        return true;
    }
    error = take_cache_error(imagecache);
    if (error.empty())
        error = rust::String::lossy(
            "the image cache could not describe the image it read");
    return false;
}

bool
imagecache_get_pixels_handle_span_with_error(
    ImageCache& imagecache, ImageHandle* file, Perthread* thread_info,
    int subimage, int miplevel, const ROI& roi, TypeDesc format,
    rust::Slice<uint8_t> result, rust::String& error)
{
    return detail::guarded<bool>(error, "read tiles", [&] {
        if (file == nullptr) {
            error = rust::String::lossy(OIIO_BIND_INVALID "null image handle");
            return false;
        }
        return detail::use_cache(imagecache, [&] {
            return read_handle_span(imagecache, file, thread_info, subimage,
                                    miplevel, roi, format, result, error);
        });
    });
}

bool
imagecache_get_pixels_with_handle(ImageCache& imagecache, ImageHandle* file,
                                  Perthread* thread_info, int subimage,
                                  int miplevel, int xbegin, int xend,
                                  int ybegin, int yend, int zbegin, int zend,
                                  int chbegin, int chend, TypeDesc format,
                                  const uint8_t* result, int64_t xstride,
                                  int64_t ystride, int64_t zstride,
                                  int cache_chbegin, int cache_chend)
{
    return detail::guarded<bool>(detail::no_channel, "read tiles", [&] {
        return detail::use_cache(imagecache, [&] {
            return imagecache.get_pixels(file, thread_info, subimage, miplevel,
                                         xbegin, xend, ybegin, yend, zbegin,
                                         zend, chbegin, chend, format,
                                         (void*)result, xstride, ystride,
                                         zstride, cache_chbegin, cache_chend);
        });
    });
}

bool
imagecache_get_pixels_all_channels(ImageCache& imagecache, rust::Str filename,
                                   int subimage, int miplevel, int xbegin,
                                   int xend, int ybegin, int yend, int zbegin,
                                   int zend, TypeDesc format,
                                   const uint8_t* result)
{
    return detail::guarded<bool>(detail::no_channel, "read tiles", [&] {
        const OIIO::ustring c_filename = checked_name(filename);
        return detail::use_cache(imagecache, [&] {
            return imagecache.get_pixels(c_filename, subimage, miplevel, xbegin,
                                         xend, ybegin, yend, zbegin, zend,
                                         format, (void*)result);
        });
    });
}

bool
imagecache_get_pixels_all_channels_with_handle(
    ImageCache& imagecache, ImageHandle* file, Perthread* thread_info,
    int subimage, int miplevel, int xbegin, int xend, int ybegin, int yend,
    int zbegin, int zend, TypeDesc format, const uint8_t* result)
{
    return detail::guarded<bool>(detail::no_channel, "read tiles", [&] {
        return detail::use_cache(imagecache, [&] {
            return imagecache.get_pixels(file, thread_info, subimage, miplevel,
                                         xbegin, xend, ybegin, yend, zbegin,
                                         zend, format, (void*)result);
        });
    });
}

void
imagecache_invalidate(ImageCache& imagecache, rust::Str filename, bool force)
{
    detail::guarded<void>(detail::no_channel, "invalidate image", [&] {
        detail::noting_failure(imagecache, [&] {
            const OIIO::ustring c_filename(filename.data(), filename.size());
            detail::use_cache(imagecache, [&] {
                imagecache.invalidate(c_filename, force);
            });
        });
    });
}

void
imagecache_invalidate_with_handle(ImageCache& imagecache, ImageHandle* file,
                                  bool force)
{
    detail::guarded<void>(detail::no_channel, "invalidate image", [&] {
        detail::use_cache(imagecache,
                          [&] { imagecache.invalidate(file, force); });
    });
}

void
imagecache_invalidate_all(ImageCache& imagecache, bool force)
{
    detail::guarded<void>(detail::no_channel, "invalidate image cache", [&] {
        detail::use_cache(imagecache,
                          [&] { imagecache.invalidate_all(force); });
    });
}

void
imagecache_close(ImageCache& imagecache, rust::Str filename)
{
    detail::guarded<void>(detail::no_channel, "close cached file", [&] {
        const OIIO::ustring c_filename(filename.data(), filename.size());
        detail::use_cache(imagecache, [&] { imagecache.close(c_filename); });
    });
}

void
imagecache_close_all(ImageCache& imagecache)
{
    detail::guarded<void>(detail::no_channel, "close cached files", [&] {
        detail::use_cache(imagecache, [&] { imagecache.close_all(); });
    });
}


Tile*
imagecache_get_tile(ImageCache& imagecache, rust::Str filename, int subimage,
                    int miplevel, int x, int y, int z, int chbegin, int chend)
{
    return detail::guarded<Tile*>(detail::no_channel, "read tile", [&] {
        return detail::noting_failure(imagecache, [&] {
            const OIIO::ustring c_filename = checked_name(filename);
            return detail::use_cache(imagecache, [&] {
                return imagecache.get_tile(c_filename, subimage, miplevel, x, y,
                                           z, chbegin, chend);
            });
        });
    });
}

Tile*
imagecache_get_tile_with_handle(ImageCache& imagecache, ImageHandle* file,
                                Perthread* thread_info, int subimage,
                                int miplevel, int x, int y, int z, int chbegin,
                                int chend)
{
    return detail::guarded<Tile*>(detail::no_channel, "read tile", [&] {
        return detail::use_cache(imagecache, [&] {
            return imagecache.get_tile(file, thread_info, subimage, miplevel, x,
                                       y, z, chbegin, chend);
        });
    });
}

// As imagecache_destroy_thread_info.
void
imagecache_release_tile(ImageCache& imagecache, Tile* tile)
{
    detail::guarded<void>(detail::no_channel, "release tile",
                          [&] { imagecache.release_tile(tile); });
}

TypeDesc
imagecache_tile_format(ImageCache& imagecache, const Tile* tile) noexcept
{
    return imagecache.tile_format(tile);
}

ROI
imagecache_tile_roi(ImageCache& imagecache, const Tile* tile) noexcept
{
    return imagecache.tile_roi(tile);
}

const uint8_t*
imagecache_tile_pixels(ImageCache& imagecache, Tile* tile,
                       TypeDesc& format) noexcept
{
    return (uint8_t*)(imagecache.tile_pixels(tile, format));
}

bool
imagecache_add_file(ImageCache& imagecache, rust::Str filename,
                    OIIO::ImageInput::Creator creator, const ImageSpec* config,
                    bool replace)
{
    return detail::guarded<bool>(detail::no_channel, "add image", [&] {
        const OIIO::ustring c_filename = checked_name(filename);
        return detail::use_cache(imagecache, [&] {
            return imagecache.add_file(c_filename, creator, config, replace);
        });
    });
}

bool
imagecache_add_tile_from_coordinates(ImageCache& imagecache, rust::Str filename,
                                     int subimage, int miplevel, int x, int y,
                                     int z, int chbegin, int chend,
                                     TypeDesc format, const uint8_t* buffer,
                                     int64_t xstride, int64_t ystride,
                                     int64_t zstride, bool copy)
{
    return detail::guarded<bool>(detail::no_channel, "add tile", [&] {
        const OIIO::ustring c_filename = checked_name(filename);
        return detail::use_cache(imagecache, [&] {
            return imagecache.add_tile(c_filename, subimage, miplevel, x, y, z,
                                       chbegin, chend, format, (void*)buffer,
                                       xstride, ystride, zstride, copy);
        });
    });
}

bool
imagecache_has_error(ImageCache& imagecache)
{
    return detail::guarded<bool>(detail::no_channel, "look for a cache error",
                                 true, [&] {
                                     return detail::has_cache_note(&imagecache)
                                            || imagecache.has_error();
                                 });
}

rust::String
imagecache_geterror(ImageCache& imagecache, bool clear)
{
    return detail::guarded_message("fetch cache error", [&] {
        return detail::with_cache_note(&imagecache, imagecache.geterror(clear),
                                       clear);
    });
}

rust::String
imagecache_getstats(ImageCache& imagecache, int level)
{
    return detail::guarded<rust::String>(
        detail::no_channel, "gather cache statistics", [&] {
            return detail::use_cache(imagecache, [&] {
                return rust::String::lossy(imagecache.getstats(level));
            });
        });
}

void
imagecache_reset_stats(ImageCache& imagecache)
{
    detail::guarded<void>(detail::no_channel, "reset cache statistics", [&] {
        detail::use_cache(imagecache, [&] { imagecache.reset_stats(); });
    });
}
}  // namespace oiio
