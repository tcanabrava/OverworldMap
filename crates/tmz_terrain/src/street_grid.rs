//! A street grid that bends smoothly between districts.
//!
//! Each district wants its own grid orientation and block size. Instead of
//! switching grids where districts meet, this blends the wishes into one
//! frame field and solves for curvilinear coordinates `(u, v)` whose
//! gradients follow it, in the least-squares sense (a Poisson problem, as
//! when parametrizing a direction field for quad meshing). Streets are the
//! integer iso-lines of `u` and `v`, so they rotate and widen gradually.
//!
//! The street-direction field follows Chen et al., *Interactive Procedural
//! Street Modeling* (SIGGRAPH 2008); integrating it into coordinates rather
//! than tracing streamlines keeps every block a (curved) quadrilateral that
//! the lot code can fill.

use crate::lots::Lot;

/// What the districts want at one point: grid rotation (radians, combed to
/// a common branch so it can be averaged), block size in texels, and how
/// firmly to hold to it. A field whose block size varies cannot be matched
/// everywhere; the mismatch goes where `stiffness` is low (between
/// districts) instead of into district cores.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Frame {
    pub angle: f32,
    pub width: f32,
    pub height: f32,
    pub stiffness: f32,
}

/// Grid coordinates for every texel, in blocks.
pub(crate) struct StreetGrid {
    step: usize,
    cols: usize,
    rows: usize,
    u: Vec<f32>,
    v: Vec<f32>,
}

/// Texels per solver node. The frame field is smooth, so a coarse solve
/// interpolated to texels is indistinguishable from a full one.
const STEP: usize = 4;

impl StreetGrid {
    /// Solves for `width` x `height` texels, sampling `frame` at texel
    /// coordinates.
    pub(crate) fn solve(width: usize, height: usize, frame: impl Fn(f32, f32) -> Frame) -> Self {
        let cols = width.div_ceil(STEP) + 1;
        let rows = height.div_ceil(STEP) + 1;
        let at = |c: usize, r: usize| ((c * STEP) as f32, (r * STEP) as f32);
        // Target differences along each solver edge, from the frame at the
        // edge's midpoint. u grows along the grid direction, v across it.
        let step = STEP as f32;
        let mut targets_x = Vec::with_capacity((cols - 1) * rows);
        let mut weights_x = Vec::with_capacity((cols - 1) * rows);
        for r in 0..rows {
            for c in 0..cols - 1 {
                let (x, y) = at(c, r);
                let f = frame(x + step * 0.5, y);
                let (sin, cos) = f.angle.sin_cos();
                targets_x.push([step * cos / f.width, -step * sin / f.height]);
                weights_x.push(f64::from(f.stiffness));
            }
        }
        let mut targets_y = Vec::with_capacity(cols * (rows - 1));
        let mut weights_y = Vec::with_capacity(cols * (rows - 1));
        for r in 0..rows - 1 {
            for c in 0..cols {
                let (x, y) = at(c, r);
                let f = frame(x, y + step * 0.5);
                let (sin, cos) = f.angle.sin_cos();
                targets_y.push([step * sin / f.width, step * cos / f.height]);
                weights_y.push(f64::from(f.stiffness));
            }
        }
        let mut grid = StreetGrid { step: STEP, cols, rows, u: Vec::new(), v: Vec::new() };
        for axis in 0..2 {
            let tx: Vec<f32> = targets_x.iter().map(|t| t[axis]).collect();
            let ty: Vec<f32> = targets_y.iter().map(|t| t[axis]).collect();
            let solved = poisson(cols, rows, (&tx, &weights_x), (&ty, &weights_y));
            if axis == 0 {
                grid.u = solved;
            } else {
                grid.v = solved;
            }
        }
        grid
    }

    /// Where texel (`x`, `y`) sits in its block. Block sizes are measured
    /// from the local stretch of the grid, so curved blocks fill correctly.
    pub(crate) fn lot(&self, x: usize, y: usize) -> Lot {
        let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
        let (u, v) = self.at(cx, cy);
        let (ux, vx) = self.at(cx + 1.0, cy);
        let (uy, vy) = self.at(cx, cy + 1.0);
        // Texels per block along each axis; lot code needs at least 6.
        let size = |gradient: f32| (1.0 / gradient.max(1.0 / 64.0)).round().clamp(6.0, 64.0) as i64;
        let (w, h) = (size((ux - u).hypot(uy - u)), size((vx - v).hypot(vy - v)));
        let inside = |t: f32, n: i64| (((t - t.floor()) * n as f32) as i64).min(n - 1);
        Lot {
            bx: u.floor() as i64,
            by: v.floor() as i64,
            lx: inside(u, w),
            ly: inside(v, h),
            w,
            h,
            x: x as i64,
            y: y as i64,
        }
    }

    /// The solved lattice: `(columns, rows, texels per step, (u, v) row by
    /// row)`. [`StreetGrid::at`] interpolates it bilinearly.
    pub(crate) fn lattice(&self) -> (usize, usize, usize, Vec<[f32; 2]>) {
        let uv = self.u.iter().zip(&self.v).map(|(u, v)| [*u, *v]).collect();
        (self.cols, self.rows, self.step, uv)
    }

    /// `(u, v)` at texel coordinates, bilinearly interpolated.
    pub(crate) fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let fx = (x / self.step as f32).clamp(0.0, (self.cols - 1) as f32);
        let fy = (y / self.step as f32).clamp(0.0, (self.rows - 1) as f32);
        let (c, r) = ((fx as usize).min(self.cols - 2), (fy as usize).min(self.rows - 2));
        let (tx, ty) = (fx - c as f32, fy - r as f32);
        let i = r * self.cols + c;
        let lerp = |f: &[f32]| {
            let top = f[i] * (1.0 - tx) + f[i + 1] * tx;
            let bottom = f[i + self.cols] * (1.0 - tx) + f[i + self.cols + 1] * tx;
            top * (1.0 - ty) + bottom * ty
        };
        (lerp(&self.u), lerp(&self.v))
    }
}

/// The field on a `cols` x `rows` lattice whose differences along each edge
/// best match `tx` (left to right) and `ty` (top to bottom), each edge
/// weighted by `wx`/`wy`: solves the normal equations `L f = div (w t)`
/// with the weighted graph Laplacian `L`, by conjugate gradients.
fn poisson(cols: usize, rows: usize, (tx, wx): (&[f32], &[f64]), (ty, wy): (&[f32], &[f64])) -> Vec<f32> {
    let n = cols * rows;
    // Integrate the targets along the first row and down each column for a
    // starting guess close to the answer.
    let mut f = vec![0.0f64; n];
    for c in 1..cols {
        f[c] = f[c - 1] + f64::from(tx[c - 1]);
    }
    for r in 1..rows {
        for c in 0..cols {
            f[r * cols + c] = f[(r - 1) * cols + c] + f64::from(ty[(r - 1) * cols + c]);
        }
    }
    let mut b = vec![0.0f64; n];
    for r in 0..rows {
        for c in 0..cols - 1 {
            let e = r * (cols - 1) + c;
            let t = wx[e] * f64::from(tx[e]);
            b[r * cols + c] -= t;
            b[r * cols + c + 1] += t;
        }
    }
    for r in 0..rows - 1 {
        for c in 0..cols {
            let t = wy[r * cols + c] * f64::from(ty[r * cols + c]);
            b[r * cols + c] -= t;
            b[(r + 1) * cols + c] += t;
        }
    }
    let laplacian = |x: &[f64], out: &mut [f64]| {
        for r in 0..rows {
            for c in 0..cols {
                let i = r * cols + c;
                let mut sum = 0.0;
                if c > 0 {
                    sum += wx[r * (cols - 1) + c - 1] * (x[i] - x[i - 1]);
                }
                if c + 1 < cols {
                    sum += wx[r * (cols - 1) + c] * (x[i] - x[i + 1]);
                }
                if r > 0 {
                    sum += wy[i - cols] * (x[i] - x[i - cols]);
                }
                if r + 1 < rows {
                    sum += wy[i] * (x[i] - x[i + cols]);
                }
                out[i] = sum;
            }
        }
    };
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
    // Jacobi preconditioner: the weighted degree of every node. Edge weights
    // span two orders of magnitude, which plain CG converges on slowly.
    let mut inverse_degree = vec![0.0f64; n];
    for r in 0..rows {
        for c in 0..cols {
            let e = r * (cols - 1) + c;
            if c + 1 < cols {
                inverse_degree[r * cols + c] += wx[e];
                inverse_degree[r * cols + c + 1] += wx[e];
            }
            if r + 1 < rows {
                inverse_degree[r * cols + c] += wy[r * cols + c];
                inverse_degree[(r + 1) * cols + c] += wy[r * cols + c];
            }
        }
    }
    for d in &mut inverse_degree {
        *d = 1.0 / d.max(1e-12);
    }
    let mut q = vec![0.0; n];
    laplacian(&f, &mut q);
    let mut residual: Vec<f64> = b.iter().zip(&q).map(|(b, q)| b - q).collect();
    let mut z: Vec<f64> = residual.iter().zip(&inverse_degree).map(|(r, d)| r * d).collect();
    let mut direction = z.clone();
    let mut rz = dot(&residual, &z);
    let tolerance = 1e-10 * dot(&b, &b).max(1e-12);
    for _ in 0..20 * (cols + rows) {
        if dot(&residual, &residual) <= tolerance {
            break;
        }
        laplacian(&direction, &mut q);
        let alpha = rz / dot(&direction, &q);
        for i in 0..n {
            f[i] += alpha * direction[i];
            residual[i] -= alpha * q[i];
            z[i] = residual[i] * inverse_degree[i];
        }
        let next = dot(&residual, &z);
        let beta = next / rz;
        rz = next;
        for i in 0..n {
            direction[i] = z[i] + beta * direction[i];
        }
    }
    f.into_iter().map(|v| v as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_uniform_frame_gives_a_straight_rotated_grid() {
        let angle = 0.3f32;
        let frame = Frame { angle, width: 10.0, height: 8.0, stiffness: 1.0 };
        let grid = StreetGrid::solve(120, 100, |_, _| frame);
        let (sin, cos) = angle.sin_cos();
        let (u0, v0) = grid.at(60.0, 50.0);
        for (x, y) in [(10.0, 10.0), (110.0, 20.0), (35.0, 90.0), (60.0, 50.0)] {
            let (u, v) = grid.at(x, y);
            let (dx, dy) = (x - 60.0, y - 50.0);
            assert!((u - u0 - (dx * cos + dy * sin) / 10.0).abs() < 1e-3, "u at {x},{y}");
            assert!((v - v0 - (dy * cos - dx * sin) / 8.0).abs() < 1e-3, "v at {x},{y}");
        }
    }

    #[test]
    fn stiff_cores_keep_their_block_size_and_the_gap_absorbs_the_change() {
        // Small blocks on the left, big ones on the right, a soft gap between.
        let frame = |x: f32, _| {
            let (width, stiffness) = if x < 80.0 {
                (7.0, 1.0)
            } else if x > 120.0 {
                (15.0, 1.0)
            } else {
                (11.0, 0.02)
            };
            Frame { angle: 0.2 * (x / 200.0), width, height: width, stiffness }
        };
        let grid = StreetGrid::solve(200, 80, frame);
        for (x, want) in [(30.0, 7.0), (170.0, 15.0)] {
            let lot = grid.lot(x as usize, 40);
            assert!((lot.w as f32 - want).abs() <= 1.0, "w {} at {x}", lot.w);
            assert!((lot.h as f32 - want).abs() <= 1.0, "h {} at {x}", lot.h);
        }
    }

    #[test]
    fn blocks_keep_their_size_through_a_gentle_turn() {
        // The grid turns by 0.4 rad from left to right.
        let grid = StreetGrid::solve(200, 60, |x, _| Frame { angle: 0.4 * x / 200.0, width: 10.0, height: 10.0, stiffness: 1.0 });
        for x in [20.0, 100.0, 180.0] {
            let (u0, v0) = grid.at(x, 30.0);
            let (u1, v1) = grid.at(x + 1.0, 30.0);
            let (u2, v2) = grid.at(x, 31.0);
            let gradient_u = ((u1 - u0).powi(2) + (u2 - u0).powi(2)).sqrt();
            let gradient_v = ((v1 - v0).powi(2) + (v2 - v0).powi(2)).sqrt();
            assert!((gradient_u * 10.0 - 1.0).abs() < 0.1, "u stretch {gradient_u} at {x}");
            assert!((gradient_v * 10.0 - 1.0).abs() < 0.1, "v stretch {gradient_v} at {x}");
        }
    }
}
