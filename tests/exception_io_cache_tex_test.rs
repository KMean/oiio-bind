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
    Derivatives, ImageCache, ImageOutput, ImageSpec, PixelFormat, Roi, TextureOptions,
    TextureSystem,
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
        eprintln!("skipping: this system does not limit a process's memory");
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
    let textures = TextureSystem::new().unwrap();
    let handle = textures.handle(&large).unwrap();
    // With a missing color, a lookup that hid the exception would succeed.
    let options = TextureOptions::default().with_missing_color(Some(vec![0.25; 4]));
    let point = Derivatives::point();
    let mut texel = [0.0_f32; 4];
    textures
        .texture(&small, &options, 0.5, 0.5, point, &mut texel)
        .unwrap();

    if !limit_memory(200 * MIB) {
        eprintln!("skipping: this system does not limit a process's memory");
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
    let error = textures
        .resolution(&small)
        .expect_err("the failed texture system answered a query");
    assert!(error.to_string().contains(REFUSED), "{error}");

    let other = TextureSystem::new().unwrap();
    assert_eq!(other.resolution(&small).unwrap(), [16, 16]);
}

#[test]
fn a_texture_that_cannot_be_read_is_an_error_every_time() {
    if !is_alone() {
        run_alone("child_texture_lookup");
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
        eprintln!("skipping: this system does not limit a process's memory");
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
