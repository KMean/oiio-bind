#include "ffi_imageio.h"
#include "ffi_guard.h"
#include "ffi_jpeg2000_guard.h"
#include "ffi_null_query_guard.h"
#include "ffi_pixel.h"
#include "ffi_pixel_read_guard.h"
#include "ffi_plugin_catalog.h"
#include "ffi_ripmap_guard.h"
#include "ffi_version.h"
#include "oiio-sys/src/imageio.rs.h"
#include <OpenImageIO/imageio.h>
#include <OpenImageIO/string_view.h>
#include <algorithm>
#include <cstddef>
#include <cstring>
#include <limits>
#include <memory>
#include <new>
#include <stdexcept>
#include <stdio.h>
#include <string>
#include <utility>
#include <vector>

namespace oiio {
#pragma region ROI
ROI
roi_default() noexcept
{
    return ROI();
}

ROI
roi_new(int xbegin, int xend, int ybegin, int yend, int zbegin, int zend,
        int chbegin, int chend) noexcept
{
    return OIIO::ROI(xbegin, xend, ybegin, yend, zbegin, zend, chbegin, chend);
}

ROI
roi_new_all() noexcept
{
    return OIIO::ROI::All();
}

bool
roi_defined(const ROI& roi) noexcept
{
    return roi.defined();
}

int
roi_width(const ROI& roi) noexcept
{
    return roi.width();
}

int
roi_height(const ROI& roi) noexcept
{
    return roi.height();
}

int
roi_depth(const ROI& roi) noexcept
{
    return roi.depth();
}

int
roi_nchannels(const ROI& roi) noexcept
{
    return roi.nchannels();
}

uint64_t
roi_npixels(const ROI& roi) noexcept
{
    return roi.npixels();
}

bool
roi_eq_roi(const ROI& roi, const ROI& other) noexcept
{
    return roi == other;
}

bool
roi_ne_roi(const ROI& roi, const ROI& other) noexcept
{
    return roi != other;
}

bool
roi_contains(const ROI& roi, int x, int y, int z, int ch) noexcept
{
    return roi.contains(x, y, z, ch);
}

bool
roi_contains_roi(const ROI& roi, const ROI& other) noexcept
{
    return roi.contains(other);
}

ROI
roi_union(const ROI& roi, const ROI& other) noexcept
{
    return OIIO::roi_union(roi, other);
}

ROI
roi_intersection(const ROI& roi, const ROI& other) noexcept
{
    return OIIO::roi_intersection(roi, other);
}
#pragma endregion

#pragma region ImageSpec
std::unique_ptr<ImageSpec>
imagespec_from_resolution(int xres, int yres, int nchans)
{
    return detail::guarded<std::unique_ptr<ImageSpec>>(
        detail::no_channel, "create image description",
        [&] { return std::make_unique<ImageSpec>(xres, yres, nchans); });
}

int
imagespec_x(const ImageSpec& spec) noexcept
{
    return spec.x;
}

int
imagespec_y(const ImageSpec& spec) noexcept
{
    return spec.y;
}

int
imagespec_z(const ImageSpec& spec) noexcept
{
    return spec.z;
}

int
imagespec_width(const ImageSpec& spec) noexcept
{
    return spec.width;
}

int
imagespec_height(const ImageSpec& spec) noexcept
{
    return spec.height;
}

int
imagespec_depth(const ImageSpec& spec) noexcept
{
    return spec.depth;
}

int
imagespec_full_x(const ImageSpec& spec) noexcept
{
    return spec.full_x;
}

int
imagespec_full_y(const ImageSpec& spec) noexcept
{
    return spec.full_y;
}

int
imagespec_full_z(const ImageSpec& spec) noexcept
{
    return spec.full_z;
}

int
imagespec_full_width(const ImageSpec& spec) noexcept
{
    return spec.full_width;
}

int
imagespec_full_height(const ImageSpec& spec) noexcept
{
    return spec.full_height;
}

int
imagespec_full_depth(const ImageSpec& spec) noexcept
{
    return spec.full_depth;
}

int
imagespec_tile_width(const ImageSpec& spec) noexcept
{
    return spec.tile_width;
}

int
imagespec_tile_height(const ImageSpec& spec) noexcept
{
    return spec.tile_height;
}

int
imagespec_tile_depth(const ImageSpec& spec) noexcept
{
    return spec.tile_depth;
}

int
imagespec_nchannels(const ImageSpec& spec) noexcept
{
    return spec.nchannels;
}

int
imagespec_alpha_channel(const ImageSpec& spec) noexcept
{
    return spec.alpha_channel;
}

int
imagespec_z_channel(const ImageSpec& spec) noexcept
{
    return spec.z_channel;
}

bool
imagespec_deep(const ImageSpec& spec) noexcept
{
    return spec.deep;
}

bool
imagespec_valid(const ImageSpec& spec) noexcept
{
    return spec.format != OIIO::TypeDesc::UNKNOWN;
}

std::unique_ptr<std::vector<std::string>>
imagespec_channel_names(const ImageSpec& spec)
{
    return detail::guarded<std::unique_ptr<std::vector<std::string>>>(
        detail::no_channel, "copy channel names", [&] {
            return std::make_unique<std::vector<std::string>>(
                spec.channelnames);
        });
}

rust::Slice<const TypeDesc>
imagespec_channelformats(const ImageSpec& spec) noexcept
{
    // An empty vector's data pointer may be null, which rust::Slice must not
    // carry; hand back a default slice instead, as the deep shims do.
    if (spec.channelformats.empty())
        return rust::Slice<const TypeDesc>();
    return rust::Slice<const TypeDesc>(spec.channelformats.data(),
                                       spec.channelformats.size());
}

namespace {
inline OIIO::string_view
to_string_view(const rust::Str text) noexcept
{
    return OIIO::string_view(text.data(), text.size());
}

// What a reference to a description refers to when there is none to give.
const ImageSpec&
no_spec() noexcept
{
    static const ImageSpec none;
    return none;
}
}  // namespace

std::unique_ptr<ImageSpec>
imagespec_new(int xres, int yres, int nchans, TypeDesc format)
{
    return detail::guarded<std::unique_ptr<ImageSpec>>(
        detail::no_channel, "create image description", [&] {
            return std::make_unique<ImageSpec>(xres, yres, nchans, format);
        });
}

std::unique_ptr<ImageSpec>
imagespec_copy(const ImageSpec& spec)
{
    return detail::guarded<std::unique_ptr<ImageSpec>>(
        detail::no_channel, "copy image description",
        [&] { return std::make_unique<ImageSpec>(spec); });
}

TypeDesc
imagespec_format(const ImageSpec& spec) noexcept
{
    return spec.format;
}

void
imagespec_set_format(ImageSpec& spec, TypeDesc format) noexcept
{
    spec.set_format(format);
}

void
imagespec_set_origin(ImageSpec& spec, int x, int y, int z) noexcept
{
    spec.x = x;
    spec.y = y;
    spec.z = z;
}

void
imagespec_set_dimensions(ImageSpec& spec, int width, int height,
                         int depth) noexcept
{
    spec.width  = width;
    spec.height = height;
    spec.depth  = depth;
}

void
imagespec_set_full(ImageSpec& spec, int full_x, int full_y, int full_z,
                   int full_width, int full_height, int full_depth) noexcept
{
    spec.full_x      = full_x;
    spec.full_y      = full_y;
    spec.full_z      = full_z;
    spec.full_width  = full_width;
    spec.full_height = full_height;
    spec.full_depth  = full_depth;
}

void
imagespec_set_tile_size(ImageSpec& spec, int width, int height,
                        int depth) noexcept
{
    spec.tile_width  = width;
    spec.tile_height = height;
    spec.tile_depth  = depth;
}

void
imagespec_set_channel_names(ImageSpec& spec,
                            const rust::Vec<rust::String>& names)
{
    detail::guarded<void>(detail::no_channel, "set channel names", [&] {
        // Assigned whole, so a failure leaves the old names in place.
        std::vector<std::string> channelnames;
        channelnames.reserve(names.size());
        for (const rust::String& name : names)
            channelnames.emplace_back(name.data(), name.size());
        spec.channelnames = std::move(channelnames);
    });
}

void
imagespec_set_channelformats(ImageSpec& spec,
                             rust::Slice<const TypeDesc> formats)
{
    detail::guarded<void>(detail::no_channel, "set channel formats", [&] {
        // Assign the field directly, and never route through or after
        // ImageSpec::set_format, which clears channelformats.
        spec.channelformats.assign(formats.begin(), formats.end());
    });
}

void
imagespec_set_alpha_channel(ImageSpec& spec, int index) noexcept
{
    spec.alpha_channel = index;
}

void
imagespec_set_z_channel(ImageSpec& spec, int index) noexcept
{
    spec.z_channel = index;
}

void
imagespec_set_deep(ImageSpec& spec, bool deep) noexcept
{
    spec.deep = deep;
}

void
imagespec_attribute_int(ImageSpec& spec, const rust::Str name, int value)
{
    detail::guarded<void>(detail::no_channel, "set attribute",
                          [&] { spec.attribute(to_string_view(name), value); });
}

void
imagespec_attribute_float(ImageSpec& spec, const rust::Str name, float value)
{
    detail::guarded<void>(detail::no_channel, "set attribute",
                          [&] { spec.attribute(to_string_view(name), value); });
}

void
imagespec_attribute_string(ImageSpec& spec, const rust::Str name,
                           const rust::Str value)
{
    detail::guarded<void>(detail::no_channel, "set attribute", [&] {
        spec.attribute(to_string_view(name), to_string_view(value));
    });
}

bool
imagespec_erase_attribute(ImageSpec& spec, const rust::Str name)
{
    return detail::guarded<bool>(detail::no_channel, "erase attribute", [&] {
        const std::size_t before = spec.extra_attribs.size();
        spec.erase_attribute(std::string(name.data(), name.size()));
        return spec.extra_attribs.size() != before;
    });
}

bool
imagespec_has_attribute(const ImageSpec& spec, const rust::Str name)
{
    return detail::guarded<bool>(detail::no_channel, "find attribute", [&] {
        return spec.find_attribute(to_string_view(name)) != nullptr;
    });
}

TypeDesc
imagespec_attribute_type(const ImageSpec& spec, const rust::Str name)
{
    return detail::guarded<TypeDesc>(detail::no_channel, "find attribute", [&] {
        return spec.getattributetype(to_string_view(name));
    });
}

int
imagespec_get_int_attribute(const ImageSpec& spec, const rust::Str name,
                            int defaultval)
{
    return detail::guarded<int>(
        detail::no_channel, "read attribute", defaultval, [&] {
            return spec.get_int_attribute(to_string_view(name), defaultval);
        });
}

float
imagespec_get_float_attribute(const ImageSpec& spec, const rust::Str name,
                              float defaultval)
{
    return detail::guarded<float>(
        detail::no_channel, "read attribute", defaultval, [&] {
            return spec.get_float_attribute(to_string_view(name), defaultval);
        });
}

rust::String
imagespec_get_string_attribute(const ImageSpec& spec, const rust::Str name,
                               const rust::Str defaultval)
{
    return detail::guarded<rust::String>(
        detail::no_channel, "read attribute", [&] {
            const OIIO::string_view value
                = spec.get_string_attribute(to_string_view(name),
                                            to_string_view(defaultval));
            // Metadata is arbitrary file content, so never assume it is valid
            // UTF-8.
            return rust::String::lossy(value.data(), value.size());
        });
}

rust::String
imagespec_attribute_to_string(const ImageSpec& spec, const rust::Str name)
{
    return detail::guarded<rust::String>(
        detail::no_channel, "read attribute", [&] {
            const OIIO::ParamValue* attribute = spec.find_attribute(
                to_string_view(name));
            if (attribute == nullptr)
                return rust::String();
            const std::string value = attribute->get_string();
            return rust::String::lossy(value.data(), value.size());
        });
}

rust::Vec<uint8_t>
imagespec_attribute_bytes(const ImageSpec& spec, const rust::Str name)
{
    return detail::guarded<rust::Vec<uint8_t>>(
        detail::no_channel, "read attribute", [&] {
            rust::Vec<uint8_t> bytes;
            const OIIO::ParamValue* attribute = spec.find_attribute(
                to_string_view(name));
            if (attribute == nullptr)
                return bytes;

            const int size = attribute->datasize();
            if (size <= 0)
                return bytes;
            const auto* data = static_cast<const uint8_t*>(attribute->data());
            if (data == nullptr)
                return bytes;

            bytes.reserve(std::size_t(size));
            for (int i = 0; i < size; ++i)
                bytes.push_back(data[i]);
            return bytes;
        });
}

/// The type a name stands for, for every name TypeDesc::c_str() can give.
///
/// TypeDesc::fromstring() does not know all of them. An RLA file has "point2"
/// attributes, an OpenEXR file can have "vector2i" ones, and 3.1 prints a
/// fraction as "rational2i": all of them parse to unknown. Those are found by
/// printing each type and comparing.
static OIIO::TypeDesc
type_from_name(const rust::Str type_name)
{
    using OIIO::TypeDesc;
    const std::string name(type_name.data(), type_name.size());
    const TypeDesc known(name);
    if (known != OIIO::TypeUnknown)
        return known;

    const size_t bracket = name.find('[');
    int count            = 0;
    if (bracket != std::string::npos) {
        // Only "[1]" to "[9999999]", with nothing after it.
        const std::string digits = name.substr(bracket + 1);
        const size_t length      = digits.find_first_not_of("0123456789");
        if (length == 0 || length > 7 || digits.substr(length) != "]")
            return OIIO::TypeUnknown;
        count = std::stoi(digits);
        if (count == 0)
            return OIIO::TypeUnknown;
    }
    const std::string element = name.substr(0, bracket);

    for (int base = TypeDesc::UINT8; base <= TypeDesc::DOUBLE; ++base) {
        for (const TypeDesc::AGGREGATE aggregate :
             { TypeDesc::VEC2, TypeDesc::VEC3, TypeDesc::VEC4,
               TypeDesc::MATRIX33, TypeDesc::MATRIX44 }) {
            for (const TypeDesc::VECSEMANTICS semantics :
                 { TypeDesc::NOXFORM, TypeDesc::COLOR, TypeDesc::POINT,
                   TypeDesc::VECTOR, TypeDesc::NORMAL, TypeDesc::RATIONAL,
                   TypeDesc::BOX }) {
                TypeDesc type(TypeDesc::BASETYPE(base), aggregate, semantics);
                if (element != type.c_str())
                    continue;
                // A box is an array of its two corners.
                type.arraylen = semantics == TypeDesc::BOX
                                    ? 2 * std::max(count, 1)
                                    : count;
                return type;
            }
        }
    }
    return OIIO::TypeUnknown;
}

static bool
bytes_fit_type(const rust::Str type_name, size_t length)
{
    const OIIO::TypeDesc type = type_from_name(type_name);
    if (type == OIIO::TypeUnknown)
        return false;
    // An array whose length is not concrete defeats every check below.
    // TypeDesc::fromstring presets arraylen to -1, so "float[]" parses to -1
    // and "uint8[-3]" to -3, while TypeDesc::size() clamps the count to at
    // least one -- so "float[]" measures four bytes and a four byte payload
    // would sail through. The clamp is not applied on the way back out: both
    // sprint_type and format_type size their loop as `arraylen ? arraylen : 1`
    // with the raw value, and size_t(-1) walks off the end of the stored value.
    if (type.arraylen < 0)
        return false;
    // The value must be exactly the size the type describes, or OpenImageIO
    // would read past what was handed to it.
    if (type.size() != length)
        return false;
    if (type.basetype == OIIO::TypeDesc::STRING)
        return false;
    // A pointer or a hashed string carries a raw process address, which is
    // meaningless in another process and would be written into the file.
    if (type.basetype == OIIO::TypeDesc::PTR
        || type.basetype == OIIO::TypeDesc::USTRINGHASH)
        return false;
    return true;
}

OIIO::TypeDesc
attribute_type_from_name(const rust::Str type_name)
{
    return detail::guarded<OIIO::TypeDesc>(detail::no_channel,
                                           "read attribute type", [&] {
                                               return type_from_name(type_name);
                                           });
}

bool
attribute_bytes_are_writable(const rust::Str type_name, size_t length)
{
    return detail::guarded<bool>(detail::no_channel, "check attribute type",
                                 [&] {
                                     return bytes_fit_type(type_name, length);
                                 });
}

bool
imagespec_attribute_set_bytes(ImageSpec& spec, const rust::Str name,
                              const rust::Str type_name,
                              rust::Slice<const uint8_t> bytes)
{
    return detail::guarded<bool>(detail::no_channel, "set attribute", [&] {
        if (!bytes_fit_type(type_name, bytes.size()))
            return false;
        spec.attribute(to_string_view(name), type_from_name(type_name),
                       bytes.data());
        return true;
    });
}

rust::Vec<rust::String>
imagespec_attribute_strings(const ImageSpec& spec, const rust::Str name)
{
    return detail::guarded<rust::Vec<rust::String>>(
        detail::no_channel, "read attribute", [&] {
            rust::Vec<rust::String> values;
            const OIIO::ParamValue* attribute = spec.find_attribute(
                to_string_view(name));
            if (attribute == nullptr
                || attribute->type().basetype != OIIO::TypeDesc::STRING)
                return values;

            const int count     = attribute->type().basevalues();
            const auto* strings = static_cast<const OIIO::ustring*>(
                attribute->data());
            if (strings == nullptr)
                return values;
            for (int i = 0; i < count; ++i) {
                const OIIO::string_view text = strings[i];
                values.push_back(rust::String::lossy(text.data(), text.size()));
            }
            return values;
        });
}

bool
imagespec_attribute_set_strings(ImageSpec& spec, const rust::Str name,
                                const rust::Str type_name,
                                const rust::Vec<rust::String>& values)
{
    return detail::guarded<bool>(detail::no_channel, "set attribute", [&] {
        const OIIO::TypeDesc type(
            std::string(type_name.data(), type_name.size()));
        if (type == OIIO::TypeUnknown
            || type.basetype != OIIO::TypeDesc::STRING)
            return false;
        if (std::size_t(type.basevalues()) != values.size())
            return false;

        // ustrings live for the life of the process, so the pointers handed to
        // OpenImageIO stay valid after this vector goes away.
        std::vector<OIIO::ustring> interned;
        interned.reserve(values.size());
        for (const rust::String& value : values)
            interned.emplace_back(value.data(), value.size());

        spec.attribute(to_string_view(name), type, interned.data());
        return true;
    });
}

std::unique_ptr<std::vector<ImageSpec>>
imagespec_vector_new()
{
    return detail::guarded<std::unique_ptr<std::vector<ImageSpec>>>(
        detail::no_channel, "create description list",
        [&] { return std::make_unique<std::vector<ImageSpec>>(); });
}

void
imagespec_vector_push(std::vector<ImageSpec>& specs, const ImageSpec& spec)
{
    detail::guarded<void>(detail::no_channel, "copy image description",
                          [&] { specs.push_back(spec); });
}

rust::Vec<rust::String>
imagespec_attribute_names(const ImageSpec& spec)
{
    return detail::guarded<rust::Vec<rust::String>>(
        detail::no_channel, "list attributes", [&] {
            rust::Vec<rust::String> names;
            for (const OIIO::ParamValue& attribute : spec.extra_attribs) {
                const OIIO::string_view name = attribute.name();
                names.push_back(rust::String::lossy(name.data(), name.size()));
            }
            return names;
        });
}
#pragma endregion

#pragma region ImageInput
std::unique_ptr<ImageInput>
imageinput_open_with_config(const rust::Str filename, const ImageSpec& config)
{
    std::unique_ptr<OIIO::ImageInput> image_input(
        OIIO::ImageInput::open(std::string(filename), &config));

    if (image_input) {
        return image_input;
    } else {
        throw std::runtime_error(OIIO::geterror());
    }
}

std::unique_ptr<ImageInput>
imageinput_open_without_config(const rust::Str filename)
{
    std::unique_ptr<OIIO::ImageInput> image_input(
        OIIO::ImageInput::open(std::string(filename), nullptr));

    return image_input;
}

// Why OpenImageIO cannot be asked to read `filename`, or an empty string when
// it can. The safe crate asks this before every call that hands a name to a
// reader: ImageInput, ImageBuf, the ImageCache and TextureSystem lookups that
// open a file, and make_texture's input. A name whose null-reader query holds
// a blank string value would end the process inside Strutil::parse_string;
// see ffi_null_query_guard.h and library_parse_string_aborts_on_blank.
rust::String
null_query_refusal(const rust::Str filename)
{
    return detail::guarded_message("check file name", [&] {
        if (!detail::library_parse_string_aborts_on_blank())
            return rust::String();
        return rust::String::lossy(
            null_query_guard::null_reader_refusal(std::string(filename),
                                                  nullptr));
    });
}

// The same, for ImageInput::open with a configuration hint, whose
// "null:force" lets the null reader take a name it would otherwise refuse.
rust::String
null_query_refusal_with_config(const rust::Str filename,
                               const ImageSpec& config)
{
    return detail::guarded_message("check file name", [&] {
        if (!detail::library_parse_string_aborts_on_blank())
            return rust::String();
        return rust::String::lossy(
            null_query_guard::null_reader_refusal(std::string(filename),
                                                  &config));
    });
}

std::unique_ptr<ImageInput>
imageinput_create_with_config(const rust::Str filename, bool do_open,
                              const ImageSpec& config,
                              const rust::Str plugin_searchpath)
{
    OIIO::string_view c_plugin_searchpath(plugin_searchpath.data(),
                                          plugin_searchpath.size());
    std::unique_ptr<OIIO::ImageInput> image_input(
        OIIO::ImageInput::create(std::string(filename), do_open, &config,
                                  nullptr, c_plugin_searchpath));

    if (image_input) {
        return image_input;
    } else {
        throw std::runtime_error(OIIO::geterror());
    }
}

std::unique_ptr<ImageInput>
imageinput_create_without_config(const rust::Str filename, bool do_open,
                                 const rust::Str plugin_searchpath)
{
    OIIO::string_view c_plugin_searchpath(plugin_searchpath.data(),
                                          plugin_searchpath.size());
    std::unique_ptr<OIIO::ImageInput> image_input(
        OIIO::ImageInput::create(std::string(filename), do_open, nullptr,
                                  nullptr, c_plugin_searchpath));

    if (image_input) {
        return image_input;
    } else {
        throw std::runtime_error(OIIO::geterror());
    }
}

rust::Str
imageinput_format_name(const ImageInput& imageinput)
{
    return detail::guarded<rust::Str>(
        detail::no_channel, "name image format", [&] {
            const OIIO::string_view name(imageinput.format_name());
            return name.empty() ? rust::Str()
                                : rust::Str(name.data(), name.size());
        });
}

bool
imageinput_supports(const ImageInput& imageinput, const rust::Str feature)
{
    return detail::guarded<bool>(detail::no_channel, "query image format", [&] {
        return imageinput.supports(
            OIIO::string_view(feature.data(), feature.size()));
    });
}

bool
imageinput_valid_file(const ImageInput& imageinput, const rust::Str filename)
{
    return detail::guarded<bool>(detail::library_error, "probe image file", [&] {
        // The base ImageInput::valid_file const_casts `this` and, for plugins
        // without an override, re-opens and closes the receiver on the probe
        // file, silently closing the caller's live reader and resetting its
        // I/O proxy. Probe with a throwaway instance of the same plugin
        // instead, so the caller's reader is never touched.
        std::unique_ptr<ImageInput> probe = ImageInput::create(
            imageinput.format_name());
        if (!probe)
            return false;
        return probe->valid_file(std::string(filename));
    });
}

const ImageSpec&
imageinput_spec(const OIIO::ImageInput& imageinput)
{
    return detail::guarded<const ImageSpec&>(imageinput, "describe image",
                                             no_spec(),
                                             [&]() -> const ImageSpec& {
                                                 return imageinput.spec();
                                             });
}

std::unique_ptr<ImageSpec>
imageinput_spec_subimage_miplevel(OIIO::ImageInput& imageinput,
                                  int32_t subimage, int32_t miplevel)
{
    return detail::guarded<std::unique_ptr<ImageSpec>>(
        imageinput, "describe image", [&] {
            return std::make_unique<ImageSpec>(
                imageinput.spec(subimage, miplevel));
        });
}

std::unique_ptr<ImageSpec>
imageinput_spec_dimensions(OIIO::ImageInput& imageinput, int32_t subimage,
                           int32_t miplevel)
{
    return detail::guarded<std::unique_ptr<ImageSpec>>(
        imageinput, "describe image", [&] {
            return std::make_unique<ImageSpec>(
                imageinput.spec_dimensions(subimage, miplevel));
        });
}

rust::String
imageinput_ripmap_refusal(ImageInput& imageinput, int32_t subimage,
                          int32_t miplevel)
{
    return detail::guarded_message("check mip level", [&] {
        // Only OpenEXR is asked for the two descriptions. A reader that does
        // not override spec_dimensions answers it by seeking
        // (imageinput.cpp:241-254 at v3.2.3.0), which every other format would
        // pay for nothing.
        if (miplevel <= 0
            || OIIO::string_view(imageinput.format_name()) != "openexr")
            return rust::String();
        const ImageSpec top   = imageinput.spec_dimensions(subimage, 0);
        const ImageSpec level = imageinput.spec_dimensions(subimage, miplevel);
        if (!ripmap_guard::misdescribed_level(imageinput.format_name(),
                                              miplevel, top, level))
            return rust::String();
        return rust::String::lossy(ripmap_guard::refusal(miplevel));
    });
}

std::unique_ptr<ImageInput>
imageinput_open_with_ioproxy(const rust::Str filename, IOProxy* ioproxy)
{
    return detail::guarded<std::unique_ptr<ImageInput>>(
        detail::library_error, "open image", [&] {
            return OIIO::ImageInput::open(std::string(filename), nullptr,
                                          ioproxy);
        });
}

bool
imageinput_close(ImageInput& imageinput)
{
    return detail::guarded<bool>(imageinput, "close image",
                                 [&] { return imageinput.close(); });
}

int
imageinput_current_subimage(const ImageInput& imageinput)
{
    return detail::guarded<int>(imageinput, "find current subimage", -1,
                                [&] { return imageinput.current_subimage(); });
}

int
imageinput_current_miplevel(const ImageInput& imageinput)
{
    return detail::guarded<int>(imageinput, "find current mip level", -1,
                                [&] { return imageinput.current_miplevel(); });
}

bool
imageinput_seek_subimage(ImageInput& imageinput, int subimage, int miplevel)
{
    return detail::guarded<bool>(imageinput, "seek subimage", [&] {
        return imageinput.seek_subimage(subimage, miplevel);
    });
}

// The buffer a flat read fills was sized and checked by the caller, but the
// library also allocates on its own behalf: before 3.1.19 and 3.2.2, which
// reject absurd tile sizes at open (PR #5519), the generic
// `ImageInput::read_tiles` sizes a scratch buffer from the file's tile header,
// so a damaged EXR (OpenEXR's `Damaged/openexr_2.5.1_null_deref_error`) throws
// `std::bad_alloc` out of a plain `read_image`. The reason goes on the reader,
// where the Rust side already looks for the message after a `false`.
bool
imageinput_read_scanline(ImageInput& imageinput, int y, int z, TypeDesc format,
                         rust::Slice<uint8_t> data, int64_t xstride)
{
    return detail::guarded<bool>(imageinput, "read scanline", [&] {
        return imageinput.read_scanline(y, z, format, data.data(), xstride);
    });
}

bool
imageinput_read_scanlines(ImageInput& imageinput, int subimage, int miplevel,
                          int ybegin, int yend, int z, int chbegin, int chend,
                          TypeDesc format, rust::Slice<uint8_t> data,
                          int64_t xstride, int64_t ystride)
{
    return detail::guarded<bool>(imageinput, "read scanlines", [&] {
        return imageinput.read_scanlines(subimage, miplevel, ybegin, yend, z,
                                         chbegin, chend, format, data.data(),
                                         xstride, ystride);
    });
}

bool
imageinput_read_image(ImageInput& imageinput, int subimage, int miplevel,
                      int chbegin, int chend, TypeDesc format,
                      rust::Slice<uint8_t> data, int64_t xstride,
                      int64_t ystride, int64_t zstride)
{
    return detail::guarded<bool>(imageinput, "read image", [&] {
        return imageinput.read_image(subimage, miplevel, chbegin, chend, format,
                                     data.data(), xstride, ystride, zstride);
    });
}

bool
imageinput_read_image_span(ImageInput& imageinput, int subimage, int miplevel,
                           int chbegin, int chend, TypeDesc format,
                           rust::Slice<uint8_t> data)
{
    return detail::guarded<bool>(imageinput, "read image", [&] {
        const ImageSpec spec = imageinput.spec_dimensions(subimage, miplevel);
        if (chend < 0 || chend > spec.nchannels)
            chend = spec.nchannels;

        detail::PixelLayout layout;
        if (!imagespec_valid(spec) || chbegin < 0 || chbegin >= chend
            || !detail::bounded_pixel_layout(
                static_cast<int64_t>(chend) - chbegin, spec.width, spec.height,
                spec.depth, format, data.size(), layout)) {
            imageinput.errorfmt(
                OIIO_BIND_INVALID
                "invalid dimensions or destination buffer for bounded image read");
            return false;
        }

        // The layout above is the safety contract: the buffer holds exactly
        // one contiguous value per channel, pixel, row, and slice, and its
        // byte size was checked against those dimensions.
        //
        // The strides are then passed explicitly instead of through
        // OpenImageIO's `image_span` overload. That overload forwarded the x
        // and y ranges to the pointer version in the wrong order and dropped
        // ystride and zstride, so a tiled read returned a different rectangle
        // of the image -- usually reporting success, and for some shapes
        // leaving half the destination untouched. Reported as OpenImageIO
        // issue #5400 and fixed upstream in PR #5531, first released in
        // 3.1.18.1 and 3.2.1.1.
        //
        // The explicit-stride overload is correct on every version, including
        // those predating the fix, so it stays until the crate's minimum rises
        // above the affected range.
        return imageinput.read_image(subimage, miplevel, chbegin, chend, format,
                                     data.data(), layout.x_stride,
                                     layout.y_stride, layout.z_stride);
    });
}

namespace {
// Shared front half of the bounded partial reads: resolve the level's
// dimensions and normalise the channel range.
inline bool
bounded_read_setup(ImageInput& imageinput, int subimage, int miplevel,
                   int chbegin, int& chend, ImageSpec& spec)
{
    spec = imageinput.spec_dimensions(subimage, miplevel);
    if (chend < 0 || chend > spec.nchannels)
        chend = spec.nchannels;
    return imagespec_valid(spec) && chbegin >= 0 && chbegin < chend;
}
}  // namespace

bool
imageinput_read_scanlines_span(ImageInput& imageinput, int subimage,
                               int miplevel, int ybegin, int yend, int z,
                               int chbegin, int chend, TypeDesc format,
                               rust::Slice<uint8_t> data)
{
    return detail::guarded<bool>(imageinput, "read scanlines", [&] {
        ImageSpec spec;
        detail::PixelLayout layout;
        if (!bounded_read_setup(imageinput, subimage, miplevel, chbegin, chend,
                                spec)
            || ybegin >= yend || ybegin < spec.y
            || yend > static_cast<int64_t>(spec.y) + spec.height || z < spec.z
            || z >= static_cast<int64_t>(spec.z) + spec.depth
            || !detail::bounded_pixel_layout(
                static_cast<int64_t>(chend) - chbegin, spec.width,
                static_cast<int64_t>(yend) - ybegin, 1, format, data.size(),
                layout)) {
            imageinput.errorfmt(
                OIIO_BIND_INVALID
                "invalid scanline range or destination buffer for bounded read");
            return false;
        }

        return imageinput.read_scanlines(subimage, miplevel, ybegin, yend, z,
                                         chbegin, chend, format, data.data(),
                                         layout.x_stride, layout.y_stride);
    });
}

bool
imageinput_read_tiles_span(ImageInput& imageinput, int subimage, int miplevel,
                           int xbegin, int xend, int ybegin, int yend,
                           int zbegin, int zend, int chbegin, int chend,
                           TypeDesc format, rust::Slice<uint8_t> data)
{
    return detail::guarded<bool>(imageinput, "read tiles", [&] {
        ImageSpec spec;
        detail::PixelLayout layout;
        if (!bounded_read_setup(imageinput, subimage, miplevel, chbegin, chend,
                                spec)
            || spec.tile_width <= 0 || xbegin >= xend || ybegin >= yend
            || zbegin >= zend || xbegin < spec.x
            || xend > static_cast<int64_t>(spec.x) + spec.width
            || ybegin < spec.y
            || yend > static_cast<int64_t>(spec.y) + spec.height
            || zbegin < spec.z
            || zend > static_cast<int64_t>(spec.z) + spec.depth
            || !detail::bounded_pixel_layout(
                static_cast<int64_t>(chend) - chbegin,
                static_cast<int64_t>(xend) - xbegin,
                static_cast<int64_t>(yend) - ybegin,
                static_cast<int64_t>(zend) - zbegin, format, data.size(),
                layout)) {
            imageinput.errorfmt(
                OIIO_BIND_INVALID
                "invalid tile range or destination buffer for bounded read");
            return false;
        }

        return imageinput.read_tiles(subimage, miplevel, xbegin, xend, ybegin,
                                     yend, zbegin, zend, chbegin, chend, format,
                                     data.data(), layout.x_stride,
                                     layout.y_stride, layout.z_stride);
    });
}

// The deep reads size an allocation from the file rather than from a buffer
// the caller checked: `DeepData::init` resizes three per-pixel vectors to the
// sample counts in the file, so one that declares more samples than the
// machine can hold throws `std::bad_alloc` or `std::length_error` out of the
// reader. The reason goes in `error`, because these hand their message back
// directly.
namespace {
// A read that stops while it sizes the arrays of `data` leaves a pixel count
// they do not reach, so `data` is emptied (ffi_pixel_read_guard.h).
template<typename Read>
bool
read_deep_or_free(DeepData& data, Read&& read)
{
    try {
        const bool succeeded = read();
        if (!succeeded && !detail::deep_arrays_complete(data))
            data.free();
        return succeeded;
    } catch (...) {
        data.free();
        throw;
    }
}
}  // namespace

bool
imageinput_read_native_deep_scanlines(ImageInput& imageinput, int subimage,
                                      int miplevel, int ybegin, int yend, int z,
                                      int chbegin, int chend, DeepData& data,
                                      rust::String& error)
{
    return detail::guarded<bool>(error, "read deep scanlines", [&] {
        return read_deep_or_free(data, [&] {
            return imageinput.read_native_deep_scanlines(subimage, miplevel,
                                                         ybegin, yend, z,
                                                         chbegin, chend, data);
        });
    });
}

bool
imageinput_read_native_deep_tiles(ImageInput& imageinput, int subimage,
                                  int miplevel, int xbegin, int xend,
                                  int ybegin, int yend, int zbegin, int zend,
                                  int chbegin, int chend, DeepData& data,
                                  rust::String& error)
{
    return detail::guarded<bool>(error, "read deep tiles", [&] {
        return read_deep_or_free(data, [&] {
            return imageinput.read_native_deep_tiles(subimage, miplevel, xbegin,
                                                     xend, ybegin, yend, zbegin,
                                                     zend, chbegin, chend,
                                                     data);
        });
    });
}

bool
imageinput_read_native_deep_image(ImageInput& imageinput, int subimage,
                                  int miplevel, DeepData& data,
                                  rust::String& error)
{
    return detail::guarded<bool>(error, "read deep image", [&] {
        return read_deep_or_free(data, [&] {
            return imageinput.read_native_deep_image(subimage, miplevel, data);
        });
    });
}

bool
imageinput_read_native_scanline(ImageInput& imageinput, int subimage,
                                int miplevel, int y, int z,
                                rust::Slice<uint8_t> data)
{
    return detail::guarded<bool>(imageinput, "read native scanline", [&] {
        return imageinput.read_native_scanline(subimage, miplevel, y, z,
                                               data.data());
    });
}

bool
imageinput_read_native_scanlines(ImageInput& imageinput, int subimage,
                                 int miplevel, int ybegin, int yend, int z,
                                 int chbegin, int chend,
                                 rust::Slice<uint8_t> data)
{
    return detail::guarded<bool>(imageinput, "read native scanlines", [&] {
        return imageinput.read_native_scanlines(subimage, miplevel, ybegin,
                                                yend, z, chbegin, chend,
                                                data.data());
    });
}

bool
imageinput_read_native_tile(ImageInput& imageinput, int subimage, int miplevel,
                            int x, int y, int z, rust::Slice<uint8_t> data)
{
    return detail::guarded<bool>(imageinput, "read native tile", [&] {
        return imageinput.read_native_tile(subimage, miplevel, x, y, z,
                                           data.data());
    });
}

bool
imageinput_read_native_tiles(ImageInput& imageinput, int xbegin, int xend,
                             int ybegin, int yend, int zbegin, int zend,
                             int chbegin, int chend, rust::Slice<uint8_t> data)
{
    return detail::guarded<bool>(imageinput, "read native tiles", [&] {
        const int subimage         = imageinput.current_subimage();
        const int miplevel         = imageinput.current_miplevel();
        const ImageSpec dimensions = imageinput.spec_dimensions(subimage,
                                                                miplevel);
        OIIO::span<std::byte> c_data(reinterpret_cast<std::byte*>(data.data()),
                                     data.size());

        if (dimensions.depth > 1) {
            return imageinput.read_native_volumetric_tiles(subimage, miplevel,
                                                           xbegin, xend, ybegin,
                                                           yend, zbegin, zend,
                                                           chbegin, chend,
                                                           c_data);
        }

        if (zbegin != dimensions.z || zend != dimensions.z + 1) {
            return false;
        }

        return imageinput.read_native_tiles(subimage, miplevel, xbegin, xend,
                                            ybegin, yend, chbegin, chend,
                                            c_data);
    });
}

bool
imageinput_set_ioproxy(ImageInput& imageinput, IOProxy* ioproxy)
{
    return detail::guarded<bool>(imageinput, "set I/O proxy", [&] {
        return imageinput.set_ioproxy(ioproxy);
    });
}

bool
imageinput_has_error(const ImageInput& imageinput)
{
    return detail::guarded<bool>(detail::no_channel, "look for an image error",
                                 true, [&] { return imageinput.has_error(); });
}

rust::String
imageinput_geterror(ImageInput& imageinput)
{
    return detail::guarded_message("fetch image error", [&] {
        // OpenImageIO builds its error text from the file: a damaged EXR whose
        // attribute name is arbitrary bytes comes back quoted verbatim, and
        // only the lossy constructor takes text that is not UTF-8.
        return rust::String::lossy(imageinput.geterror());
    });
}

void
imageinput_seterror(ImageInput& imageinput, const rust::Str message)
{
    detail::guarded<void>(imageinput, "record image error", [&] {
        // Two things are wrong with passing message.data() here. A rust::Str
        // is a pointer and a length over a Rust &str and carries no NUL, so
        // errorfmt scans past the end of any string that is a prefix of a
        // larger one. And errorfmt with no arguments is still a runtime format
        // call, so a "{}" anywhere in the caller's text throws
        // fmt::format_error and the message is lost. Passing the text as an
        // argument to a fixed format string settles both.
        imageinput.errorfmt("{}", to_string_view(message));
    });
}

void
imageinput_set_threads(ImageInput& imageinput, int n) noexcept
{
    return imageinput.threads(n);
}

int
imageinput_threads(const ImageInput& imageinput) noexcept
{
    return imageinput.threads();
}
#pragma endregion

#pragma region ImageOutput
std::unique_ptr<ImageOutput>
imageoutput_create(const rust::Str filename, IOProxy* ioproxy,
                   const rust::Str plugin_searchpath)
{
    return detail::guarded<std::unique_ptr<ImageOutput>>(
        detail::library_error, "create image writer", [&] {
            OIIO::string_view c_filename(filename.data(), filename.size());
            OIIO::string_view c_plugin_searchpath(plugin_searchpath.data(),
                                                  plugin_searchpath.size());
            return ImageOutput::create(c_filename, ioproxy,
                                       c_plugin_searchpath);
        });
}

rust::Str
imageoutput_format_name(const ImageOutput& imageoutput)
{
    return detail::guarded<rust::Str>(
        detail::no_channel, "name image format", [&] {
            const OIIO::string_view name(imageoutput.format_name());
            return name.empty() ? rust::Str()
                                : rust::Str(name.data(), name.size());
        });
}

int
imageoutput_supports(const ImageOutput& imageoutput, const rust::Str feature)
{
    return detail::guarded<int>(imageoutput, "query image format", [&] {
        return imageoutput.supports(
            OIIO::string_view(feature.data(), feature.size()));
    });
}

// The JPEG-2000 writer opens a file whose name gives OpenJPEG no codec and
// then reports success for every write and for close, leaving no image in
// the file (see ffi_jpeg2000_guard.h). Refuse that open with the reason.
static bool
refuse_jpeg2000_open(ImageOutput& imageoutput, const std::string& filename,
                     const ImageSpec& spec)
{
    if (std::string_view(imageoutput.format_name()) != "jpeg2000")
        return false;
    if (spec.tile_width > 0 && !detail::library_writes_tiled_jpeg2000()) {
        imageoutput.errorfmt(
            OIIO_BIND_REFUSED
            "JPEG-2000 refuses a tiled spec: this OpenImageIO closes a tiled "
            "JPEG-2000 file without encoding it and reports success; write "
            "it as scanlines, or use OpenImageIO 3.2.3 or later");
        return true;
    }
    const std::string reason = oiio::jpeg2000_guard::refusal(filename, spec,
                                                             false);
    if (reason.empty())
        return false;
    imageoutput.errorfmt(OIIO_BIND_REFUSED "{}", reason);
    return true;
}

bool
imageoutput_open(ImageOutput& imageoutput, const rust::Str filename,
                 const ImageSpec& newspec, OpenMode mode)
{
    return detail::guarded<bool>(imageoutput, "open image", [&] {
        const std::string c_filename(filename);
        if (refuse_jpeg2000_open(imageoutput, c_filename, newspec))
            return false;
        return imageoutput.open(c_filename, newspec, mode);
    });
}

bool
imageoutput_open_multi_subimage(ImageOutput& imageoutput,
                                const rust::Str filename, int subimages,
                                const ImageSpec* specs)
{
    return detail::guarded<bool>(imageoutput, "open image", [&] {
        const std::string c_filename(filename);
        if (subimages > 0 && specs
            && refuse_jpeg2000_open(imageoutput, c_filename, specs[0]))
            return false;
        return imageoutput.open(c_filename, subimages, specs);
    });
}

bool
imageoutput_open_specs(ImageOutput& imageoutput, const rust::Str filename,
                       const std::vector<ImageSpec>& specs)
{
    return detail::guarded<bool>(imageoutput, "open image", [&] {
        if (specs.empty()
            || specs.size() > static_cast<std::size_t>(
                   std::numeric_limits<int>::max())) {
            imageoutput.errorfmt(
                OIIO_BIND_INVALID
                "invalid subimage count for a multi-part write");
            return false;
        }
        const std::string c_filename(filename);
        if (refuse_jpeg2000_open(imageoutput, c_filename, specs.front()))
            return false;
        return imageoutput.open(c_filename, static_cast<int>(specs.size()),
                                specs.data());
    });
}

const ImageSpec&
imageoutput_spec(const ImageOutput& imageoutput)
{
    return detail::guarded<const ImageSpec&>(imageoutput, "describe image",
                                             no_spec(),
                                             [&]() -> const ImageSpec& {
                                                 return imageoutput.spec();
                                             });
}

bool
imageoutput_close(ImageOutput& imageoutput)
{
    return detail::guarded<bool>(imageoutput, "close image",
                                 [&] { return imageoutput.close(); });
}

bool
imageoutput_write_scanline(ImageOutput& imageoutput, int y, int z,
                           TypeDesc format, const rust::Slice<uint8_t> data,
                           int64_t xstride)
{
    return detail::guarded<bool>(imageoutput, "write scanline", [&] {
        return imageoutput.write_scanline(y, z, format, data.data(), xstride);
    });
}

bool
imageoutput_write_scanlines(ImageOutput& imageoutput, int ybegin, int yend,
                            int z, TypeDesc format,
                            const rust::Slice<uint8_t> data, int64_t xstride,
                            int64_t ystride)
{
    return detail::guarded<bool>(imageoutput, "write scanlines", [&] {
        return imageoutput.write_scanlines(ybegin, yend, z, format, data.data(),
                                           xstride, ystride);
    });
}

bool
imageoutput_write_tile(ImageOutput& imageoutput, int x, int y, int z,
                       TypeDesc format, const rust::Slice<uint8_t> data,
                       int64_t xstride, int64_t ystride, int64_t zstride)
{
    return detail::guarded<bool>(imageoutput, "write tile", [&] {
        return imageoutput.write_tile(x, y, z, format, data.data(), xstride,
                                      ystride, zstride);
    });
}

bool
imageoutput_write_tiles(ImageOutput& imageoutput, int xbegin, int xend,
                        int ybegin, int yend, int zbegin, int zend,
                        TypeDesc format, const rust::Slice<uint8_t> data,
                        int64_t xstride, int64_t ystride, int64_t zstride)
{
    return detail::guarded<bool>(imageoutput, "write tiles", [&] {
        return imageoutput.write_tiles(xbegin, xend, ybegin, yend, zbegin, zend,
                                       format, data.data(), xstride, ystride,
                                       zstride);
    });
}

bool
imageoutput_write_rectangle(ImageOutput& imageoutput, int xbegin, int xend,
                            int ybegin, int yend, int zbegin, int zend,
                            TypeDesc format, const rust::Slice<uint8_t> data,
                            int64_t xstride, int64_t ystride, int64_t zstride)
{
    return detail::guarded<bool>(imageoutput, "write rectangle", [&] {
        return imageoutput.write_rectangle(xbegin, xend, ybegin, yend, zbegin,
                                           zend, format, data.data(), xstride,
                                           ystride, zstride);
    });
}

bool
imageoutput_write_image(ImageOutput& imageoutput, TypeDesc format,
                        const rust::Slice<uint8_t> data, int64_t xstride,
                        int64_t ystride, int64_t zstride)
{
    return detail::guarded<bool>(imageoutput, "write image", [&] {
        return imageoutput.write_image(format, data.data(), xstride, ystride,
                                       zstride);
    });
}

bool
imageoutput_write_image_span(ImageOutput& imageoutput, TypeDesc format,
                             const rust::Slice<const uint8_t> data)
{
    return detail::guarded<bool>(imageoutput, "write image", [&] {
        const ImageSpec& spec = imageoutput.spec();

        detail::PixelLayout layout;
        if (!imagespec_valid(spec)
            || !detail::bounded_pixel_layout(spec.nchannels, spec.width,
                                             spec.height, spec.depth, format,
                                             data.size(), layout)) {
            imageoutput.errorfmt(
                OIIO_BIND_INVALID
                "invalid dimensions or source buffer for bounded image write");
            return false;
        }

        // Explicit strides rather than OpenImageIO's `image_span` overload; see
        // the note in imageinput_read_image_span.
        return imageoutput.write_image(format, data.data(), layout.x_stride,
                                       layout.y_stride, layout.z_stride);
    });
}

bool
imageoutput_write_scanlines_span(ImageOutput& imageoutput, int ybegin, int yend,
                                 TypeDesc format,
                                 const rust::Slice<const uint8_t> data)
{
    return detail::guarded<bool>(imageoutput, "write scanlines", [&] {
        const ImageSpec& spec = imageoutput.spec();

        detail::PixelLayout layout;
        if (!imagespec_valid(spec) || ybegin < spec.y
            || yend > static_cast<int64_t>(spec.y) + spec.height
            || ybegin >= yend
            || !detail::bounded_pixel_layout(spec.nchannels, spec.width,
                                             static_cast<int64_t>(yend) - ybegin,
                                             1, format, data.size(), layout)) {
            imageoutput.errorfmt(
                OIIO_BIND_INVALID
                "invalid scanline range or source buffer for bounded write");
            return false;
        }

        // The `image_span` overload of write_scanlines validated the range
        // against [0, height) rather than [y, y + height), so it rejected
        // ranges expressed in image coordinates whenever the data window
        // origin was non-zero ("Invalid scanline range"). Fixed upstream in PR
        // #5531 alongside the read_tiles transposition, first released in
        // 3.1.18.1 and 3.2.1.1; the explicit-stride overload is used here
        // because it is correct on every version.
        return imageoutput.write_scanlines(ybegin, yend, spec.z, format,
                                           data.data(), layout.x_stride,
                                           layout.y_stride);
    });
}

bool
imageoutput_write_tiles_span(ImageOutput& imageoutput, int xbegin, int xend,
                             int ybegin, int yend, int zbegin, int zend,
                             TypeDesc format,
                             const rust::Slice<const uint8_t> data)
{
    return detail::guarded<bool>(imageoutput, "write tiles", [&] {
        const ImageSpec& spec = imageoutput.spec();

        detail::PixelLayout layout;
        if (!imagespec_valid(spec) || spec.tile_width <= 0 || xbegin >= xend
            || ybegin >= yend || zbegin >= zend || xbegin < spec.x
            || xend > static_cast<int64_t>(spec.x) + spec.width
            || ybegin < spec.y
            || yend > static_cast<int64_t>(spec.y) + spec.height
            || zbegin < spec.z
            || zend > static_cast<int64_t>(spec.z) + spec.depth
            || !detail::bounded_pixel_layout(
                spec.nchannels, static_cast<int64_t>(xend) - xbegin,
                static_cast<int64_t>(yend) - ybegin,
                static_cast<int64_t>(zend) - zbegin, format, data.size(),
                layout)) {
            imageoutput.errorfmt(
                OIIO_BIND_INVALID
                "invalid tile range or source buffer for bounded write");
            return false;
        }

        return imageoutput.write_tiles(xbegin, xend, ybegin, yend, zbegin, zend,
                                       format, data.data(), layout.x_stride,
                                       layout.y_stride, layout.z_stride);
    });
}

bool
imageoutput_write_rectangle_span(ImageOutput& imageoutput, int xbegin, int xend,
                                 int ybegin, int yend, int zbegin, int zend,
                                 TypeDesc format,
                                 const rust::Slice<const uint8_t> data)
{
    return detail::guarded<bool>(imageoutput, "write rectangle", [&] {
        const ImageSpec& spec = imageoutput.spec();

        detail::PixelLayout layout;
        if (!imagespec_valid(spec) || xbegin >= xend || ybegin >= yend
            || zbegin >= zend || xbegin < spec.x
            || xend > static_cast<int64_t>(spec.x) + spec.width
            || ybegin < spec.y
            || yend > static_cast<int64_t>(spec.y) + spec.height
            || zbegin < spec.z
            || zend > static_cast<int64_t>(spec.z) + spec.depth
            || !detail::bounded_pixel_layout(
                spec.nchannels, static_cast<int64_t>(xend) - xbegin,
                static_cast<int64_t>(yend) - ybegin,
                static_cast<int64_t>(zend) - zbegin, format, data.size(),
                layout)) {
            imageoutput.errorfmt(
                OIIO_BIND_INVALID
                "invalid rectangle range or source buffer for bounded write");
            return false;
        }

        return imageoutput.write_rectangle(xbegin, xend, ybegin, yend, zbegin,
                                           zend, format, data.data(),
                                           layout.x_stride, layout.y_stride,
                                           layout.z_stride);
    });
}

bool
imageinput_read_native_image_bytes(ImageInput& imageinput, int subimage,
                                   int miplevel, rust::Slice<uint8_t> data,
                                   rust::String& error)
{
    return detail::guarded<bool>(error, "read native image", [&] {
        const ImageSpec spec = imageinput.spec(subimage, miplevel);
        if (spec.format.basetype == OIIO::TypeDesc::UNKNOWN || spec.width <= 0
            || spec.height <= 0 || spec.depth <= 0 || spec.nchannels <= 0) {
            error = rust::String::lossy(
                OIIO_BIND_INVALID
                "read native image: the subimage or mip level does not exist");
            return false;
        }
        if (spec.deep) {
            error = rust::String::lossy(
                OIIO_BIND_UNSUPPORTED
                "read native image: deep images hold samples, not pixels; use "
                "the deep reading API");
            return false;
        }

        const uint64_t pixel_bytes = spec.pixel_bytes(true);
        const uint64_t pixels      = spec.image_pixels();
        if (pixel_bytes == 0 || pixels == 0
            || pixels > std::numeric_limits<uint64_t>::max() / pixel_bytes
            || uint64_t(data.size()) != pixels * pixel_bytes) {
            error = rust::String::lossy(OIIO::Strutil::fmt::format(
                OIIO_BIND_INVALID
                "read native image: the buffer holds {} bytes and the image "
                "needs {}",
                data.size(), pixels * pixel_bytes));
            return false;
        }

        imageinput.geterror(true);
        if (!imageinput.read_image(subimage, miplevel, 0, -1,
                                   OIIO::TypeDesc::UNKNOWN, data.data())) {
            std::string message = imageinput.geterror(true);
            if (message.empty())
                message = "OpenImageIO could not read the image";
            error = rust::String::lossy(message);
            return false;
        }
        return true;
    });
}

bool
imageoutput_write_deep_scanlines(ImageOutput& imageoutput, int ybegin, int yend,
                                 int z, const DeepData& deepdata)
{
    return detail::guarded<bool>(imageoutput, "write deep scanlines", [&] {
        return imageoutput.write_deep_scanlines(ybegin, yend, z, deepdata);
    });
}

bool
imageoutput_write_deep_tiles(ImageOutput& imageoutput, int xbegin, int xend,
                             int ybegin, int yend, int zbegin, int zend,
                             const DeepData& deepdata)
{
    return detail::guarded<bool>(imageoutput, "write deep tiles", [&] {
        return imageoutput.write_deep_tiles(xbegin, xend, ybegin, yend, zbegin,
                                            zend, deepdata);
    });
}

bool
imageoutput_write_deep_image(ImageOutput& imageoutput, const DeepData& deepdata)
{
    return detail::guarded<bool>(imageoutput, "write deep image", [&] {
        return imageoutput.write_deep_image(deepdata);
    });
}

bool
imageoutput_set_thumbnail(ImageOutput& imageoutput, const ImageBuf& thumb)
{
    return detail::guarded<bool>(imageoutput, "store thumbnail", [&] {
        const detail::PixelReads reads(thumb);
        return imageoutput.set_thumbnail(thumb);
    });
}

// ImageOutput::copy_image hands the reader's pixels over in the file's native
// per-channel layout, format TypeDesc::UNKNOWN, whenever the writer supports
// "channelformats" and the reader reports per-channel formats
// (imageoutput.cpp:793-807 at v3.2.3.0). Two shapes of that write wrong
// pixels and report success; both are copied here another way, and every
// other copy is left to OpenImageIO.
//
// The per-channel formats differ. Before 3.1.17.0 and 3.2.0.3 the native path
// is taken anyway (v3.1.12.0 imageoutput.cpp:767), so the writer reads the
// reader's bytes as its own layout. From those releases OpenImageIO reads in
// the reader's single overall format instead (:807), which for an IFF with
// depth is 8 or 16 bits and squeezes the float depth channel through it.
// copy_converted reads every channel as float (double when a channel is a
// 32- or 64-bit integer or a double), which holds each of them, and lets the
// writer convert per channel. That reaches the writer's oiio:dither, if the
// writer's spec asks for it, as the crate's own float writes do.
//
// The writer is tiled and leaves write_tiles to the base class. Of the writers
// that support "channelformats" in 3.1 and 3.2 (OpenEXR, IFF, RLA), OpenEXR
// has its own write_tiles and RLA has no tiles, so this is IFF, whose tiles
// are always 64 x 64. write_image(UNKNOWN) goes through the base write_tiles
// (:261-315), which passes a full tile with the whole image's row stride and
// stages each partial edge tile in a buffer sized format.size() * nchannels
// bytes per pixel, zero for UNKNOWN (:276), passed on with zero strides.
// IffOutput::write_tile (iffoutput.cpp:355-395) hands either to
// to_native_tile, which returns native data untouched only when it is packed
// at the tile's own width (:500-517); otherwise the per-channel branch
// converts from UNKNOWN, which fails, and the tile is written from its
// scratch buffer (:533-549). copy_native_tiles packs each tile itself and
// writes it, so the bytes arrive exactly as read.

static bool
copy_converted(ImageOutput& out, ImageInput& in)
{
    const ImageSpec& inspec = in.spec();
    TypeDesc wide           = OIIO::TypeFloat;
    for (int c = 0; c < inspec.nchannels; ++c) {
        const TypeDesc f = inspec.channelformat(c);
        if (f == OIIO::TypeDesc::DOUBLE || f.basetype == TypeDesc::INT32
            || f.basetype == TypeDesc::UINT32 || f.basetype == TypeDesc::INT64
            || f.basetype == TypeDesc::UINT64)
            wide = OIIO::TypeDesc::DOUBLE;
    }
    const uint64_t values = uint64_t(inspec.image_pixels())
                            * uint64_t(inspec.nchannels);
    if (values == 0 || values > std::numeric_limits<size_t>::max() / wide.size()) {
        out.errorfmt(OIIO_BIND_NO_MEMORY
                     "copy_image: the image is too large to convert in memory");
        return false;
    }
    std::unique_ptr<char[]> pixels(new (std::nothrow)
                                       char[size_t(values) * wide.size()]);
    if (!pixels) {
        out.errorfmt(OIIO_BIND_NO_MEMORY
                     "copy_image: could not allocate {} bytes to convert the "
                     "image",
                     values * wide.size());
        return false;
    }
    if (!in.read_image(in.current_subimage(), in.current_miplevel(), 0,
                       inspec.nchannels, wide, pixels.get())) {
        out.errorfmt("{}", in.geterror());
        return false;
    }
    return out.write_image(wide, pixels.get());
}

static bool
copy_native_tiles(ImageOutput& out, ImageInput& in)
{
    const ImageSpec& spec   = out.spec();
    const OIIO::stride_t pixel    = OIIO::stride_t(spec.pixel_bytes(true));
    const OIIO::stride_t row      = pixel * spec.width;
    const OIIO::stride_t plane    = row * spec.height;
    const int tile_w        = spec.tile_width;
    const int tile_h        = spec.tile_height;
    const int tile_d        = std::max(1, spec.tile_depth);
    const OIIO::imagesize_t bytes = spec.image_bytes(true);
    const OIIO::imagesize_t tile_bytes = OIIO::imagesize_t(pixel) * OIIO::imagesize_t(tile_w)
                                   * OIIO::imagesize_t(tile_h)
                                   * OIIO::imagesize_t(tile_d);
    if (bytes > std::numeric_limits<size_t>::max()
        || tile_bytes > std::numeric_limits<size_t>::max()) {
        out.errorfmt(OIIO_BIND_NO_MEMORY
                     "copy_image: the image is too large to copy in memory");
        return false;
    }
    std::unique_ptr<char[]> pixels(new (std::nothrow) char[size_t(bytes)]);
    std::unique_ptr<char[]> tile(new (std::nothrow) char[size_t(tile_bytes)]);
    if (!pixels || !tile) {
        out.errorfmt(OIIO_BIND_NO_MEMORY
                     "copy_image: could not allocate {} bytes to copy the "
                     "image",
                     bytes + tile_bytes);
        return false;
    }
    if (!in.read_image(in.current_subimage(), in.current_miplevel(), 0,
                       spec.nchannels, TypeDesc::UNKNOWN, pixels.get())) {
        out.errorfmt("{}", in.geterror());
        return false;
    }
    for (int z = 0; z < spec.depth; z += tile_d) {
        for (int y = 0; y < spec.height; y += tile_h) {
            for (int x = 0; x < spec.width; x += tile_w) {
                const int w = std::min(tile_w, spec.width - x);
                const int h = std::min(tile_h, spec.height - y);
                const int d = std::min(tile_d, spec.depth - z);
                // Zeroed as the base write_tiles zeroes its edge buffer.
                std::memset(tile.get(), 0, size_t(tile_bytes));
                OIIO::copy_image(spec.nchannels, w, h, d,
                                 pixels.get() + z * plane + y * row
                                     + x * pixel,
                                 pixel, pixel, row, plane, tile.get(), pixel,
                                 pixel * tile_w, pixel * tile_w * tile_h);
                if (!out.write_tile(spec.x + x, spec.y + y, spec.z + z,
                                    TypeDesc::UNKNOWN, tile.get(), pixel,
                                    pixel * tile_w, pixel * tile_w * tile_h))
                    return false;
            }
        }
    }
    return true;
}

static bool
copy_image_from(ImageOutput& imageoutput, ImageInput* imageinput)
{
    if (!imageinput)
        return imageoutput.copy_image(imageinput);
    const ImageSpec& inspec  = imageinput->spec();
    const ImageSpec& outspec = imageoutput.spec();
    // Deep copies, copies without a native per-channel path, and the copies
    // copy_image refuses or treats as empty stay with OpenImageIO, which
    // decides them before choosing a path (:752-790).
    if (inspec.deep || outspec.deep || inspec.channelformats.empty()
        || !imageoutput.supports("channelformats")
        || inspec.width != outspec.width || inspec.height != outspec.height
        || inspec.depth != outspec.depth
        || inspec.nchannels != outspec.nchannels || !outspec.image_bytes())
        return imageoutput.copy_image(imageinput);

    for (int c = 0; c < inspec.nchannels; ++c)
        if (inspec.channelformat(c) != outspec.channelformat(c))
            return copy_converted(imageoutput, *imageinput);
    if (outspec.tile_width > 0
        && std::string_view(imageoutput.format_name()) != "openexr")
        return copy_native_tiles(imageoutput, *imageinput);
    return imageoutput.copy_image(imageinput);
}

// Every path above that copies pixels reads the source image, so a damaged
// source can throw as it does out of the reads. The reason goes on the writer,
// where the Rust side looks for the message after a `false`.
bool
imageoutput_copy_image(ImageOutput& imageoutput, ImageInput* imageinput)
{
    return detail::guarded<bool>(imageoutput, "copy image", [&] {
        return copy_image_from(imageoutput, imageinput);
    });
}

bool
imageoutput_set_ioproxy(ImageOutput& imageoutput, IOProxy* ioproxy)
{
    return detail::guarded<bool>(imageoutput, "set I/O proxy", [&] {
        return imageoutput.set_ioproxy(ioproxy);
    });
}

bool
imageoutput_has_error(const ImageOutput& imageoutput)
{
    return detail::guarded<bool>(detail::no_channel, "look for an image error",
                                 true, [&] { return imageoutput.has_error(); });
}

rust::String
imageoutput_geterror(const ImageOutput& imageoutput, bool clear)
{
    return detail::guarded_message("fetch image error", [&] {
        // See imageinput_geterror.
        return rust::String::lossy(imageoutput.geterror(clear));
    });
}

void
imageoutput_seterror(ImageOutput& imageoutput, const rust::Str message)
{
    detail::guarded<void>(imageoutput, "record image error", [&] {
        // See imageinput_seterror.
        imageoutput.errorfmt("{}", to_string_view(message));
    });
}

void
imageoutput_set_threads(ImageOutput& imageoutput, int n) noexcept
{
    imageoutput.threads(n);
}

int
imageoutput_threads(const ImageOutput& imageoutput) noexcept
{
    return imageoutput.threads();
}
#pragma endregion

#pragma region Utility Functions
void
shutdown()
{
    detail::guarded<void>(detail::no_channel, "shut down",
                          [&] { OIIO::shutdown(); });
}

int
openimageio_version() noexcept
{
    return OIIO::openimageio_version();
}

int
openimageio_build_version() noexcept
{
    return OIIO_VERSION;
}

bool
has_error()
{
    return detail::guarded<bool>(detail::no_channel, "look for a library error",
                                 true, [&] { return OIIO::has_error(); });
}

rust::String
get_error(bool clear)
{
    return detail::guarded_message("fetch library error", [&] {
        // The message can hold bytes taken from a file, which only the lossy
        // constructor accepts.
        const std::string error = OIIO::geterror(clear);
        return rust::String::lossy(error.data(), error.size());
    });
}

bool
attribute(const rust::Str name, TypeDesc type, rust::Slice<uint8_t> value)
{
    return detail::guarded<bool>(detail::no_channel, "store setting", [&] {
        return OIIO::attribute(std::string_view(name.data(), name.length()),
                               type, value.data());
    });
}

bool
attribute_float(const rust::Str name, float value)
{
    return detail::guarded<bool>(detail::library_error, "store setting", [&] {
        return OIIO::attribute(std::string_view(name.data(), name.length()),
                               value);
    });
}

bool
attribute_int(const rust::Str name, const int value)
{
    return detail::guarded<bool>(detail::library_error, "store setting", [&] {
        return OIIO::attribute(std::string_view(name.data(), name.length()),
                               value);
    });
}

bool
attribute_string(const rust::Str name, const rust::Str value)
{
    return detail::guarded<bool>(detail::library_error, "store setting", [&] {
        // OIIO's string overload wants a TypeString and the address of a C
        // string, so the value has to be null-terminated and must outlive the
        // call. A rust::Str is neither owned nor terminated, hence the copy.
        const std::string owned(value.data(), value.length());
        const char* pointer = owned.c_str();
        return OIIO::attribute(std::string_view(name.data(), name.length()),
                               OIIO::TypeString, &pointer);
    });
}

bool
getattribute(const rust::Str name, const TypeDesc type,
             rust::Slice<uint8_t> value)
{
    return detail::guarded<bool>(detail::no_channel, "get setting", [&] {
        return OIIO::getattribute(std::string_view(name.data(), name.length()),
                                  type, value.data());
    });
}

bool
getattribute_int(const rust::Str name, int& value)
{
    return detail::guarded<bool>(detail::no_channel, "get setting", [&] {
        return OIIO::getattribute(std::string_view(name.data(), name.length()),
                                  value);
    });
}

bool
getattribute_float(const rust::Str name, float& value)
{
    return detail::guarded<bool>(detail::no_channel, "get setting", [&] {
        return OIIO::getattribute(std::string_view(name.data(), name.length()),
                                  value);
    });
}

bool
getattribute_string(const rust::Str name, rust::String& value)
{
    return detail::guarded<bool>(detail::no_channel, "get setting", [&] {
        std::string c_value;
        bool result
            = OIIO::getattribute(std::string_view(name.data(), name.length()),
                                 c_value);
        value = rust::String::lossy(c_value);
        return result;
    });
}

int
get_int_attribute(const rust::Str name, int defaultval)
{
    return detail::guarded<int>(
        detail::no_channel, "get setting", defaultval, [&] {
            return OIIO::get_int_attribute(std::string_view(name.data(),
                                                            name.length()),
                                           defaultval);
        });
}

float
get_float_attribute(const rust::Str name, float defaultval)
{
    return detail::guarded<float>(
        detail::no_channel, "get setting", defaultval, [&] {
            return OIIO::get_float_attribute(std::string_view(name.data(),
                                                              name.length()),
                                             defaultval);
        });
}

rust::String
get_string_attribute(const rust::Str name, const rust::Str defaultval)
{
    return detail::guarded<rust::String>(detail::no_channel, "get setting", [&] {
        std::string c_defaultval(defaultval.data(), defaultval.length());
        const std::string_view c_name(name.data(), name.length());
        if (oiio::plugin_catalog::is_catalogue_list(c_name))
            oiio::plugin_catalog::ensure_complete();
        std::string c_value = OIIO::get_string_attribute(c_name, c_defaultval);
        return rust::String::lossy(c_value);
    });
}

// void
// declare_imageio_format(const rust::Str name,
//                        rust::Fn<ImageInput*(ImageInput*)> input_creator,
//                        const rust::Slice<const rust::Str> input_extensions,
//                        rust::Fn<ImageOutput*(ImageOutput*)> output_creator,
//                        const rust::Slice<const rust::Str> output_extensions,
//                        const rust::Str lib_version)
// {
//     auto c_input_creator = [&](OIIO::ImageInput*) -> OIIO::ImageInput* {
//         return input_creator();
//     };

//     std::vector<const char*> c_input_extensions;
//     c_input_extensions.reserve(input_extensions.size() + 1);
//     std::vector<const char*> c_output_extensions;
//     c_output_extensions.reserve(output_extensions.size() + 1);
//     std::string c_name(name.data(), name.length());
//     std::string c_lib_version(lib_version.data(), lib_version.length());

//     for (auto& ext : input_extensions) {
//         c_input_extensions.push_back(ext.data());
//     }
//     c_input_extensions.push_back(nullptr);

//     for (auto& ext : output_extensions) {
//         c_output_extensions.push_back(ext.data());
//     }
//     c_output_extensions.push_back(nullptr);

//     OIIO::declare_imageio_format(c_name, c_input_creator,
//                                  c_input_extensions.data(),
//                                  (ImageOutput::Creator)(&output_creator),
//                                  c_output_extensions.data(),
//                                  c_lib_version.data());
// }

bool
is_imageio_format_name(const rust::Str name)
{
    return detail::guarded<bool>(detail::no_channel, "look up format", [&] {
        oiio::plugin_catalog::ensure_complete();
        return OIIO::is_imageio_format_name(std::string(name));
    });
}

rust::Vec<ExtensionMapItem>
get_extension_map()
{
    return detail::guarded<rust::Vec<ExtensionMapItem>>(
        detail::no_channel, "list formats", [&] {
            oiio::plugin_catalog::ensure_complete();
            auto map = OIIO::get_extension_map();
            rust::Vec<ExtensionMapItem> result;

            for (auto& item : map) {
                ExtensionMapItem i {};
                rust::Vec<rust::String> values {};

                for (auto& value : item.second) {
                    values.push_back(rust::String::lossy(value));
                }

                i.key   = rust::String::lossy(item.first);
                i.value = values;
                result.push_back(i);
            }

            return result;
        });
}


bool
convert_pixel_values(TypeDesc src_type, rust::Slice<const uint8_t> src,
                     TypeDesc dst_type, rust::Slice<uint8_t> dst)
{
    return detail::guarded<bool>(detail::no_channel, "convert values", [&] {
        return OIIO::convert_pixel_values(src_type, src.data(), dst_type,
                                          dst.data());
    });
}

bool
convert_image(int nchannels, int width, int height, int depth,
              rust::Slice<const uint8_t> src, TypeDesc src_type,
              int64_t src_xstride, int64_t src_ystride, int64_t src_zstride,
              rust::Slice<uint8_t> dst, TypeDesc dst_type, int64_t dst_xstride,
              int64_t dst_ystride, int64_t dst_zstride)
{
    return detail::guarded<bool>(detail::no_channel, "convert pixels", [&] {
        return OIIO::convert_image(nchannels, width, height, depth, src.data(),
                                   src_type, src_xstride, src_ystride,
                                   src_zstride, dst.data(), dst_type,
                                   dst_xstride, dst_ystride, dst_zstride);
    });
}

bool
parallel_convert_image(int nchannels, int width, int height, int depth,
                       rust::Slice<const uint8_t> src, TypeDesc src_type,
                       int64_t src_xstride, int64_t src_ystride,
                       int64_t src_zstride, rust::Slice<uint8_t> dst,
                       TypeDesc dst_type, int64_t dst_xstride,
                       int64_t dst_ystride, int64_t dst_zstride, int nthreads)
{
    return detail::guarded<bool>(detail::no_channel, "convert pixels", [&] {
        return OIIO::parallel_convert_image(nchannels, width, height, depth,
                                            src.data(), src_type, src_xstride,
                                            src_ystride, src_zstride,
                                            dst.data(), dst_type, dst_xstride,
                                            dst_ystride, dst_zstride, nthreads);
    });
}

void
add_dither(int nchannels, int width, int height, int depth, float* data,
           int64_t xstride, int64_t ystride, int64_t zstride,
           float ditheramplitude, int alpha_channel, int z_channel,
           unsigned int ditherseed, int chorigin, int xorigin, int yorigin,
           int zorigin)
{
    detail::guarded<void>(detail::no_channel, "add dither", [&] {
        OIIO::add_dither(nchannels, width, height, depth, data, xstride,
                         ystride, zstride, ditheramplitude, alpha_channel,
                         z_channel, ditherseed, chorigin, xorigin, yorigin,
                         zorigin);
    });
}

void
premult(int nchannels, int width, int height, int depth, int chbegin, int chend,
        TypeDesc datatype, rust::Slice<uint8_t> data, int64_t xstride,
        int64_t ystride, int64_t zstride, int alpha_channel, int z_channel)
{
    detail::guarded<void>(detail::no_channel, "premultiply pixels", [&] {
        OIIO::premult(nchannels, width, height, depth, chbegin, chend, datatype,
                      data.data(), xstride, ystride, zstride, alpha_channel,
                      z_channel);
    });
}

bool
copy_image(int nchannels, int width, int height, int depth,
           rust::Slice<const uint8_t> src, int64_t pixelsize,
           int64_t src_xstride, int64_t src_ystride, int64_t src_zstride,
           rust::Slice<uint8_t> dst, int64_t dst_xstride, int64_t dst_ystride,
           int64_t dst_zstride)
{
    return detail::guarded<bool>(detail::no_channel, "copy pixels", [&] {
        return OIIO::copy_image(nchannels, width, height, depth, src.data(),
                                pixelsize, src_xstride, src_ystride,
                                src_zstride, dst.data(), dst_xstride,
                                dst_ystride, dst_zstride);
    });
}

// OpenImageIO's wrap functions divide by the width and subtract the origin in
// int. Whether they can.
static bool
wrappable(int coord, int origin, int width) noexcept
{
    const int64_t offset = int64_t(coord) - int64_t(origin);
    return width > 0 && offset > std::numeric_limits<int>::min()
           && offset <= std::numeric_limits<int>::max()
           && int64_t(origin) + width <= std::numeric_limits<int>::max();
}

bool
wrap_black(int& coord, int origin, int width) noexcept
{
    return wrappable(coord, origin, width)
           && OIIO::wrap_black(coord, origin, width);
}

bool
wrap_clamp(int& coord, int origin, int width) noexcept
{
    return wrappable(coord, origin, width)
           && OIIO::wrap_clamp(coord, origin, width);
}

bool
wrap_periodic(int& coord, int origin, int width) noexcept
{
    return wrappable(coord, origin, width)
           && OIIO::wrap_periodic(coord, origin, width);
}

bool
wrap_periodic_pow2(int& coord, int origin, int width) noexcept
{
    return wrappable(coord, origin, width) && (width & (width - 1)) == 0
           && OIIO::wrap_periodic_pow2(coord, origin, width);
}

bool
wrap_mirror(int& coord, int origin, int width) noexcept
{
    return wrappable(coord, origin, width)
           && OIIO::wrap_mirror(coord, origin, width);
}

void
debug(const rust::Str message)
{
    detail::guarded<void>(detail::no_channel, "print debug message", [&] {
        // See imageinput_seterror: OIIO::debug takes a string_view but the
        // const char* conversion would scan for a NUL that is not there.
        OIIO::debug(to_string_view(message));
    });
}
#pragma endregion
}  // namespace oiio
