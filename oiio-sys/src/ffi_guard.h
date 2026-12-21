#pragma once

// The boundary between C++ exceptions and Rust.
//
// cxx generates a `noexcept` wrapper around every bridge function that is not
// declared to return `Result`, so an exception that leaves such a shim is
// std::terminate and ends the process. Each shim is therefore one of three:
//
//   - its body is a single call to `guarded` or `guarded_message` below;
//   - it is declared `noexcept`, because nothing in it can throw;
//   - it returns `Result` in the bridge, and cxx catches std::exception for it.
//
// .github/ci/check_shim_guards.py checks this against the bridge
// declarations. A `noexcept` shim calls nothing that allocates, formats, locks
// or reads a file.
//
// A guard sees only what reaches the calling thread:
//
//   - OpenImageIO's thread pool runs each task in a std::packaged_task and
//     waits on the futures without calling get() (thread.h:641-675 and
//     thread.cpp:487-582 at v3.2.3.0), so an exception in a pool thread is
//     dropped and the call returns normally. parallel_image hands every chunk
//     to the pool once a region is large enough to split, 1024 pixels by
//     default, so an ImageBufAlgo function can return true having left pixels
//     unwritten.
//   - A throw out of a chunk the calling thread runs itself leaves a
//     thread-local depth counter raised (parallel_for_chunked_id in
//     thread.cpp), and later parallel work submitted from that thread runs on
//     that thread alone.
//   - A tile whose read throws stays in the ImageCache with no pixels
//     (add_tile_to_cache and find_tile in libtexture). The next lookup of it
//     dereferences null from the same thread and waits forever from another.
//
// Nor does it cover a failed assertion, a stack overflow, an unchecked malloc
// inside OpenImageIO, a throw in a destructor, or Rust's own allocator, which
// aborts.

#include <OpenImageIO/imageio.h>
#include <OpenImageIO/strutil.h>
#include <rust/cxx.h>

#include <cstddef>
#include <exception>
#include <type_traits>
#include <utility>

namespace oiio::detail {

// "operation: reason" in a fixed buffer, cut short if it does not fit. The
// handler building it is most often there because memory ran out, so it must
// not allocate.
class FailureText {
public:
    FailureText(const char* operation, const char* reason) noexcept
    {
        append(operation);
        append(": ");
        append(reason != nullptr && *reason != '\0'
                   ? reason
                   : "OpenImageIO raised an exception");
    }

    const char* data() const noexcept { return m_text; }
    std::size_t size() const noexcept { return m_size; }

private:
    void append(const char* text) noexcept
    {
        while (*text != '\0' && m_size < sizeof(m_text))
            m_text[m_size++] = *text++;
    }

    char m_text[512];
    std::size_t m_size = 0;
};

// Where a failure is recorded, besides the value returned.
//
// A `rust::String& error` parameter. The lossy conversion is noexcept, and
// accepts text cut in the middle of a character.
inline void
record_failure(rust::String& error, const FailureText& text) noexcept
{
    error = rust::String::lossy(text.data(), text.size());
}

// An object with errorfmt: ImageBuf, ImageInput or ImageOutput. errorfmt
// allocates and can throw in turn; the failure is then reported without a
// message.
template<typename Object>
auto
record_failure(const Object& object, const FailureText& text) noexcept
    -> decltype(object.errorfmt("{}", OIIO::string_view()), void())
{
    try {
        object.errorfmt("{}", OIIO::string_view(text.data(), text.size()));
    } catch (...) {
    }
}

// The calling thread's OIIO::geterror(), for a null pointer whose reason the
// caller looks up there.
struct LibraryError {};
inline constexpr LibraryError library_error {};

inline void
record_failure(LibraryError, const FailureText& text) noexcept
{
    try {
        OIIO::errorfmt("{}", OIIO::string_view(text.data(), text.size()));
    } catch (...) {
    }
}

// Nowhere. The value returned is all the caller sees.
struct NoChannel {};
inline constexpr NoChannel no_channel {};

inline void
record_failure(NoChannel, const FailureText&) noexcept
{
}

// An `error` parameter reports this call, so a message left from an earlier
// one is dropped first. Every other channel accumulates.
inline void
begin_call(rust::String& error) noexcept
{
    error = rust::String();
}

template<typename Channel>
void
begin_call(const Channel&) noexcept
{
}

// Run `body` and return what it returns. If it throws, record the reason in
// `channel` and return `fallback`, which must be a value the caller takes for
// a failure wherever the return type has one.
template<typename Channel, typename Body>
std::invoke_result_t<Body&>
guarded(Channel&& channel, const char* operation,
        std::enable_if_t<!std::is_void_v<std::invoke_result_t<Body&>>,
                         std::invoke_result_t<Body&>>
            fallback,
        Body&& body) noexcept
{
    begin_call(channel);
    try {
        return body();
    } catch (const std::exception& exception) {
        record_failure(channel, FailureText(operation, exception.what()));
    } catch (...) {
        record_failure(channel,
                       FailureText(operation,
                                   "OpenImageIO raised an unrecognised "
                                   "exception"));
    }
    return std::forward<std::invoke_result_t<Body&>>(fallback);
}

// The same with the return type's empty value for a fallback: false, zero, a
// null pointer, an empty string, vector or slice.
template<typename Channel, typename Body>
std::invoke_result_t<Body&>
guarded(Channel&& channel, const char* operation, Body&& body) noexcept
{
    using Result = std::invoke_result_t<Body&>;
    if constexpr (std::is_void_v<Result>) {
        const auto run = [&body]() {
            body();
            return true;
        };
        guarded(channel, operation, false, run);
    } else {
        static_assert(!std::is_reference_v<Result>,
                      "a shim returning a reference names its fallback");
        return guarded(channel, operation, Result(),
                       std::forward<Body>(body));
    }
}

// For a shim whose returned string is itself an error message. An empty one
// means that nothing went wrong, so a failure to fetch it returns its own
// reason instead.
template<typename Body>
rust::String
guarded_message(const char* operation, Body&& body) noexcept
{
    rust::String message;
    guarded(message, operation, [&message, &body]() { message = body(); });
    return message;
}

}  // namespace oiio::detail
