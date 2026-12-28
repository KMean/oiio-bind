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
// Only the lambda runs inside the try block. The arguments of the call are
// evaluated before it and the value returned is converted after it, so no
// argument may be able to throw, and the call names the shim's own return
// type: `detail::guarded<rust::Str>(...)`.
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
//   - A tile whose read throws stays in the ImageCache and is never marked
//     ready (ImageCacheTile::read and find_tile in libtexture). While it is
//     one of the thread's two latest tiles, find_tile hands it out unchecked:
//     the next read dereferences null if the tile's own allocation threw, and
//     succeeds with uninitialised pixels if the file reader did. Any other
//     lookup of it waits forever. The cache and texture shims therefore refuse
//     a cache once an exception came out of a call that may read tiles
//     (ffi_imagecache.h).
//   - An ImageBuf whose file read throws can go on calling its pixels valid,
//     and one whose deep image could not be allocated reports it all the same.
//     A shim that may read or replace one declares detail::PixelReads first,
//     and one that hands it to the pool detail::ReadFirst
//     (ffi_pixel_read_guard.h).
//
// Nor does it cover a failed assertion, a stack overflow, an unchecked malloc
// inside OpenImageIO, an OpenImageIO function that is itself noexcept, a throw
// in a destructor, or Rust's own allocator, which aborts. A `rust::String`
// allocates with it, so a failure whose reason goes into one still ends the
// process when not even that much memory is left.

#include "ffi_failure.h"

#include <OpenImageIO/imageio.h>
#include <OpenImageIO/strutil.h>
#include <rust/cxx.h>

#include <cstddef>
#include <exception>
#include <new>
#include <type_traits>
#include <utility>

// Keeps the handler out of the shims, so that a call that succeeds stays cheap.
#if defined(_MSC_VER)
#    define OIIO_BIND_COLD __declspec(noinline)
#else
#    define OIIO_BIND_COLD __attribute__((noinline, cold))
#endif

namespace oiio::detail {

// "operation: reason", after the mark of its kind if it has one, in a fixed buffer, cut short if it does not fit. The
// handler building it is most often there because memory ran out, so the text
// is built without allocating. Storing it is up to the channel.
class FailureText {
public:
    FailureText(const char* operation, const char* reason,
                const char* mark = "") noexcept
    {
        append(mark);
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
// A `rust::String& error` parameter. The lossy conversion does not throw, and
// accepts text cut in the middle of a character.
inline void
record_failure(rust::String& error, const FailureText& text) noexcept
{
    error = rust::String::lossy(text.data(), text.size());
}

// An object with errorfmt: ImageBuf, ImageInput or ImageOutput. errorfmt
// allocates and can throw in turn; the failure is then reported without a
// message. ImageCache and TextureSystem have no way to be handed an error, so
// neither compiles as a channel.
//
// A shim returning nothing leaves the reason here and nowhere else, so its safe
// caller looks for it after the call.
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

template<typename Channel>
OIIO_BIND_COLD void
report(Channel& channel, const char* operation, const char* reason,
       const char* mark = "") noexcept
{
    record_failure(channel, FailureText(operation, reason, mark));
}

// Refuse a lambda whose result does not become a `Result` safely. The
// constructors of rust::Str and rust::String from C++ text throw on invalid
// UTF-8 and end the process on a null pointer, and a reference to a copy
// dangles.
template<typename Result, typename Body>
constexpr void
check_result() noexcept
{
    using Returned = std::invoke_result_t<Body&>;
    if constexpr (std::is_reference_v<Result> || std::is_void_v<Result>
                  || std::is_void_v<Returned>) {
        static_assert(std::is_same_v<Returned, Result>,
                      "the lambda does not return the shim's type; for a "
                      "reference, declare it: [&]() -> const T& { ... }");
    } else {
        static_assert(std::is_same_v<Returned, Result>
                          || std::is_nothrow_constructible_v<Result, Returned>,
                      "the lambda's result needs a conversion that can throw; "
                      "build the shim's return type inside the lambda");
    }
}

// Run `body`, or `otherwise` if it throws.
template<typename Result, typename Channel, typename Otherwise, typename Body>
Result
attempt(Channel& channel, const char* operation, const Otherwise& otherwise,
        Body& body) noexcept
{
    check_result<Result, Body>();
    begin_call(channel);
    try {
        return body();
    } catch (const std::bad_alloc& exception) {
        report(channel, operation, exception.what(), OIIO_BIND_NO_MEMORY);
    } catch (const std::exception& exception) {
        report(channel, operation, exception.what());
    } catch (...) {
        report(channel, operation,
               "OpenImageIO raised an unrecognised exception");
    }
    return otherwise();
}

// Run `body` and return what it returns, as the shim's return type `Result`.
// If it throws, record the reason in `channel` and return `fallback`, which
// must be a value the caller takes for a failure wherever the type has one.
template<typename Result, typename Channel, typename Fallback, typename Body>
Result
guarded(Channel&& channel, const char* operation, Fallback&& fallback,
        Body&& body) noexcept
{
    static_assert(!std::is_reference_v<Result>
                      || std::is_lvalue_reference_v<Fallback>,
                  "the fallback of a reference has static storage");
    static_assert(std::is_nothrow_constructible_v<Result, Fallback>,
                  "the fallback needs a conversion that can throw");
    return attempt<Result>(
        channel, operation,
        [&fallback]() -> Result {
            return static_cast<Result>(std::forward<Fallback>(fallback));
        },
        body);
}

// The same with the return type's empty value for a fallback: false, zero, a
// null pointer, an empty string, vector or slice.
template<typename Result, typename Channel, typename Body>
Result
guarded(Channel&& channel, const char* operation, Body&& body) noexcept
{
    static_assert(!std::is_reference_v<Result>,
                  "a shim returning a reference names its fallback");
    static_assert(std::is_void_v<Result>
                      || std::is_nothrow_default_constructible_v<Result>,
                  "the empty value can throw; name a fallback");
    return attempt<Result>(
        channel, operation, []() -> Result { return Result(); }, body);
}

// For a shim whose returned string is itself an error message. An empty one
// means that nothing went wrong, so a failure to fetch it returns its own
// reason instead.
template<typename Body>
rust::String
guarded_message(const char* operation, Body&& body) noexcept
{
    rust::String failure;
    return attempt<rust::String>(
        failure, operation, [&failure]() { return std::move(failure); }, body);
}

}  // namespace oiio::detail
