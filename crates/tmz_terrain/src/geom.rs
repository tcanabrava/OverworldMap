//! Small geometry helpers and a grid for "which nodes are near here?".

pub(crate) type P = [f32; 2];

pub(crate) fn dist2(a: P, b: P) -> f32 {
    let (dx, dy) = (a[0] - b[0], a[1] - b[1]);
    dx * dx + dy * dy
}

/// Distance from `p` to the segment `a`-`b`.
pub(crate) fn seg_dist(p: P, a: P, b: P) -> f32 {
    let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = vx * vx + vy * vy;
    let t = if len2 == 0.0 { 0.0 } else { (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / len2).clamp(0.0, 1.0) };
    dist2(p, [a[0] + vx * t, a[1] + vy * t]).sqrt()
}

/// Buckets points into square cells so lookups only scan nearby points.
pub(crate) struct Grid {
    cell: f32,
    cols: usize,
    rows: usize,
    origin: P,
    buckets: Vec<Vec<usize>>,
}

impl Grid {
    pub(crate) fn new(points: &[P], origin: P, size: P, cell: f32) -> Self {
        let cols = (size[0] / cell).ceil() as usize + 1;
        let rows = (size[1] / cell).ceil() as usize + 1;
        let mut buckets = vec![Vec::new(); cols * rows];
        for (i, p) in points.iter().enumerate() {
            let c = (((p[0] - origin[0]) / cell) as usize).min(cols - 1);
            let r = (((p[1] - origin[1]) / cell) as usize).min(rows - 1);
            buckets[r * cols + c].push(i);
        }
        Grid { cell, cols, rows, origin, buckets }
    }

    /// Indices of points in the cells within `radius` of `p` (a superset).
    pub(crate) fn near(&self, p: P, radius: f32) -> impl Iterator<Item = usize> + '_ {
        let r = (radius / self.cell).ceil() as i64;
        let c0 = ((p[0] - self.origin[0]) / self.cell) as i64;
        let r0 = ((p[1] - self.origin[1]) / self.cell) as i64;
        (r0 - r..=r0 + r)
            .flat_map(move |row| (c0 - r..=c0 + r).map(move |col| (row, col)))
            .filter(|(row, col)| *row >= 0 && *col >= 0 && (*row as usize) < self.rows && (*col as usize) < self.cols)
            .flat_map(move |(row, col)| self.buckets[row as usize * self.cols + col as usize].iter().copied())
    }
}
