#pragma once

#include "ffi_failure.h"

#include <OpenImageIO/imagebuf.h>
#include <OpenImageIO/imagecache.h>
#include <OpenImageIO/imageio.h>
#include <OpenImageIO/texture.h>
#include <OpenImageIO/typedesc.h>
#include <cstdint>
#include <exception>
#include <memory>
#include <rust/cxx.h>
#include <string>
#include <utility>

namespace oiio {
using ImageBuf    = OIIO::ImageBuf;
using ImageCache  = OIIO::ImageCache;
using ImageHandle = OIIO::ImageCache::ImageHandle;
using ImageSpec   = OIIO::ImageSpec;
using Perthread   = OIIO::ImageCache::Perthread;
using ROI         = OIIO::ROI;
using TextureOpt  = OIIO::TextureOpt;
using Tile        = OIIO::ImageCache::Tile;
using TypeDesc    = OIIO::TypeDesc;

// What an exception leaves behind in an image cache.
//
// A tile whose read threw stays in the cache without its pixels, and
// OpenImageIO hands it out again: the next read of it dereferences null,
// returns uninitialised memory or waits for a flag that nobody sets (see
// ffi_guard.h). A throw from an insertion can also leave a bin of the file or
// tile table locked. Nothing in the API tells which file or bin it was, a UDIM
// set or a duplicate reaches one file under several names, and
// `invalidate_all` takes the same locks. So the first exception out of a call
// that may read tiles ends the use of the whole cache: every later call that
// could reach a file or a tile is refused, on every thread. A texture system
// reads through a cache of its own and follows the same rule. Memory need not
// be low for it: a malformed file can declare an image of any size.
//
// A call that only opens files leaves nothing behind on 3.2.3 and later, and
// does not end the use of the cache there; see use_open.
//
// A thread that was already waiting for that tile is out of reach, and goes on
// waiting.
//
// OpenImageIO has one shared cache per process and no way to replace it, so
// once that one is refused it stays refused.
//
// The generated code reaches this header by another path, which `#pragma once`
// takes for another file.
#ifndef OIIO_BIND_FAILED_CACHES
#    define OIIO_BIND_FAILED_CACHES
namespace detail {

// Keeps the mark of one cache for as long as something here holds the cache.
// Records are linked to each other, so marking one does not allocate. A cache
// without a record, which is the shared one or one taken from an ImageBuf,
// uses a mark common to all of those, and that one is never lifted.
class CacheRecord {
public:
    CacheRecord(std::shared_ptr<const void> owner,
                const ImageCache* cache) noexcept;
    ~CacheRecord();
    CacheRecord(const CacheRecord&)            = delete;
    CacheRecord& operator=(const CacheRecord&) = delete;

    // Where the mark of `cache` is. The caller holds the lock of the records.
    static bool* failed_flag(const ImageCache* cache) noexcept;

private:
    std::shared_ptr<const void> m_owner;
    const ImageCache* m_cache;
    CacheRecord* m_previous = nullptr;
    CacheRecord* m_next     = nullptr;
    bool m_failed           = false;
};

// The same object as `owner`, with a record for `cache`, the cache it reads
// through, that lives as long as the pointer returned.
template<typename Owner>
std::shared_ptr<Owner>
track_cache(std::shared_ptr<Owner> owner, const ImageCache* cache)
{
    Owner* const object = owner.get();
    return std::shared_ptr<Owner>(
        std::make_shared<CacheRecord>(std::move(owner), cache), object);
}

bool
any_cache_failed() noexcept;

bool
cache_failed(const ImageCache* cache) noexcept;

void
mark_cache_failed(const ImageCache* cache) noexcept;

// Moves on whenever cache_failed may answer differently for some address: on a
// new mark, and on a record coming or going.
std::uint64_t
cache_epoch() noexcept;

// The last answer the calling thread had, so that lookups in a healthy cache do
// not take the lock of the records for as long as another one is marked.
struct RefusalMemo {
    const void* system;
    std::uint64_t epoch;
    bool failed;
};

RefusalMemo&
refusal_memo() noexcept;

// OpenImageIO has no way to add an error to a cache or a texture system, and
// most of their shims return a value that is also a normal answer. The reason
// for the exception that stopped the calling thread's last call is kept here
// instead, and the `_geterror` shims add it to what OpenImageIO recorded.
void
clear_cache_note() noexcept;

void
note_cache_failure(const ImageCache* cache, const char* reason) noexcept;

bool
has_cache_note(const ImageCache* cache) noexcept;

rust::String
with_cache_note(const ImageCache* cache, std::string recorded, bool clear);

inline const ImageCache*
cache_of(const ImageCache& imagecache) noexcept
{
    return &imagecache;
}

inline const ImageCache*
cache_of(const OIIO::TextureSystem& texturesystem) noexcept
{
    return texturesystem.imagecache().get();
}

class CacheFailed : public std::exception {
public:
    const char* what() const noexcept override
    {
        return OIIO_BIND_REFUSED
            "an exception stopped an earlier call and left the image cache "
            "unusable; create a new private one";
    }
};

// Whether the cache behind `system` is refused.
template<typename System>
bool
cache_refused(const System& system) noexcept
{
    if (!any_cache_failed())
        return false;
    // Read before the answer it goes with.
    const std::uint64_t epoch = cache_epoch();
    RefusalMemo& memo         = refusal_memo();
    if (memo.system != &system || memo.epoch != epoch)
        memo = { &system, epoch, cache_failed(cache_of(system)) };
    return memo.failed;
}

// Run `body` inside a shim's guard and keep the reason if it throws, for the
// `_geterror` shim to give. This is for what a shim does before it reaches the
// cache, where a throw does the cache no harm.
template<typename System, typename Body>
auto
noting_failure(const System& system, Body&& body) -> decltype(body())
{
    clear_cache_note();
    try {
        return body();
    } catch (const std::exception& exception) {
        note_cache_failure(cache_of(system), exception.what());
        throw;
    } catch (...) {
        note_cache_failure(cache_of(system),
                           "OpenImageIO raised an unrecognised exception");
        throw;
    }
}

// Run `body`, which uses the cache behind `system`, inside a shim's guard.
// Throws when that cache is refused, and marks it when `body` throws.
template<typename System, typename Body>
auto
use_cache(const System& system, Body&& body) -> decltype(body())
{
    return noting_failure(system, [&]() -> decltype(body()) {
        if (cache_refused(system))
            throw CacheFailed();
        try {
            return body();
        } catch (...) {
            mark_cache_failed(cache_of(system));
            throw;
        }
    });
}

// Whether an exception while the cache looks a file up or opens it leaves the
// cache as it was. ImageCacheImpl::find_file releases its lock and
// ImageCacheFile::open starts over the next time, both since 3.2.3.0
// (imagecache.cpp:1577-1593 and :732-1028 at that tag).
bool
file_opens_unwind() noexcept;

// The same for a `body` that finds and opens files and never reads a tile. A
// file that makes OpenImageIO throw while it is opened, as a malformed one can,
// then costs that call alone.
template<typename System, typename Body>
auto
use_open(const System& system, Body&& body) -> decltype(body())
{
    if (!file_opens_unwind())
        return use_cache(system, std::forward<Body>(body));
    return noting_failure(system, [&]() -> decltype(body()) {
        if (cache_refused(system))
            throw CacheFailed();
        return body();
    });
}

}  // namespace detail
#endif

// With `shared`, the one cache of the process, which cannot be replaced: after
// an exception has left it unusable, every later call on it is refused until the
// process ends, whichever pointer it came through. A private one can be dropped
// and another created.
std::shared_ptr<ImageCache>
imagecache_create(bool shared);

// Does nothing to a cache that an exception left unusable, `teardown` or not.
void
imagecache_destroy(std::shared_ptr<ImageCache> imagecache, bool teardown);

bool
imagecache_attribute(ImageCache& imagecache, rust::Str name, TypeDesc type,
                     const uint8_t* val);

bool
imagecache_attribute_int(ImageCache& imagecache, rust::Str name, int val);

bool
imagecache_attribute_int_with_error(ImageCache& imagecache, rust::Str name,
                                    int val, rust::String& error);

bool
imagecache_attribute_float(ImageCache& imagecache, rust::Str name, float val);

bool
imagecache_attribute_float_with_error(ImageCache& imagecache, rust::Str name,
                                      float val, rust::String& error);

bool
imagecache_attribute_double(ImageCache& imagecache, rust::Str name, double val);

bool
imagecache_attribute_str(ImageCache& imagecache, rust::Str name, rust::Str val);

bool
imagecache_getattribute(ImageCache& imagecache, rust::Str name, TypeDesc type,
                        const uint8_t* val);

bool
imagecache_getattribute_int(ImageCache& imagecache, rust::Str name, int& val);

bool
imagecache_getattribute_float(ImageCache& imagecache, rust::Str name,
                              float& val);

bool
imagecache_getattribute_double(ImageCache& imagecache, rust::Str name,
                               double& val);

bool
imagecache_getattribute_string(ImageCache& imagecache, rust::Str name,
                               std::string& val);

TypeDesc
imagecache_getattributetype(ImageCache& imagecache, rust::Str name);

Perthread*
imagecache_get_perthread_info(ImageCache& imagecache, Perthread* thread_info);

Perthread*
imagecache_create_thread_info(ImageCache& imagecache);

void
imagecache_destroy_thread_info(ImageCache& imagecache, Perthread* thread_info);

ImageHandle*
imagecache_get_image_handle(ImageCache& imagecache, rust::Str filename,
                            Perthread* thread_info, const TextureOpt* options);

bool
imagecache_good(ImageCache& imagecache, ImageHandle* file) noexcept;

rust::String
imagecache_filename_from_handle(ImageCache& imagecache, ImageHandle* handle);

bool
imagecache_get_image_info(ImageCache& imagecache, rust::Str filename,
                          int subimage, int miplevel, rust::Str dataname,
                          TypeDesc datatype, uint8_t* data);

bool
imagecache_get_image_info_with_handle(ImageCache& imagecache, ImageHandle* file,
                                      Perthread* thread_info, int subimage,
                                      int miplevel, rust::Str dataname,
                                      TypeDesc datatype, uint8_t* data);

bool
imagecache_get_imagespec(ImageCache& imagecache, rust::Str filename,
                         ImageSpec& spec, int subimage, int miplevel,
                         bool native);

std::unique_ptr<ImageSpec>
imagecache_get_imagespec_copy(ImageCache& imagecache, rust::Str filename,
                              int subimage);

std::unique_ptr<ImageSpec>
imagecache_get_imagespec_copy_with_error(ImageCache& imagecache,
                                         rust::Str filename, int subimage,
                                         rust::String& error);

std::unique_ptr<ImageSpec>
imagecache_get_cache_dimensions_copy(ImageCache& imagecache,
                                     rust::Str filename, int subimage,
                                     int miplevel);

std::unique_ptr<ImageSpec>
imagecache_get_image_spec_at_copy_with_error(ImageCache& imagecache,
                                             rust::Str filename, int subimage,
                                             int miplevel,
                                             rust::String& error);

bool
imagecache_get_imagespec_with_handle(ImageCache& imagecache, ImageHandle* file,
                                     Perthread* thread_info, ImageSpec& spec,
                                     int subimage, int miplevel, bool native);

const ImageSpec*
imagecache_imagespec(ImageCache& imagecache, rust::Str filename, int subimage,
                     int miplevel, bool native);

const ImageSpec*
imagecache_imagespec_with_handle(ImageCache& imagecache, ImageHandle* file,
                                 Perthread* thread_info, int subimage,
                                 int miplevel, bool native);

bool
imagecache_get_thumbnail(ImageCache& imagecache, rust::Str filename,
                         ImageBuf& thumbnail, int subimage);

bool
imagecache_get_thumbnail_with_handle(ImageCache& imagecache, ImageHandle* file,
                                     Perthread* thread_info,
                                     ImageBuf& thumbnail, int subimage);

bool
imagecache_get_pixels(ImageCache& imagecache, rust::Str filename, int subimage,
                      int miplevel, int xbegin, int xend, int ybegin, int yend,
                      int zbegin, int zend, int chbegin, int chend,
                      TypeDesc format, const uint8_t* result, int64_t xstride,
                      int64_t ystride, int64_t zstride, int cache_chbegin,
                      int cache_chend);

bool
imagecache_get_pixels_span(ImageCache& imagecache, rust::Str filename,
                           int subimage, int miplevel, const ROI& roi,
                           TypeDesc format, rust::Slice<uint8_t> result);

bool
imagecache_get_pixels_span_with_error(
    ImageCache& imagecache, rust::Str filename, int subimage, int miplevel,
    const ROI& roi, TypeDesc format, rust::Slice<uint8_t> result,
    rust::String& error);

// The same bounded read, addressed by a resolved handle instead of a file
// name, so repeated reads skip the name lookup.
int
imagecache_handle_is_deep(ImageCache& imagecache, ImageHandle* file,
                          Perthread* thread_info, int subimage);

bool
imagecache_get_pixels_handle_span_with_error(
    ImageCache& imagecache, ImageHandle* file, Perthread* thread_info,
    int subimage, int miplevel, const ROI& roi, TypeDesc format,
    rust::Slice<uint8_t> result, rust::String& error);

bool
imagecache_get_pixels_with_handle(ImageCache& imagecache, ImageHandle* file,
                                  Perthread* thread_info, int subimage,
                                  int miplevel, int xbegin, int xend,
                                  int ybegin, int yend, int zbegin, int zend,
                                  int chbegin, int chend, TypeDesc format,
                                  const uint8_t* result, int64_t xstride,
                                  int64_t ystride, int64_t zstride,
                                  int cache_chbegin, int cache_chend);

bool
imagecache_get_pixels_all_channels(ImageCache& imagecache, rust::Str filename,
                                   int subimage, int miplevel, int xbegin,
                                   int xend, int ybegin, int yend, int zbegin,
                                   int zend, TypeDesc format,
                                   const uint8_t* result);

bool
imagecache_get_pixels_all_channels_with_handle(
    ImageCache& imagecache, ImageHandle* file, Perthread* thread_info,
    int subimage, int miplevel, int xbegin, int xend, int ybegin, int yend,
    int zbegin, int zend, TypeDesc format, const uint8_t* result);

void
imagecache_invalidate(ImageCache& imagecache, rust::Str filename, bool force);

void
imagecache_invalidate_with_handle(ImageCache& imagecache, ImageHandle* file,
                                  bool force);

void
imagecache_invalidate_all(ImageCache& imagecache, bool force);

void
imagecache_close(ImageCache& imagecache, rust::Str filename);

void
imagecache_close_all(ImageCache& imagecache);


Tile*
imagecache_get_tile(ImageCache& imagecache, rust::Str filename, int subimage,
                    int miplevel, int x, int y, int z, int chbegin, int chend);

Tile*
imagecache_get_tile_with_handle(ImageCache& imagecache, ImageHandle* file,
                                Perthread* thread_info, int subimage,
                                int miplevel, int x, int y, int z, int chbegin,
                                int chend);

void
imagecache_release_tile(ImageCache& imagecache, Tile* tile);

TypeDesc
imagecache_tile_format(ImageCache& imagecache, const Tile* tile) noexcept;

ROI
imagecache_tile_roi(ImageCache& imagecache, const Tile* tile) noexcept;

const uint8_t*
imagecache_tile_pixels(ImageCache& imagecache, Tile* tile,
                       TypeDesc& format) noexcept;

bool
imagecache_add_file(ImageCache& imagecache, rust::Str filename,
                    OIIO::ImageInput::Creator creator, const ImageSpec* config,
                    bool replace);

bool
imagecache_add_tile_from_coordinates(ImageCache& imagecache, rust::Str filename,
                                     int subimage, int miplevel, int x, int y,
                                     int z, int chbegin, int chend,
                                     TypeDesc format, const uint8_t* buffer,
                                     int64_t xstride, int64_t ystride,
                                     int64_t zstride, bool copy);

bool
imagecache_has_error(ImageCache& imagecache);

rust::String
imagecache_geterror(ImageCache& imagecache, bool clear);

rust::String
imagecache_getstats(ImageCache& imagecache, int level);

void
imagecache_reset_stats(ImageCache& imagecache);
}  // namespace oiio
