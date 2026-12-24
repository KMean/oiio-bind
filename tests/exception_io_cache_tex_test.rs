//! Exceptions in the reader, writer, image cache and texture shims come back
//! as errors, and an image cache that one went through refuses later reads
//! instead of handing out the tile it left behind.
//!
//! As in `exception_boundary_test`, each child process limits its own memory
//! and then makes a call that needs more than is left.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use common::child::{is_alone, limit_memory, run_alone};
use common::ScratchDir;
use oiio::{
    config, Derivatives, Error, ImageBuf, ImageCache, ImageInput, ImageOutput, ImageSpec,
    PixelFormat, Roi, TextureOptions, TextureSystem,
};

const MIB: usize = 1 << 20;

/// What a refused call says, on whichever path carries the reason.
const REFUSED: &str = "left the image cache unusable";

/// A TIFF of one tile, `size` pixels a side with 4 bytes each.
fn write_single_tile(scratch: &ScratchDir, name: &str, size: u32) -> PathBuf {
    let path = scratch.file(name);
    let spec = ImageSpec::new(size, size, 4, PixelFormat::U8)
        .and_then(|spec| spec.with_tile_size([size, size, 1]))
        .unwrap();
    let mut output = ImageOutput::create(&path, &spec).unwrap();
    let bytes = size as usize * size as usize * 4;
    output.write_image(&vec![200_u8; bytes]).unwrap();
    output.close().unwrap();
    path
}

fn pixel_roi(x: i32) -> Roi {
    Roi::new(x..x + 1, 0..1, 0..1, 0..4).unwrap()
}

/// One read of `path` from another thread. A cache that hands out the
/// unfinished tile makes that thread wait for good, so the wait has an end.
fn read_elsewhere(cache: &Arc<ImageCache>, path: &Path) -> Result<(), String> {
    let (sender, receiver) = mpsc::channel();
    let (cache, path) = (Arc::clone(cache), path.to_path_buf());
    let reader = std::thread::spawn(move || {
        let mut pixel = [0_u8; 4];
        let result = cache.get_pixels_into(&path, pixel_roi(9), &mut pixel);
        let _ = sender.send(result.map_err(|error| error.to_string()));
    });
    let result = receiver
        .recv_timeout(Duration::from_secs(60))
        .expect("a read of the failed cache did not come back");
    reader.join().unwrap();
    result
}

/// The one tile takes 256 MiB in the cache and as much again in the reader.
fn read_through_a_cache(headroom: usize) {
    let scratch = ScratchDir::new("exceptioncache");
    let large = write_single_tile(&scratch, "large.tif", 8192);
    let small = write_single_tile(&scratch, "small.tif", 16);
    let cache = Arc::new(ImageCache::new().unwrap());
    let handle = cache.handle(&large).unwrap();
    let mut pixel = [0_u8; 4];
    cache
        .get_pixels_into(&small, pixel_roi(0), &mut pixel)
        .unwrap();

    if !limit_memory(headroom) {
        return;
    }
    let error = cache
        .get_pixels_into(&large, pixel_roi(0), &mut pixel)
        .expect_err("a tile with no room to be read was read");
    assert!(
        error.to_string().contains("read tiles: "),
        "the exception's reason is missing: {error}"
    );

    // The tile is still in the cache without its pixels.
    let error = handle
        .get_pixels_into(pixel_roi(1), &mut pixel)
        .expect_err("the unfinished tile was read by handle");
    assert!(error.to_string().contains(REFUSED), "{error}");
    let error = cache
        .get_pixels_into(&large, pixel_roi(2), &mut pixel)
        .expect_err("the unfinished tile was read by name");
    assert!(error.to_string().contains(REFUSED), "{error}");
    let error = cache
        .tile(&large, 0, 0, [0, 0, 0], 0..4)
        .map(|_| ())
        .expect_err("the unfinished tile was borrowed");
    assert!(error.to_string().contains(REFUSED), "{error}");
    let error =
        read_elsewhere(&cache, &large).expect_err("another thread read the unfinished tile");
    assert!(error.contains(REFUSED), "{error}");

    // The bins of the cache may be locked, so other files are refused too,
    // and a query says why rather than that the file is missing.
    let error = cache
        .get_pixels_into(&small, pixel_roi(0), &mut pixel)
        .expect_err("the failed cache read another file");
    assert!(error.to_string().contains(REFUSED), "{error}");
    let error = cache
        .exists(&small)
        .expect_err("the failed cache answered a query");
    assert!(error.to_string().contains(REFUSED), "{error}");
    let error = cache
        .handle(&small)
        .map(drop)
        .expect_err("the failed cache gave out a handle");
    assert!(error.to_string().contains(REFUSED), "{error}");
    let error = cache
        .thread_state()
        .map(drop)
        .expect_err("the failed cache gave out per-thread state");
    assert!(error.to_string().contains(REFUSED), "{error}");

    // Another cache is unaffected, before and after the failed one goes.
    for cache in [Some(cache), None] {
        let other = ImageCache::new().unwrap();
        other
            .get_pixels_into(&small, pixel_roi(3), &mut pixel)
            .unwrap();
        assert_eq!(pixel, [200; 4]);
        pixel = [0; 4];
        drop(cache);
    }
}

/// Not enough for the tile in the cache.
#[test]
fn child_cache_tile() {
    if is_alone() {
        read_through_a_cache(200 * MIB);
    }
}

#[test]
fn a_cache_tile_that_cannot_be_allocated_is_an_error_every_time() {
    if !is_alone() {
        run_alone("child_cache_tile");
    }
}

/// Enough for the tile in the cache, and not for the reader that fills it.
#[test]
fn child_cache_tile_reader() {
    if is_alone() {
        read_through_a_cache(420 * MIB);
    }
}

#[test]
fn a_cache_tile_whose_reader_throws_is_an_error_every_time() {
    if !is_alone() {
        run_alone("child_cache_tile_reader");
    }
}

#[test]
fn child_texture_lookup() {
    if !is_alone() {
        return;
    }
    let scratch = ScratchDir::new("exceptiontexture");
    let large = write_single_tile(&scratch, "large.tif", 8192);
    let small = write_single_tile(&scratch, "small.tif", 16);
    let mut textures = TextureSystem::new().unwrap();
    for tile in ["1001", "1002"] {
        write_single_tile(&scratch, &format!("set.{tile}.tif"), 16);
    }
    let set = scratch.file("set.<UDIM>.tif");
    let handle = textures.handle(&large).unwrap();
    // With a missing color, a lookup that hid the exception would succeed.
    let options = TextureOptions::default().with_missing_color(Some(vec![0.25; 4]));
    let point = Derivatives::point();
    let mut texel = [0.0_f32; 4];
    textures
        .texture(&small, &options, 0.5, 0.5, point, &mut texel)
        .unwrap();

    if !limit_memory(200 * MIB) {
        return;
    }
    let error = textures
        .texture(&large, &options, 0.5, 0.5, point, &mut texel)
        .expect_err("a texture with no room to be read was sampled");
    assert!(
        error.to_string().contains("sample texture: "),
        "the exception's reason is missing: {error}"
    );

    let error = textures
        .texture(&large, &options, 0.5, 0.5, point, &mut texel)
        .expect_err("the unfinished tile was sampled by name");
    assert!(error.to_string().contains(REFUSED), "{error}");
    let error = handle
        .texture(&options, 0.5, 0.5, point, &mut texel)
        .expect_err("the unfinished tile was sampled by handle");
    assert!(error.to_string().contains(REFUSED), "{error}");
    let queries = [
        ("resolution", textures.resolution(&small).map(drop)),
        ("is_udim", textures.is_udim(&set).map(drop)),
        (
            "resolve_udim",
            textures.resolve_udim(&set, 0.5, 0.5).map(drop),
        ),
        ("inventory_udim", textures.inventory_udim(&set).map(drop)),
        ("handle", textures.handle(&small).map(drop)),
    ];
    for (query, result) in queries {
        let error = result.expect_err(query);
        assert!(error.to_string().contains(REFUSED), "{query}: {error}");
    }

    let other = TextureSystem::new().unwrap();
    assert_eq!(other.resolution(&small).unwrap(), [16, 16]);
    assert!(other.is_udim(&set).unwrap());
    let error = textures.invalidate(&small, true).unwrap_err();
    assert!(error.to_string().contains(REFUSED), "{error}");
}

#[test]
fn a_texture_that_cannot_be_read_is_an_error_every_time() {
    if !is_alone() {
        run_alone("child_texture_lookup");
    }
}

/// A file that is refused by an exception while it is opened, and not while a
/// tile of it is read. The PNM reader opens a file by reading all of it, here
/// 48 MiB. Since 3.2.3.0 that leaves nothing behind in the cache.
#[test]
fn child_cached_open() {
    if !is_alone() {
        return;
    }
    let scratch = ScratchDir::new("exceptionopen");
    let large = scratch.file("large.ppm");
    let spec = ImageSpec::new(4096, 4096, 3, PixelFormat::U8).unwrap();
    common::write_image(&large, &spec, &vec![200_u8; 48 * MIB]).unwrap();
    let small = write_single_tile(&scratch, "small.tif", 16);
    let survives = common::released_on_3_2_from(3);
    let cache = Arc::new(ImageCache::new().unwrap());
    let textures = TextureSystem::new().unwrap();
    let options = TextureOptions::default();
    let point = Derivatives::point();
    let mut texel = [0.0_f32; 4];
    if !limit_memory(16 * MIB) {
        return;
    }

    type Query<'a> = (&'a str, Box<dyn Fn() -> oiio::Result<()> + 'a>);
    let queries: Vec<Query> = vec![
        ("exists", Box::new(|| cache.exists(&large).map(drop))),
        (
            "image_spec",
            Box::new(|| cache.image_spec(&large).map(drop)),
        ),
        ("handle", Box::new(|| cache.handle(&large).map(drop))),
        (
            "resolution",
            Box::new(|| textures.resolution(&large).map(drop)),
        ),
        (
            "texture handle",
            Box::new(|| textures.handle(&large).map(drop)),
        ),
    ];
    for (name, query) in &queries {
        for turn in 0..2 {
            let error = query().expect_err(name).to_string();
            let expected = if survives || (turn == 0 && ["exists", "resolution"].contains(name)) {
                "alloc"
            } else {
                REFUSED
            };
            assert!(error.contains(expected), "{name}: {error}");
        }
    }
    let error = textures
        .texture(&large, &options, 0.5, 0.5, point, &mut texel)
        .unwrap_err()
        .to_string();
    if !survives {
        assert!(error.contains(REFUSED), "{error}");
        return;
    }
    assert!(error.contains("alloc"), "{error}");

    // Both go on, on every thread.
    read_elsewhere(&cache, &small).unwrap();
    assert!(cache.exists(&small).unwrap());
    textures
        .texture(&small, &options, 0.5, 0.5, point, &mut texel)
        .unwrap();
    assert_eq!(textures.resolution(&small).unwrap(), [16, 16]);
}

#[test]
fn a_file_that_cannot_be_opened_leaves_the_cache_in_use() {
    if !is_alone() {
        run_alone("child_cached_open");
    }
}

/// A thread keeps its last answer to whether a cache is refused, for as long
/// as nothing changed.
#[test]
fn child_second_cache_fails() {
    if !is_alone() {
        return;
    }
    let scratch = ScratchDir::new("exceptiontwocaches");
    let large = write_single_tile(&scratch, "large.tif", 8192);
    let small = write_single_tile(&scratch, "small.tif", 16);
    let caches = [(); 2].map(|()| Arc::new(ImageCache::new().unwrap()));
    let mut pixel = [0_u8; 4];
    if !limit_memory(200 * MIB) {
        return;
    }
    let break_cache = |cache: &Arc<ImageCache>| {
        let (cache, large) = (Arc::clone(cache), large.clone());
        std::thread::spawn(move || {
            cache
                .get_pixels_into(&large, pixel_roi(0), &mut [0_u8; 4])
                .unwrap_err();
        })
        .join()
        .unwrap();
    };
    break_cache(&caches[0]);
    for _ in 0..3 {
        caches[1]
            .get_pixels_into(&small, pixel_roi(0), &mut pixel)
            .unwrap();
    }
    break_cache(&caches[1]);
    let error = caches[1]
        .get_pixels_into(&small, pixel_roi(0), &mut pixel)
        .expect_err("a cache that failed on another thread was read");
    assert!(error.to_string().contains(REFUSED), "{error}");

    // One made since may have the address of one that is gone.
    drop(caches);
    for _ in 0..8 {
        let cache = ImageCache::new().unwrap();
        cache
            .get_pixels_into(&small, pixel_roi(0), &mut pixel)
            .unwrap();
    }
}

#[test]
fn a_cache_that_fails_on_another_thread_is_refused_on_this_one() {
    if !is_alone() {
        run_alone("child_second_cache_fails");
    }
}

/// The check of a UDIM pattern takes copies of it, and these do not fit. The
/// name never gets as far as the texture system, which goes on.
#[test]
fn child_long_texture_names() {
    if !is_alone() {
        return;
    }
    let scratch = ScratchDir::new("exceptionlongname");
    let small = write_single_tile(&scratch, "small.tif", 16);
    let textures = TextureSystem::new().unwrap();
    let name = "a".repeat(256 * MIB);
    let long = Path::new(&name);
    if !limit_memory(64 * MIB) {
        return;
    }
    let results = [
        ("is_udim", textures.is_udim(long).map(drop)),
        (
            "resolve_udim",
            textures.resolve_udim(long, 0.5, 0.5).map(drop),
        ),
        ("inventory_udim", textures.inventory_udim(long).map(drop)),
    ];
    for (query, result) in results {
        let error = result.expect_err(query).to_string();
        assert!(error.contains("alloc"), "{query}: {error}");
    }
    assert_eq!(textures.resolution(&small).unwrap(), [16, 16]);
}

#[test]
fn a_texture_name_that_cannot_be_copied_is_an_error() {
    if !is_alone() {
        run_alone("child_long_texture_names");
    }
}

/// The names of 65535 channels take 2 MiB to copy, and a description is a copy.
#[test]
fn child_large_description() {
    if !is_alone() {
        return;
    }
    config::set_attribute_int("limits:channels", 65535).unwrap();
    let scratch = ScratchDir::new("exceptiondescription");
    let path = scratch.file("channels.tif");
    let spec = ImageSpec::new(1, 1, 65535, PixelFormat::U8).unwrap();
    common::write_image(&path, &spec, &vec![200_u8; 65535]).unwrap();
    let mut input = ImageInput::from_path(&path).unwrap();
    if !limit_memory(MIB) {
        return;
    }
    // Not a missing level, which was the answer. Which of the two copies on the
    // way out does not fit depends on what the allocator has left over.
    let error = input.image_spec_at(0, 0).unwrap_err();
    assert!(!matches!(error, Error::InvalidImageLevel { .. }), "{error}");
    let error = error.to_string();
    assert!(
        error.contains("alloc") || error.contains("channel names"),
        "{error}"
    );
    // Nor an image whose channels have no names.
    let error = input.image_spec().unwrap_err();
    assert!(error.to_string().contains("channel names"), "{error}");
}

#[test]
fn a_description_that_cannot_be_copied_is_an_error() {
    if !is_alone() {
        run_alone("child_large_description");
    }
}

/// The image does not fill its one tile, so OpenImageIO needs a buffer of its
/// own to write it from.
#[test]
fn child_image_write() {
    if !is_alone() {
        return;
    }
    let scratch = ScratchDir::new("exceptionoutput");
    let spec = ImageSpec::new(4096, 4096, 4, PixelFormat::U8)
        .and_then(|spec| spec.with_tile_size([4112, 4112, 1]))
        .unwrap();
    let mut output = ImageOutput::create(&scratch.file("large.tif"), &spec).unwrap();
    let pixels = vec![200_u8; 64 * MIB];
    if !limit_memory(16 * MIB) {
        return;
    }
    let result = output.write_image(&pixels);
    drop(pixels);
    let error = result.expect_err("an image with no room to be tiled was written");
    assert!(
        error.to_string().contains("write image: "),
        "the exception's reason is missing: {error}"
    );

    write_single_tile(&scratch, "small.tif", 16);
}

#[test]
fn an_image_that_cannot_be_written_is_an_error() {
    if !is_alone() {
        run_alone("child_image_write");
    }
}

/// A thumbnail to write is an image like another, and may be a file that is
/// still to be read. This one is 16 by 16 pixels in a tile of 4096 by 4096.
#[test]
fn child_thumbnail_write() {
    if !is_alone() {
        return;
    }
    let scratch = ScratchDir::new("exceptionthumbnail");
    let path = scratch.file("tile.tif");
    let pixels = [200_u8; 16 * 16 * 4];
    let spec = ImageSpec::new(16, 16, 4, PixelFormat::U8).unwrap();
    let tiled = spec.clone().with_tile_size([4096, 4096, 1]).unwrap();
    common::write_image(&path, &tiled, &pixels).unwrap();
    let thumbnail = ImageBuf::from_path(&path).unwrap();
    let mut output = ImageOutput::create(&scratch.file("image.tga"), &spec).unwrap();
    if !limit_memory(12 * MIB) {
        return;
    }
    for _ in 0..2 {
        let error = output
            .set_thumbnail(&thumbnail)
            .expect_err("a thumbnail with no room to be read was stored");
        assert!(error.to_string().contains("store thumbnail: "), "{error}");
        assert!(!thumbnail.pixels_valid());
    }
    output.write_image(&pixels).unwrap();
    output.close().unwrap();
}

#[test]
fn a_thumbnail_that_cannot_be_read_is_not_stored() {
    if !is_alone() {
        run_alone("child_thumbnail_write");
    }
}

/// The cache asks an open file for its thumbnail, and opens it again if it was
/// closed for others in the meantime. The PNM reader opens a file by reading
/// all of it, here 48 MiB.
#[test]
fn child_cached_thumbnail() {
    if !is_alone() {
        return;
    }
    let scratch = ScratchDir::new("exceptioncachethumb");
    let path = scratch.file("large.ppm");
    let spec = ImageSpec::new(4096, 4096, 3, PixelFormat::U8).unwrap();
    common::write_image(&path, &spec, &vec![200_u8; 48 * MIB]).unwrap();
    let cache = ImageCache::builder().max_open_files(1).build().unwrap();
    assert!(cache.thumbnail(&path, 0).unwrap().is_none());
    for number in 0..3 {
        let other = write_single_tile(&scratch, &format!("other{number}.tif"), 16);
        assert!(cache.exists(&other).unwrap());
    }
    if !limit_memory(16 * MIB) {
        return;
    }
    let Err(error) = cache.thumbnail(&path, 0) else {
        panic!("a file with no room to be read answered about its thumbnail");
    };
    assert!(error.to_string().contains("alloc"), "{error}");
    let Err(error) = cache.thumbnail(&path, 0) else {
        panic!("the failed cache answered about a thumbnail");
    };
    assert!(error.to_string().contains(REFUSED), "{error}");
}

#[test]
fn a_cached_file_that_cannot_be_opened_for_its_thumbnail_is_an_error() {
    if !is_alone() {
        run_alone("child_cached_thumbnail");
    }
}
