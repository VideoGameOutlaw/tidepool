//! A uniform spatial hash for neighbour queries on continuous 2-D positions.
//!
//! Points are stored in square buckets.  A radius query visits only the buckets
//! that overlap the query disc, so dense regions stay cheap.  The grid is
//! rebuilt every simulation tick; rebuilding is simpler and less error prone
//! than incremental updates at the population sizes this project targets.

#[derive(Clone, Debug)]
pub struct SpatialHash {
    cell_size: f64,
    cols: usize,
    rows: usize,
    cells: Vec<Vec<usize>>,
}

impl SpatialHash {
    pub fn new(width: f64, height: f64, cell_size: f64) -> Self {
        assert!(width > 0.0 && height > 0.0 && cell_size > 0.0);
        let cols = (width / cell_size).ceil().max(1.0) as usize;
        let rows = (height / cell_size).ceil().max(1.0) as usize;
        Self {
            cell_size,
            cols,
            rows,
            cells: vec![Vec::new(); cols * rows],
        }
    }

    pub fn clear(&mut self) {
        for cell in &mut self.cells {
            cell.clear();
        }
    }

    pub fn cell_size(&self) -> f64 {
        self.cell_size
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn len(&self) -> usize {
        self.cells.iter().map(Vec::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Insert a point.  Points outside the grid are ignored.
    pub fn insert(&mut self, x: f64, y: f64, index: usize) -> bool {
        if let Some(cell) = self.cell_index(x, y) {
            self.cells[cell].push(index);
            true
        } else {
            false
        }
    }

    /// Call `visit` for every stored index in the buckets overlapping the
    /// query disc.  The callback receives candidates that may be farther than
    /// `radius`; the caller must do the exact distance test it needs.
    ///
    /// Returns the number of candidate indices visited.
    pub fn query(&self, qx: f64, qy: f64, radius: f64, mut visit: impl FnMut(usize)) -> usize {
        let radius = radius.max(0.0);
        let min_col = ((qx - radius) / self.cell_size).floor() as isize;
        let max_col = ((qx + radius) / self.cell_size).floor() as isize;
        let min_row = ((qy - radius) / self.cell_size).floor() as isize;
        let max_row = ((qy + radius) / self.cell_size).floor() as isize;

        let min_col = min_col.max(0);
        let min_row = min_row.max(0);
        let max_col = max_col.min(self.cols as isize - 1);
        let max_row = max_row.min(self.rows as isize - 1);

        let mut visited = 0;
        for row in min_row..=max_row {
            let row_base = row as usize * self.cols;
            for col in min_col..=max_col {
                for &idx in &self.cells[row_base + col as usize] {
                    visit(idx);
                    visited += 1;
                }
            }
        }
        visited
    }

    fn cell_index(&self, x: f64, y: f64) -> Option<usize> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let col = (x / self.cell_size).floor() as isize;
        let row = (y / self.cell_size).floor() as isize;
        if col < 0 || row < 0 || col as usize >= self.cols || row as usize >= self.rows {
            None
        } else {
            Some(row as usize * self.cols + col as usize)
        }
    }
}

/// Exact brute-force radius query, used by tests and as a reference.
pub fn brute_force_within(qx: f64, qy: f64, radius: f64, points: &[(f64, f64)]) -> Vec<usize> {
    let r2 = radius * radius;
    points
        .iter()
        .enumerate()
        .filter_map(|(i, &(x, y))| {
            let d2 = (x - qx).powi(2) + (y - qy).powi(2);
            (d2 <= r2).then_some(i)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::Rng;

    fn random_points(n: usize, w: f64, h: f64) -> Vec<(f64, f64)> {
        let mut rng = Rng::new(2024);
        (0..n)
            .map(|_| (rng.next_f64() * w, rng.next_f64() * h))
            .collect()
    }

    #[test]
    fn query_returns_same_set_as_brute_force() {
        let (w, h) = (80.0, 50.0);
        let points = random_points(500, w, h);
        let mut hash = SpatialHash::new(w, h, 4.0);
        for (i, &(x, y)) in points.iter().enumerate() {
            hash.insert(x, y, i);
        }

        let mut rng = Rng::new(77);
        for _ in 0..300 {
            let qx = rng.range(0.0, w);
            let qy = rng.range(0.0, h);
            let radius = rng.range(0.0, 12.0);

            let mut got = Vec::new();
            hash.query(qx, qy, radius, |idx| {
                let (x, y) = points[idx];
                if (x - qx).powi(2) + (y - qy).powi(2) <= radius * radius {
                    got.push(idx);
                }
            });
            got.sort_unstable();
            let mut want = brute_force_within(qx, qy, radius, &points);
            want.sort_unstable();
            assert_eq!(got, want);
        }
    }

    #[test]
    fn query_clamps_to_world_edges() {
        let mut hash = SpatialHash::new(10.0, 10.0, 2.0);
        hash.insert(0.1, 0.1, 0);
        hash.insert(9.9, 9.9, 1);
        let mut seen = Vec::new();
        hash.query(-5.0, -5.0, 30.0, |i| seen.push(i));
        seen.sort_unstable();
        assert_eq!(seen, vec![0, 1]);
    }

    #[test]
    fn outside_points_are_ignored() {
        let mut hash = SpatialHash::new(10.0, 10.0, 2.0);
        assert!(!hash.insert(-1.0, 5.0, 0));
        assert!(!hash.insert(5.0, 11.0, 1));
        assert!(!hash.insert(f64::NAN, 1.0, 2));
        assert!(hash.insert(5.0, 5.0, 3));
        assert_eq!(hash.len(), 1);
    }

    #[test]
    fn clear_removes_all() {
        let mut hash = SpatialHash::new(10.0, 10.0, 2.0);
        for i in 0..10 {
            hash.insert(i as f64, i as f64, i);
        }
        hash.clear();
        assert!(hash.is_empty());
    }
}
