//! zstd-compressed tile encoding (native only).

use crate::decode::{frame, write_body};
use crate::Tile;

/// Encode a tile; `level` is the zstd level (19 for distribution, 3 for quick iterations).
pub fn encode_tile(tile: &Tile, level: i32) -> Vec<u8> {
    let body = write_body(tile);
    let packed = zstd::bulk::compress(&body, level).expect("zstd compression");
    frame(&body, Some(&packed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::{decode_tile, tests::sample_tile};

    #[test]
    fn compressed_tile_decodes_with_pure_rust_zstd() {
        let tile = sample_tile();
        let bytes = encode_tile(&tile, 19);
        assert_eq!(decode_tile(&bytes).unwrap(), tile);
    }
}
