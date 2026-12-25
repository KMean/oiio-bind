#include "ffi_color.h"
#include "ffi_guard.h"

#include <string>

namespace oiio {
namespace {
// A copy, because ColorConfig hands names to OpenColorIO through
// c_str(string_view), which looks for a terminator one byte past the end
// (strutil.cpp:152 at v3.2.3.0). Rust text has none, and that byte can lie
// outside its allocation.
inline std::string
to_string(const rust::Str text)
{
    return std::string(text.data(), text.size());
}

// Names come back as const char*, which may be null when an index or role is
// unknown. Empty is the honest answer for those.
inline rust::String
to_rust_string(const char* text)
{
    if (text == nullptr)
        return rust::String();
    return rust::String::lossy(text, std::char_traits<char>::length(text));
}
}  // namespace

// A null configuration is the failure; ColorConfig has no way to be handed a
// message.
std::unique_ptr<ColorConfig>
colorconfig_default()
{
    return detail::guarded<std::unique_ptr<ColorConfig>>(
        detail::no_channel, "open colour configuration",
        [&] { return std::make_unique<ColorConfig>(); });
}

std::unique_ptr<ColorConfig>
colorconfig_from_file(const rust::Str filename)
{
    return detail::guarded<std::unique_ptr<ColorConfig>>(
        detail::no_channel, "open colour configuration", [&] {
            return std::make_unique<ColorConfig>(
                std::string(filename.data(), filename.size()));
        });
}

bool
colorconfig_supports_opencolorio() noexcept
{
    return OIIO::ColorConfig::supportsOpenColorIO();
}

rust::String
colorconfig_name(const ColorConfig& config)
{
    return detail::guarded<rust::String>(
        detail::no_channel, "name colour configuration", [&] {
            const std::string name = config.configname();
            return rust::String::lossy(name.data(), name.size());
        });
}

// From 3.2.2.0 OpenImageIO loads the configuration in the first call that
// needs it, which is this one when the safe crate opens it.
rust::String
colorconfig_geterror(const ColorConfig& config)
{
    return detail::guarded_message("load colour configuration", [&] {
        const std::string error = config.geterror(true);
        return rust::String::lossy(error.data(), error.size());
    });
}

// A lookup that throws answers -1, as for a name that is not there.
int
colorconfig_color_space_index(const ColorConfig& config, rust::Str name)
{
    // Exactly the resolution a conversion performs, so the two agree by
    // construction: getColorSpaceIndex matches case-insensitively with
    // Strutil::iequals and falls back to equivalent() for aliases — and
    // equivalent() runs both names through ColorConfig::resolve, which also
    // accepts defined roles like "scene_linear" (color.h documents resolve
    // as taking "a color space, an alias, a role"). So a defined role
    // matches here too, just as it does in colorconvert. Comparing against
    // the enumerated names instead rejected every alias, every casing
    // difference, and every role that colorconvert accepts.
    return detail::guarded<int>(
        detail::no_channel, "find colour space", -1, [&] {
            return config.getColorSpaceIndex(to_string(name));
        });
}

// A list that cannot be read comes back empty, never cut short.
rust::Vec<rust::String>
colorconfig_color_space_names(const ColorConfig& config)
{
    return detail::guarded<rust::Vec<rust::String>>(
        detail::no_channel, "list colour spaces", [&] {
            rust::Vec<rust::String> names;
            const int count = config.getNumColorSpaces();
            for (int index = 0; index < count; ++index)
                names.push_back(
                    to_rust_string(config.getColorSpaceNameByIndex(index)));
            return names;
        });
}

rust::Vec<rust::String>
colorconfig_role_names(const ColorConfig& config)
{
    return detail::guarded<rust::Vec<rust::String>>(
        detail::no_channel, "list colour roles", [&] {
            rust::Vec<rust::String> names;
            const int count = config.getNumRoles();
            for (int index = 0; index < count; ++index)
                names.push_back(to_rust_string(config.getRoleByIndex(index)));
            return names;
        });
}

rust::String
colorconfig_color_space_for_role(const ColorConfig& config, const rust::Str role)
{
    return detail::guarded<rust::String>(
        detail::no_channel, "resolve colour role", [&] {
            return to_rust_string(
                config.getColorSpaceNameByRole(to_string(role)));
        });
}

}  // namespace oiio
