#!/usr/bin/env bash
# Runs the tests against an OpenImageIO built with AddressSanitizer.
#
#   sanitized_oiio.sh build <source> <prefix>   build and install OpenImageIO
#   sanitized_oiio.sh test <prefix>             run the tests against it
#
# A read a few bytes past an image returns the memory beside it, and no other
# job notices. AddressSanitizer does, but only in code compiled with it, which
# is why the library is built here and not taken from a package.
#
# OIIO_CMAKE_ARGS adds options to the build, for dependencies that are not
# installed system-wide.
set -euo pipefail

FLAGS="-fsanitize=address -fno-omit-frame-pointer"

build() {
  local source="$1" prefix="$2" work
  work=$(mktemp -d)
  # The formats come from what is installed. The rest is off because the crate
  # does not reach it and it takes time to build.
  # shellcheck disable=SC2086
  cmake -G Ninja -S "$source" -B "$work" \
    -DCMAKE_BUILD_TYPE=RelWithDebInfo \
    -DCMAKE_CXX_FLAGS="$FLAGS -O1" \
    -DCMAKE_SHARED_LINKER_FLAGS=-fsanitize=address \
    -DCMAKE_EXE_LINKER_FLAGS=-fsanitize=address \
    -DCMAKE_INSTALL_PREFIX="$prefix" -DCMAKE_INSTALL_LIBDIR=lib \
    -DBUILD_TESTING=OFF -DOIIO_BUILD_TESTS=OFF -DOIIO_BUILD_TOOLS=OFF \
    -DBUILD_DOCS=OFF -DINSTALL_DOCS=OFF -DINSTALL_FONTS=OFF \
    -DUSE_PYTHON=OFF -DUSE_QT=OFF -DENABLE_IV=OFF \
    -DOIIO_INTERNALIZE_FMT=OFF -DSTOP_ON_WARNING=OFF \
    ${OIIO_CMAKE_ARGS:-}
  cmake --build "$work" --target install -j "${JOBS:-$(nproc)}"
  rm -rf "$work"
}

run_tests() {
  local prefix="$1" library="$1/lib/libOpenImageIO.so" runtime calls
  runtime=$(gcc -print-file-name=libasan.so)

  # A library without the checks would pass everything.
  calls=$(nm -D --undefined-only "$library" | grep -c __asan_report || true)
  if [ "$calls" -eq 0 ]; then
    echo "$library was not built with AddressSanitizer" >&2
    exit 1
  fi

  export OIIO_ROOT="$prefix"
  export CXXFLAGS="$FLAGS -g ${CXXFLAGS:-}"
  export RUSTFLAGS="-C link-arg=-fsanitize=address -C link-arg=-lasan ${RUSTFLAGS:-}"
  export LD_LIBRARY_PATH="$prefix/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
  # Every probe for a block that cannot be had takes real memory for the
  # sanitizer's own records, an eighth of the block, so a large one is refused
  # at once.
  export ASAN_OPTIONS="detect_leaks=0:allocator_may_return_null=1:max_allocation_size_mb=1024"
  # The runtime has to be loaded before anything else.
  export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="env LD_PRELOAD=$runtime"

  # Left out: the tests that run the process out of memory, or ask for a block
  # no machine has. The sanitizer ends the process where the library throws.
  local -a tests=()
  local file name
  for file in tests/*.rs oiio-sys/tests/*.rs; do
    name=$(basename "$file" .rs)
    case "$name" in exception_*) ;; *) tests+=(--test "$name") ;; esac
  done
  cargo test --workspace --release --locked --no-fail-fast --lib "${tests[@]}" -- \
    --skip a_spec_too_large_to_allocate_is_an_error_not_an_abort \
    --skip a_deep_sample_count_too_large_is_an_error_not_an_abort \
    --test-threads "${TEST_THREADS:-2}"
}

case "${1:-}" in
  build) build "$2" "$3" ;;
  test) run_tests "$2" ;;
  *) sed -n '2,5p' "$0" >&2; exit 2 ;;
esac
