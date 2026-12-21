#include "ffi_filesystem.h"
#include "ffi_guard.h"

#include <cstring>
#include <string>

namespace oiio {

std::unique_ptr<IOProxy>
ioproxy_memreader_new(rust::Slice<const uint8_t> data)
{
    return detail::guarded<std::unique_ptr<IOProxy>>(
        detail::no_channel, "create memory reader", [&] {
            // IOMemReader borrows the buffer; the caller keeps it alive.
            return std::make_unique<OIIO::Filesystem::IOMemReader>(data.data(),
                                                                   data.size());
        });
}

std::unique_ptr<IOProxy>
ioproxy_vecoutput_new()
{
    return detail::guarded<std::unique_ptr<IOProxy>>(
        detail::no_channel, "create memory writer", [&] {
            // The default constructor gives the proxy its own buffer.
            return std::make_unique<OIIO::Filesystem::IOVecOutput>();
        });
}

rust::Vec<uint8_t>
ioproxy_vecoutput_bytes(const IOProxy& proxy)
{
    return detail::guarded<rust::Vec<uint8_t>>(
        detail::no_channel, "copy written bytes", [&] {
            rust::Vec<uint8_t> bytes;
            const auto* output
                = dynamic_cast<const OIIO::Filesystem::IOVecOutput*>(&proxy);
            if (output == nullptr)
                return bytes;

            const std::vector<unsigned char>& buffer = output->buffer();
            bytes.reserve(buffer.size());
            for (unsigned char byte : buffer)
                bytes.push_back(byte);
            return bytes;
        });
}

rust::Str
ioproxy_proxytype(const IOProxy& proxy)
{
    return detail::guarded<rust::Str>(
        detail::no_channel, "name proxy type", [&] {
            const char* type = proxy.proxytype();
            if (type == nullptr)
                return rust::Str();
            return rust::Str(type, std::char_traits<char>::length(type));
        });
}

uint64_t
ioproxy_size(const IOProxy& proxy)
{
    return detail::guarded<uint64_t>(
        detail::no_channel, "read proxy size",
        [&] { return static_cast<uint64_t>(proxy.size()); });
}

void
ioproxy_close(IOProxy& proxy)
{
    detail::guarded<void>(detail::no_channel, "close proxy",
                          [&] { proxy.close(); });
}

}  // namespace oiio
