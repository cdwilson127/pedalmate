//! The relief map: the land's heights out to the horizon on one coarse
//! grid, for shading that brings out its shape (`Profile::relief`): hills
//! and mountains casting their shadows across the land far beyond the
//! shadow maps, and valleys and hollows darker than the ridges round them.
//!
//! It is made from the distant land and the mountains' mesh as they are
//! drawn (their triangles laid onto the grid), so it shows the same land
//! whatever made it: today the procedural land (`RouteGeo::sample`), later
//! a survey's heights.
//!
//! No GL here: tested on its own.

use super::mountains;
use super::terrain::{FarData, FAR_VERTS, TERRAIN_STRIDE};

/// Texels across the map, and half its width (metres): the mountains'
/// mesh reaches `mountains::OUTER` (10.5 km) from the distant land's
/// centre, so a texel is about 41 m.
pub const SIZE: usize = 512;
pub const HALF: f32 = 10_600.0;

/// Heights (metres) on a `SIZE` x `SIZE` grid centred on the distant land's
/// centre, row by row from the render frame's -z edge (x east, z south):
/// texel (i, j) covers x from `-HALF + i * cell`, z from `-HALF + j * cell`.
pub fn map(far: &FarData) -> Vec<f32> {
    let mut h = vec![f32::NAN; SIZE * SIZE];
    // The mountains first, then the distant land over their inner edge.
    let rays = 4 * (FAR_VERTS - 1) * mountains::RAYS_PER_CELL;
    lay(
        &mut h,
        &far.mountains,
        mountains::STRIDE,
        &mountains::indices(rays),
    );
    lay(&mut h, &far.verts, TERRAIN_STRIDE, &far.indices);
    // Past the mountains' edge (the map's corners): as low as the land gets.
    let floor = h
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .fold(f32::INFINITY, f32::min);
    let floor = if floor.is_finite() { floor } else { 0.0 };
    for v in &mut h {
        if !v.is_finite() {
            *v = floor;
        }
    }
    h
}

/// Lay each triangle (`indices` into `verts`, `stride` floats a vertex,
/// position first) onto the grid: every texel centre inside it takes the
/// triangle's height there.
fn lay(h: &mut [f32], verts: &[f32], stride: usize, indices: &[u32]) {
    let cell = 2.0 * HALF / SIZE as f32;
    let at = |i: u32| {
        let v = &verts[i as usize * stride..][..3];
        // In texels, from the grid's corner.
        [(v[0] + HALF) / cell - 0.5, v[1], (v[2] + HALF) / cell - 0.5]
    };
    for tri in indices.as_chunks::<3>().0 {
        let [a, b, c] = tri.map(at);
        let lo_x = a[0].min(b[0]).min(c[0]).ceil().max(0.0) as i64;
        let hi_x = a[0].max(b[0]).max(c[0]).floor().min(SIZE as f32 - 1.0) as i64;
        let lo_z = a[2].min(b[2]).min(c[2]).ceil().max(0.0) as i64;
        let hi_z = a[2].max(b[2]).max(c[2]).floor().min(SIZE as f32 - 1.0) as i64;
        let area = (b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2]);
        if area.abs() < 1e-9 {
            continue;
        }
        for j in lo_z..=hi_z {
            for i in lo_x..=hi_x {
                let (x, z) = (i as f32, j as f32);
                let wa = ((b[0] - x) * (c[2] - z) - (c[0] - x) * (b[2] - z)) / area;
                let wb = ((c[0] - x) * (a[2] - z) - (a[0] - x) * (c[2] - z)) / area;
                let wc = 1.0 - wa - wb;
                let e = -1e-4;
                if wa >= e && wb >= e && wc >= e {
                    h[j as usize * SIZE + i as usize] = wa * a[1] + wb * b[1] + wc * c[1];
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::terrain::{RouteGeo, FAR_SIZE};
    use crate::route;

    /// The map holds the land as drawn: at the distant land's own vertices
    /// it is their height (to within the grid's spacing on a slope), and
    /// it is whole, out to its corners.
    #[test]
    fn the_map_follows_the_land_out_to_the_horizon() {
        let r = route::builtin().into_iter().next().unwrap();
        let g = RouteGeo::new(&r);
        let p = r.at(r.length * 0.3);
        let far = g.build_far(p.x, p.z);
        let h = map(&far);
        assert_eq!(h.len(), SIZE * SIZE);
        assert!(h.iter().all(|v| v.is_finite()));
        let cell = 2.0 * HALF / SIZE as f32;
        let n = FAR_VERTS;
        let far_cell = (FAR_SIZE / (n - 1) as f64) as f32;
        let mut worst = 0.0f32;
        for j in (4..n - 4).step_by(7) {
            for i in (4..n - 4).step_by(7) {
                let v = &far.verts[(j * n + i) * TERRAIN_STRIDE..];
                let (ti, tj) = (
                    ((v[0] + HALF) / cell) as usize,
                    ((v[2] + HALF) / cell) as usize,
                );
                // Steepest the land may rise over a texel's distance.
                let slope = (0..2)
                    .map(|d| {
                        let w = &far.verts[(j * n + i + d * n + 1 - d) * TERRAIN_STRIDE..];
                        (w[1] - v[1]).abs() / far_cell
                    })
                    .fold(0.0, f32::max);
                let err = (h[tj * SIZE + ti] - v[1]).abs() - slope * cell;
                worst = worst.max(err);
            }
        }
        assert!(worst < 1.0, "the map strays {worst} m past the slope");
    }
}
