#include "ffi_deepdata.h"
#include "ffi_deep_guard.h"
#include "ffi_guard.h"
#include <OpenImageIO/span.h>

#include <algorithm>
#include <limits>
#include <type_traits>

namespace oiio {

// DeepData allocates its sample storage lazily: set_samples records the
// count, and the first write (or a capacity change) does the real
// m_data.resize with no try/catch of its own. Every shim below that can
// reach that resize is guarded for it.

namespace {
// DeepData::init sets the pixel count before it sizes the per-pixel vectors,
// and the accessors check an index against that count alone. A throw in
// between leaves an object they would read past the end of, so it is emptied:
// it then has no pixels, which is also how a caller can tell.
template<typename Init>
void
init_or_free(DeepData& deepdata, Init&& init)
{
    try {
        init();
    } catch (...) {
        deepdata.free();
        throw;
    }
}

// An object that was never initialised, or was freed, has no implementation
// object, and most of DeepData's methods go through that pointer unchecked.
bool
ready(const DeepData& deepdata) noexcept
{
    return deepdata.initialized();
}

constexpr const char* not_ready = OIIO_BIND_INVALID
    "the deep data was never initialised";

// The types DeepData can convert a value of. For any other, doubles included,
// set_deep_value drops the value and deep_value answers zero after a failed
// assertion, which ends the process in a debug build of OpenImageIO
// (deepdata.cpp:657-815 at v3.2.3.0). A type of no size would leave a sample
// without an address.
bool
deep_channel_type(const TypeDesc& type) noexcept
{
    if (type.aggregate != TypeDesc::SCALAR || type.arraylen != 0)
        return false;
    switch (type.basetype) {
    case TypeDesc::FLOAT:
    case TypeDesc::HALF:
    case TypeDesc::UINT:
    case TypeDesc::INT:
    case TypeDesc::UINT8:
    case TypeDesc::INT8:
    case TypeDesc::UINT16:
    case TypeDesc::INT16:
    case TypeDesc::UINT64:
    case TypeDesc::INT64: return true;
    default: return false;
    }
}

bool
deep_channel_types(OIIO::cspan<TypeDesc> types) noexcept
{
    return std::all_of(types.begin(), types.end(), deep_channel_type);
}

// DeepData::init trusts the counts it is given: it reads one name for every
// channel and takes the pixel count as an int. Empty when they are consistent.
std::string
unusable_layout(const ImageSpec& spec)
{
    if (spec.nchannels < 1)
        return "a deep image needs at least one channel";
    if (spec.channelnames.size() < size_t(spec.nchannels))
        return OIIO::Strutil::fmt::format("{} channels have {} names",
                                          spec.nchannels,
                                          spec.channelnames.size());
    if (spec.width < 0 || spec.height < 0 || spec.depth < 0
        || spec.image_pixels()
               > OIIO::imagesize_t(std::numeric_limits<int>::max()))
        return "the pixel count is negative or exceeds i32::MAX";
    const bool typed = spec.channelformats.size() == size_t(spec.nchannels)
                           ? deep_channel_types(spec.channelformats)
                           : deep_channel_type(spec.format);
    if (!typed)
        return "a deep channel holds an integer, a half or a float";
    return {};
}
}  // namespace

std::unique_ptr<DeepData>
deepdata_default()
{
    return detail::guarded<std::unique_ptr<DeepData>>(
        detail::no_channel, "create deep data",
        [&] { return std::make_unique<DeepData>(); });
}

std::unique_ptr<DeepData>
deepdata_new_from_spec(const ImageSpec& spec)
{
    return detail::guarded<std::unique_ptr<DeepData>>(
        detail::no_channel, "create deep data",
        [&]() -> std::unique_ptr<DeepData> {
            if (!unusable_layout(spec).empty())
                return {};
            return std::make_unique<DeepData>(spec);
        });
}

std::unique_ptr<DeepData>
deepdata_clone(const DeepData& src)
{
    return detail::guarded<std::unique_ptr<DeepData>>(
        detail::no_channel, "copy deep data",
        [&] { return std::make_unique<DeepData>(src); });
}

std::unique_ptr<DeepData>
deepdata_clone_with_channeltypes(const DeepData& src,
                                 rust::Slice<const TypeDesc> channeltypes)
{
    return detail::guarded<std::unique_ptr<DeepData>>(
        detail::no_channel, "copy deep data",
        [&]() -> std::unique_ptr<DeepData> {
            OIIO::cspan<TypeDesc> c_channeltypes(channeltypes.data(),
                                                 channeltypes.size());
            if (!deep_channel_types(c_channeltypes))
                return {};
            // The copy reads the source's storage, which samples that were
            // counted and never written do not have yet.
            std::string allocation;
            if (!deep_guard::materialise(&src, allocation))
                return {};
            return std::make_unique<DeepData>(src, c_channeltypes);
        });
}

void
deepdata_clear(DeepData& deepdata) noexcept
{
    deepdata.clear();
}

void
deepdata_free(DeepData& deepdata) noexcept
{
    deepdata.free();
}

void
deepdata_init(DeepData& deepdata, int64_t npix, int nchan,
              rust::Slice<const TypeDesc> channeltypes,
              rust::Slice<const rust::String> channelnames)
{
    detail::guarded<void>(detail::no_channel, "allocate deep image", [&] {
        OIIO::cspan<TypeDesc> c_channeltypes(channeltypes.data(),
                                             channeltypes.size());
        if (npix < 0 || nchan < 1 || channeltypes.empty()
            || channelnames.size() < size_t(nchan)
            || !deep_channel_types(c_channeltypes)) {
            deepdata.free();
            return;
        }
        std::vector<std::string> channelnames_vec;
        channelnames_vec.reserve(channelnames.size());

        for (auto& s : channelnames) {
            channelnames_vec.push_back(std::string(s));
        }

        OIIO::cspan<std::string> c_channelnames(channelnames_vec.data(),
                                                channelnames_vec.size());
        init_or_free(deepdata, [&] {
            deepdata.init(npix, nchan, c_channeltypes, c_channelnames);
        });
    });
}

bool
deepdata_init_from_spec(DeepData& deepdata, const ImageSpec& spec,
                        rust::String& error)
{
    // DeepData::init resizes three per-pixel vectors with no try/catch, so a
    // deep spec whose pixel count is within the i32 cap but still too large for
    // the machine throws bad_alloc straight out.
    return detail::guarded<bool>(error, "allocate deep image", [&] {
        const std::string unusable = unusable_layout(spec);
        if (!unusable.empty()) {
            deepdata.free();
            error = rust::String::lossy(OIIO_BIND_INVALID + unusable);
            return false;
        }
        init_or_free(deepdata, [&] { deepdata.init(spec); });
        return true;
    });
}

bool
deepdata_initialized(const DeepData& deepdata) noexcept
{
    return deepdata.initialized();
}

bool
deepdata_allocated(const DeepData& deepdata) noexcept
{
    return deepdata.allocated();
}

int64_t
deepdata_pixels(const DeepData& deepdata) noexcept
{
    return deepdata.pixels();
}

int
deepdata_channels(const DeepData& deepdata) noexcept
{
    return deepdata.channels();
}

int
deepdata_z_channel(const DeepData& deepdata) noexcept
{
    return ready(deepdata) ? deepdata.Z_channel() : -1;
}

int
deepdata_z_back_channel(const DeepData& deepdata) noexcept
{
    return ready(deepdata) ? deepdata.Zback_channel() : -1;
}

int
deepdata_a_channel(const DeepData& deepdata) noexcept
{
    return ready(deepdata) ? deepdata.A_channel() : -1;
}

int
deepdata_ar_channel(const DeepData& deepdata) noexcept
{
    return ready(deepdata) ? deepdata.AR_channel() : -1;
}

int
deepdata_ag_channel(const DeepData& deepdata) noexcept
{
    return ready(deepdata) ? deepdata.AG_channel() : -1;
}

int
deepdata_ab_channel(const DeepData& deepdata) noexcept
{
    return ready(deepdata) ? deepdata.AB_channel() : -1;
}

// channelname() returns a string_view over bytes copied verbatim from the
// file: OpenEXR checks channel names only for null-termination and length,
// never encoding. A borrowed rust::Str would validate UTF-8 in a throwing
// constructor, so one high byte in a channel name would lose the name, and
// rust::Str has no lossy form, so the name is returned owned and lossy like
// the error strings. (An earlier version borrowed, which also risked pointing
// into a destroyed temporary via the std::string constructor.)
rust::String
deepdata_channelname(const DeepData& deepdata, int c)
{
    return detail::guarded<rust::String>(
        detail::no_channel, "read channel name", [&] {
            const OIIO::string_view name = deepdata.channelname(c);
            return rust::String::lossy(name.data(), name.size());
        });
}

TypeDesc
deepdata_channeltype(const DeepData& deepdata, int c) noexcept
{
    return deepdata.channeltype(c);
}

size_t
deepdata_channelsize(const DeepData& deepdata, int c) noexcept
{
    return deepdata.channelsize(c);
}

size_t
deepdata_samplesize(const DeepData& deepdata) noexcept
{
    return ready(deepdata) ? deepdata.samplesize() : 0;
}

bool
deepdata_same_channeltypes(const DeepData& deepdata,
                           const DeepData& other) noexcept
{
    if (!ready(deepdata) || !ready(other))
        return deepdata.channels() == other.channels();
    return deepdata.same_channeltypes(other);
}

int
deepdata_samples(const DeepData& deepdata, int64_t pixel) noexcept
{
    return deepdata.samples(pixel);
}

bool
deepdata_set_samples(DeepData& deepdata, int64_t pixel, int samps,
                     rust::String& error)
{
    return detail::guarded<bool>(error, "set deep samples", [&] {
        // A negative count is stored as a huge unsigned one.
        if (samps < 0) {
            error = OIIO_BIND_INVALID "a sample count cannot be negative";
            return false;
        }
        // On an already-allocated DeepData this becomes an insert, whose
        // capacity growth resizes the sample storage.
        deepdata.set_samples(pixel, samps);
        return true;
    });
}

bool
deepdata_set_all_samples(DeepData& deepdata,
                         rust::Slice<const unsigned int> samples,
                         rust::String& error)
{
    return detail::guarded<bool>(error, "set deep samples", [&] {
        if (!ready(deepdata)) {
            error = not_ready;
            return false;
        }
        if (int64_t(samples.size()) != deepdata.pixels()) {
            error = rust::String::lossy(
                OIIO::Strutil::fmt::format(OIIO_BIND_INVALID
                                           "{} sample counts for {} pixels",
                                           samples.size(), deepdata.pixels()));
            return false;
        }
        if (std::any_of(samples.begin(), samples.end(), [](unsigned int n) {
                return n > unsigned(std::numeric_limits<int>::max());
            })) {
            error = OIIO_BIND_INVALID "a sample count exceeds i32::MAX";
            return false;
        }
        deepdata.set_all_samples(
            OIIO::cspan<unsigned int>(samples.data(), samples.size()));
        return true;
    });
}

bool
deepdata_set_capacity(DeepData& deepdata, int64_t pixel, int samps,
                      rust::String& error)
{
    return detail::guarded<bool>(error, "reserve deep samples", [&] {
        // Before the storage exists the capacity is stored as given, and one
        // below the sample count would leave samples outside the storage.
        deepdata.set_capacity(pixel, std::max(samps, deepdata.samples(pixel)));
        return true;
    });
}

int
deepdata_capacity(const DeepData& deepdata, int64_t pixel) noexcept
{
    return deepdata.capacity(pixel);
}

bool
deepdata_insert_samples(DeepData& deepdata, int64_t pixel, int samplepos, int n,
                        rust::String& error)
{
    // Unlike samples()/capacity()/data_ptr()/deep_value(), which range-check
    // the pixel index and return 0/NULL, insert_samples and erase_samples index
    // m_nsamples[pixel] and m_capacity[pixel] with no check of their own, so an
    // out-of-range pixel is a heap read and write past those vectors. Bound it
    // here, which keeps these two callable safely like their guarded siblings.
    return detail::guarded<bool>(error, "insert deep samples", [&] {
        if (pixel < 0 || pixel >= deepdata.pixels())
            return true;
        const std::string refused
            = deep_guard::unusable_insert(deepdata.samples(pixel), samplepos,
                                          n);
        if (!refused.empty()) {
            error = rust::String::lossy(OIIO_BIND_INVALID + refused);
            return false;
        }
        // Growth can reach set_capacity's storage resize.
        deepdata.insert_samples(pixel, samplepos, n);
        return true;
    });
}

void
deepdata_erase_samples(DeepData& deepdata, int64_t pixel, int samplepos,
                       int n) noexcept
{
    if (pixel < 0 || pixel >= deepdata.pixels())
        return;
    // OpenImageIO bounds the count by the samples of the pixel and not by the
    // ones that follow the position, so it would move data from past the pixel.
    n = deep_guard::erasable(deepdata.samples(pixel), samplepos, n);
    if (n > 0)
        deepdata.erase_samples(pixel, samplepos, n);
}

float
deepdata_deep_value(const DeepData& deepdata, int64_t pixel, int channel,
                    int sample) noexcept
{
    return deepdata.deep_value(pixel, channel, sample);
}

uint32_t
deepdata_deep_value_uint(const DeepData& deepdata, int64_t pixel, int channel,
                         int sample) noexcept
{
    return deepdata.deep_value_uint(pixel, channel, sample);
}

bool
deepdata_set_deep_value(DeepData& deepdata, int64_t pixel, int channel,
                        int sample, float value, rust::String& error)
{
    return detail::guarded<bool>(error, "store deep sample", [&] {
        if (!ready(deepdata))
            return true;
        // The first write is what performs the deferred sample allocation.
        deepdata.set_deep_value(pixel, channel, sample, value);
        return true;
    });
}

bool
deepdata_set_deep_value_uint(DeepData& deepdata, int64_t pixel, int channel,
                             int sample, uint32_t value, rust::String& error)
{
    return detail::guarded<bool>(error, "store deep sample", [&] {
        if (!ready(deepdata))
            return true;
        deepdata.set_deep_value(pixel, channel, sample, value);
        return true;
    });
}

uint8_t*
deepdata_mut_data_ptr(DeepData& deepdata, int64_t pixel, int channel,
                      int sample)
{
    // The mutable data_ptr performs the deferred sample allocation, so it can
    // throw bad_alloc; null already means "nothing at this address", and a
    // failed allocation is exactly that.
    return detail::guarded<uint8_t*>(
        detail::no_channel, "allocate deep samples", [&]() -> uint8_t* {
            if (!ready(deepdata))
                return nullptr;
            return (uint8_t*)deepdata.data_ptr(pixel, channel, sample);
        });
}

const uint8_t*
deepdata_data_ptr(const DeepData& deepdata, int64_t pixel, int channel,
                  int sample) noexcept
{
    return (uint8_t*)deepdata.data_ptr(pixel, channel, sample);
}

rust::Slice<const TypeDesc>
deepdata_all_channeltypes(const DeepData& deepdata) noexcept
{
    if (!ready(deepdata))
        return {};
    OIIO::cspan<TypeDesc> c_all_channeltypes = deepdata.all_channeltypes();
    return rust::Slice<const TypeDesc>(c_all_channeltypes.data(),
                                       c_all_channeltypes.size());
}

rust::Slice<const unsigned int>
deepdata_all_samples(const DeepData& deepdata) noexcept
{
    if (!ready(deepdata))
        return {};
    OIIO::cspan<unsigned int> c_all_samples = deepdata.all_samples();
    return rust::Slice<const unsigned int>(c_all_samples.data(),
                                           c_all_samples.size());
}

rust ::Slice<const char>
deepdata_all_data(const DeepData& deepdata)
{
    // all_data also performs the deferred allocation despite being const;
    // an empty slice is the honest answer when it cannot be made.
    return detail::guarded<rust::Slice<const char>>(
        detail::no_channel, "allocate deep samples",
        [&]() -> rust::Slice<const char> {
            if (!ready(deepdata))
                return {};
            OIIO::cspan<char> c_all_data = deepdata.all_data();
            return rust::Slice<const char>(c_all_data.data(),
                                           c_all_data.size());
        });
}

size_t
deepdata_get_pointers(const DeepData& deepdata, rust::Slice<uint8_t*> pointers)
{
    // DeepData::get_pointers resizes the vector it is given to
    // pixels() * channels() and fills it, so the vector is an out parameter
    // rather than an in-out one. Copying the caller's slice in was pointless
    // and, worse, nothing was ever copied back: the function looked like an
    // out-parameter fill and was a guaranteed no-op.
    //
    // It also performs the deferred sample allocation, so it can throw; zero
    // pointers is the honest answer then, and distinguishable, since a deep
    // image with pixels always produces at least one entry.
    return detail::guarded<size_t>(
        detail::no_channel, "allocate deep samples", [&]() -> size_t {
            if (!ready(deepdata))
                return 0;
            std::vector<void*> c_pointers;
            deepdata.get_pointers(c_pointers);

            const size_t available = c_pointers.size();
            const size_t copied    = std::min(available, pointers.size());
            for (size_t i = 0; i < copied; ++i)
                pointers[i] = static_cast<uint8_t*>(c_pointers[i]);
            // The number OpenImageIO produced, so a caller given a short slice
            // can tell it was truncated rather than assume it saw everything.
            return available;
        });
}

bool
deepdata_copy_deep_sample(DeepData& deepdata, int64_t pixel, int sample,
                          const DeepData& src, int64_t srcpixel, int srcsample)
{
    // Copying grows the destination pixel, which can reach the storage
    // resize; false already means the copy did not happen.
    return detail::guarded<bool>(detail::no_channel, "copy deep sample", [&] {
        return deepdata.copy_deep_sample(pixel, sample, src, srcpixel,
                                         srcsample);
    });
}

bool
deepdata_copy_deep_pixel(DeepData& deepdata, int64_t pixel, const DeepData& src,
                         int64_t srcpixel)
{
    // Sizes the destination pixel with set_samples, which can reach the
    // storage resize; false already means the copy did not happen.
    return detail::guarded<bool>(detail::no_channel, "copy deep pixel", [&] {
        // Pixels of one layout are copied from storage to storage, and samples
        // that were counted and never written have none.
        std::string allocation;
        if (!deep_guard::materialise(&src, allocation))
            return false;
        return deepdata.copy_deep_pixel(pixel, src, srcpixel);
    });
}

bool
deepdata_split(DeepData& deepdata, int64_t pixel, float depth)
{
    // Splitting inserts samples, which can grow the pixel's capacity and
    // throw. The false answered then reads as "nothing was split", although
    // earlier samples of the pixel may have been.
    return detail::guarded<bool>(detail::no_channel, "split deep samples", [&] {
        return ready(deepdata) && deepdata.split(pixel, depth);
    });
}

void
deepdata_sort(DeepData& deepdata, int64_t pixel)
{
    // Only the deferred sample allocation can throw here. Samples that were
    // never allocated are all zero, so the pixel is in order as it is.
    detail::guarded<void>(detail::no_channel, "sort deep samples", [&] {
        if (ready(deepdata))
            deepdata.sort(pixel);
    });
}

void
deepdata_merge_overlaps(DeepData& deepdata, int64_t pixel)
{
    detail::guarded<void>(detail::no_channel, "merge deep samples", [&] {
        if (ready(deepdata))
            deepdata.merge_overlaps(pixel);
    });
}

namespace {

// The 3.2 series returns whether the merge happened, from an int64_t overload
// (deepdata.h:193-194 at v3.2.3.0); 3.1 has only a void overload taking the
// source pixel as an int. A template keeps the branch for the other series
// from being compiled.
template<typename Deep>
bool
merge_reporting(Deep& deepdata, int64_t pixel, const Deep& src, int srcpixel)
{
    using Result = decltype(deepdata.merge_deep_pixels(pixel, src,
                                                       int64_t(srcpixel)));
    if constexpr (std::is_same_v<Result, bool>) {
        return deepdata.merge_deep_pixels(pixel, src, int64_t(srcpixel));
    } else {
        deepdata.merge_deep_pixels(pixel, src, srcpixel);
        return true;
    }
}

}  // namespace

bool
deepdata_merge_deep_pixels(DeepData& deepdata, int64_t pixel,
                           const DeepData& src, int srcpixel,
                           rust::String& error)
{
    // A source whose samples were counted but never written has no storage
    // yet. Merging into an empty pixel then memcpys from NULL, and merging
    // into a non-empty one grows the pixel and then fails to fill the room it
    // made, leaving zeros or the values of samples the pixel had erased. 3.2
    // reports that failure and 3.1 ignores it; neither undoes the growth. See
    // deep_guard::materialise.
    return detail::guarded<bool>(error, "merge deep pixels", [&] {
        if (!ready(deepdata)) {
            error = not_ready;
            return false;
        }
        std::string allocation;
        if (!deep_guard::materialise(&src, allocation)) {
            error = rust::String::lossy(
                (OIIO_BIND_NO_MEMORY
                 "the source's deep samples could not be allocated: "
                 + allocation)
                    .c_str());
            return false;
        }
        // Merging grows the destination pixel, which can reach the storage
        // resize.
        if (!merge_reporting(deepdata, pixel, src, srcpixel)) {
            error = rust::String::lossy(
                "OpenImageIO could not copy the source's samples into the "
                "pixel");
            return false;
        }
        return true;
    });
}

float
deepdata_opaque_z(const DeepData& deepdata, int64_t pixel) noexcept
{
    if (!ready(deepdata))
        return std::numeric_limits<float>::max();
    return deepdata.opaque_z(pixel);
}

void
deepdata_occlusion_cull(DeepData& deepdata, int64_t pixel)
{
    detail::guarded<void>(detail::no_channel, "cull deep samples", [&] {
        if (ready(deepdata))
            deepdata.occlusion_cull(pixel);
    });
}

// The order and alpha checks build per-pixel tables, which can throw. An order
// check that cannot run answers that the order matters, so the caller refuses
// rather than answers from an unsorted pixel.
bool
deepdata_opaque_z_depends_on_order(const DeepData& deepdata, int64_t pixel)
{
    return detail::guarded<bool>(
        detail::no_channel, "check the sample order", true, [&] {
            return ready(deepdata)
                   && deep_guard::opaque_z_depends_on_order(deepdata, pixel);
        });
}

bool
deepdata_occlusion_cull_depends_on_order(const DeepData& deepdata,
                                         int64_t pixel)
{
    return detail::guarded<bool>(
        detail::no_channel, "check the sample order", true, [&] {
            return ready(deepdata)
                   && deep_guard::occlusion_cull_depends_on_order(deepdata,
                                                                  deepdata,
                                                                  pixel);
        });
}

rust::String
deepdata_merge_layer_alpha_conflict(const DeepData& deepdata, int64_t pixel,
                                    const DeepData& src, int64_t srcpixel)
{
    return detail::guarded_message(
        "the layer alphas could not be checked", [&] {
            if (!ready(deepdata) || !ready(src))
                return rust::String();
            const std::string conflict = deep_guard::merge_layer_alpha_conflict(
                deepdata, deep_guard::mispaired_alphas(deepdata), deepdata,
                pixel, src, srcpixel);
            return rust::String::lossy(conflict.c_str());
        });
}

rust::String
deepdata_layer_alpha_conflict(const DeepData& layout, const DeepData& values,
                              int64_t pixel, int touched, float depth)
{
    return detail::guarded_message(
        "the layer alphas could not be checked", [&] {
            if (!ready(layout) || !ready(values))
                return rust::String();
            const std::string conflict = deep_guard::layer_alpha_conflict(
                layout, deep_guard::mispaired_alphas(layout), values, pixel,
                static_cast<deep_guard::Touched>(touched), depth);
            return rust::String::lossy(conflict.c_str());
        });
}
}  // namespace oiio
