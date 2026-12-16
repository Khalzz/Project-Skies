/*
    A glass pane from the plane's model: the mesh on a named node (the F-16's "Glass") as the outline a HUD's symbols
    are masked to, so the pane is moved or reshaped in Blender and the HUD follows, with no corners to measure and
    type in.

    The mesh is read from the model file (ext::mesh_data), so it's the pane as the model draws it, in the model's own
    space; times the model's scale it's in the jet's frame.
*/

use std::path::Path;

use nalgebra::{Matrix3, Vector2, Vector3};

// The pane: its outline, and the rectangle round it
pub struct Pane {
    // Counterclockwise as the pilot sees it, from the bottom left corner: the convex hull of the mesh, flat on the pane
    pub outline: Vec<Vector3<f32>>,
    // The bounding rectangle's bottom left, bottom right and top left corners, on the pane's plane
    pub frame: [Vector3<f32>; 3],
}

/*
    The pane `points` make: a plane through them, their hull on it, and its rectangle - its sides along the pane's
    up (the way the jet's up leans on it) and across. None for fewer than 3 points or ones in a line.
*/
pub fn pane_of(points: &[Vector3<f32>]) -> Option<Pane> {
    if points.len() < 3 {
        return None;
    }
    let center = points.iter().sum::<Vector3<f32>>() / points.len() as f32;
    let spread = points.iter().fold(Matrix3::zeros(), |sum, point| {
        let offset = point - center;
        sum + offset * offset.transpose()
    });
    // The plane's normal: where the points spread the least
    let eigen = spread.symmetric_eigen();
    let least = (0..3).min_by(|&a, &b| eigen.eigenvalues[a].total_cmp(&eigen.eigenvalues[b]))?;
    let normal = eigen.eigenvectors.column(least).into_owned();
    let up = (Vector3::y() - normal * normal.y).try_normalize(1e-4)?;
    let mut right = up.cross(&normal).try_normalize(1e-6)?;
    if right.x < 0.0 {
        right = -right;
    }
    let flat = |point: &Vector3<f32>| Vector2::new((point - center).dot(&right), (point - center).dot(&up));
    let placed: Vec<Vector2<f32>> = points.iter().map(flat).collect();

    let mut hull = convex_hull(&placed);
    // From the bottom left corner: the lowest vertex, the leftmost of them
    let start = (0..hull.len()).min_by(|&a, &b| {
        (hull[a].y, hull[a].x).partial_cmp(&(hull[b].y, hull[b].x)).unwrap_or(std::cmp::Ordering::Equal)
    })?;
    hull.rotate_left(start);
    let back = |at: Vector2<f32>| center + right * at.x + up * at.y;

    let (low, high) = placed.iter().fold((Vector2::repeat(f32::MAX), Vector2::repeat(f32::MIN)), |(low, high), at| {
        (low.inf(at), high.sup(at))
    });
    Some(Pane {
        outline: hull.into_iter().map(back).collect(),
        frame: [back(low), back(Vector2::new(high.x, low.y)), back(Vector2::new(low.x, high.y))],
    })
}

// The hull of `points`, counterclockwise (Andrew's monotone chain)
fn convex_hull(points: &[Vector2<f32>]) -> Vec<Vector2<f32>> {
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| (a.x, a.y).partial_cmp(&(b.x, b.y)).unwrap_or(std::cmp::Ordering::Equal));
    sorted.dedup_by(|a, b| (*a - *b).norm() < 1e-6);
    if sorted.len() < 3 {
        return sorted;
    }
    let turn = |a: Vector2<f32>, b: Vector2<f32>, c: Vector2<f32>| (b - a).perp(&(c - a));
    let mut hull: Vec<Vector2<f32>> = Vec::new();
    for pass in 0..2 {
        let from = hull.len();
        let walk: Vec<Vector2<f32>> = if pass == 0 { sorted.clone() } else { sorted.iter().rev().cloned().collect() };
        for point in walk {
            while hull.len() >= from + 2 && turn(hull[hull.len() - 2], hull[hull.len() - 1], point) <= 1e-9 {
                hull.pop();
            }
            hull.push(point);
        }
        hull.pop();
    }
    hull
}

// The pane on `node` of the model file `model` (scaled by `scale` into the jet's frame)
pub fn load_glass(model: &Path, node: &str, scale: f32) -> Result<Pane, String> {
    let points = crate::ext::mesh_data::load_mesh_points(model, node).map_err(|error| error.to_string())?;
    let points: Vec<Vector3<f32>> = points.iter().map(|point| point * scale).collect();
    pane_of(&points).ok_or_else(|| format!("{}'s '{node}' isn't a pane (a flat mesh with a width and a height)", model.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefabs::aircraft::avionics::legacy::hud::Hud;

    fn by_hand() -> Vec<Vector3<f32>> {
        Hud::f16().optics.glass
    }

    #[test]
    fn a_pane_is_its_hull_from_the_bottom_left_counterclockwise() {
        let pane = pane_of(&by_hand()).unwrap();
        let corners = by_hand();
        assert!((pane.outline[0] - corners[0]).norm() < 0.01, "starts at the bottom left");
        assert!(pane.outline[1].x > pane.outline[0].x, "then along the bottom to the right");
        assert_eq!(pane.outline.len(), 6, "the six corners: the crest is a corner too");
        // The bounding rectangle: the bottom edge and the crest's height
        assert!((pane.frame[1] - pane.frame[0]).norm() > 0.16 && (pane.frame[2] - pane.frame[0]).norm() > 0.19);
    }

    #[test]
    fn the_f16s_glass_mesh_is_where_its_corners_were_measured() {
        let path = Path::new("assets/planes/f16/model/f16.glb");
        let pane = load_glass(path, "Glass", 14.0).unwrap();
        for corner in by_hand() {
            let near = pane.outline.iter().map(|vertex| (vertex - corner).norm()).fold(f32::MAX, f32::min);
            assert!(near < 0.01, "{corner:?} is {near} m from the mesh's outline");
        }
    }
}
