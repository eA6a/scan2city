/// Row-major index of grid cell (x, z) in a grid `width` cells wide, or `None` outside the grid.
pub fn grid_index(x: i32, z: i32, width: i32) -> Option<i64> {
    if width <= 0 || x < 0 || z < 0 || x >= width {
        return None;
    }
    Some((z as i64) * (width as i64) + x as i64)
}

/// Inverse of [`grid_index`].
pub fn grid_cell(index: i64, width: i32) -> Option<(i32, i32)> {
    if width <= 0 || index < 0 {
        return None;
    }
    let w = width as i64;
    Some(((index % w) as i32, (index / w) as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_round_trips_and_rejects_cells_off_the_grid() {
        assert_eq!(grid_index(3, 2, 20), Some(43));
        assert_eq!(grid_cell(43, 20), Some((3, 2)));
        assert_eq!(grid_index(20, 0, 20), None);
        assert_eq!(grid_index(-1, 0, 20), None);
        assert_eq!(grid_index(0, 0, 0), None);
        for i in 0..400 {
            let (x, z) = grid_cell(i, 20).unwrap();
            assert_eq!(grid_index(x, z, 20), Some(i));
        }
    }
}
