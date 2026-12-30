use super::*;

/// The tiles are an eighth of the far map's width, fifty-six of them in seven rows, and take
/// no more of the texture than 1.875 times the far map's width in all.
#[test]
fn the_lamp_tiles_take_seven_rows_of_an_eighth() {
    for (size, tile) in [(1024, 128), (2048, 256), (4096, 512), (8192, 512)] {
        let a = LampAtlas::new(size, true, 16384, true);
        assert_eq!((a.tile, a.cols), (tile, size / tile), "{size}");
        assert_eq!(a.rows, if size == 8192 { 4 } else { 7 }, "{size}");
        let last = a.origin(LAMP_SHADOWS - 1);
        assert!(
            last.0 + a.tile <= size && last.1 + a.tile <= a.height(),
            "{size}: the last tile lies in the texture"
        );
    }
    let a = LampAtlas::new(2048, true, 16384, true);
    assert_eq!(a.height(), 2048 + 7 * 256);
    assert_eq!(a.uniform(), [256.0, 8.0, 3840.0, LAMP_SHADOWS as f32]);
    // without the cube maps' tiles - light_shadows off or street - it is the six rows of before
    let a = LampAtlas::new(2048, true, 16384, false);
    assert_eq!(
        (a.rows, a.height(), a.has_cubes()),
        (6, 2048 + 6 * 256, false)
    );
    assert_eq!(a.uniform(), [256.0, 8.0, 3584.0, CUBE_SLOTS.start as f32]);
}

/// Vanilla and Vanilla+ have no tiles (the far map keeps its own height), a texture too low
/// for them gets smaller tiles, and one too low for the smallest none.
#[test]
fn the_atlas_fits_the_texture_or_leaves_the_tiles_out() {
    let plain = LampAtlas::new(2048, false, 16384, true);
    assert_eq!(
        (plain.rows, plain.height(), plain.uniform()[3]),
        (0, 2048, 0.0)
    );
    let low = LampAtlas::new(2048, true, 2600, true);
    assert!(
        low.rows > 0 && low.height() <= 2600 && low.tile < 256,
        "{low:?}"
    );
    let none = LampAtlas::new(2048, true, 2048, true);
    assert_eq!((none.rows, none.uniform()[3]), (0, 0.0));
    // a device that reads 4096 texels at most: the far map is 2048 wide there (see `open`)
    assert!(LampAtlas::new(2048, true, 4096, true).height() <= 4096);
}
