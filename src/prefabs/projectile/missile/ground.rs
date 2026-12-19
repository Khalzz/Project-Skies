//! The level's solid ground - land and runway - as triangles on the main
//! thread, for things that aren't physics bodies (missiles) to hit. The
//! physics thread has its own copy for the aircraft (see play::
//! spawn_world); this one is built from the same meshes.
//!
//! Triangles are sorted into a grid of square cells across the map (seen
//! from above), each cell also knowing its highest point - so a segment
//! well up in the sky is turned away without looking at a single triangle.

use std::collections::HashMap;

use nalgebra::Vector3;

/// A cell's width (m).
const CELL_SIZE: f32 = 200.0;

#[derive(Default)]
pub struct WorldCollision {
    triangles: Vec<[Vector3<f32>; 3]>,
    /// The triangles touching each cell (by index), and the cell's highest
    /// point among them.
    cells: HashMap<(i32, i32), (Vec<u32>, f32)>,
}

fn cell_of(x: f32, z: f32) -> (i32, i32) {
    ((x / CELL_SIZE).floor() as i32, (z / CELL_SIZE).floor() as i32)
}

impl WorldCollision {
    /// Adds a mesh (its `vertices` and triangle `indices`, as loaded) placed
    /// at `position`, scaled by `scale` - like the node it's drawn on.
    pub fn add_mesh(&mut self, vertices: &[Vector3<f32>], indices: &[[u32; 3]], position: Vector3<f32>, scale: Vector3<f32>) {
        let place = |vertex: &Vector3<f32>| position + vertex.component_mul(&scale);
        for triangle in indices {
            let corners = triangle.map(|index| place(&vertices[index as usize]));
            self.add_triangle(corners);
        }
    }

    fn add_triangle(&mut self, corners: [Vector3<f32>; 3]) {
        let index = self.triangles.len() as u32;
        let min = cell_of(corners.iter().map(|c| c.x).fold(f32::MAX, f32::min), corners.iter().map(|c| c.z).fold(f32::MAX, f32::min));
        let max = cell_of(corners.iter().map(|c| c.x).fold(f32::MIN, f32::max), corners.iter().map(|c| c.z).fold(f32::MIN, f32::max));
        let top = corners.iter().map(|c| c.y).fold(f32::MIN, f32::max);
        for x in min.0..=max.0 {
            for z in min.1..=max.1 {
                let cell = self.cells.entry((x, z)).or_insert((Vec::new(), f32::MIN));
                cell.0.push(index);
                cell.1 = cell.1.max(top);
            }
        }
        self.triangles.push(corners);
    }

    /// Where the segment from `start` to `end` first meets the ground -
    /// `None` if it doesn't.
    pub fn segment_hit(&self, start: Vector3<f32>, end: Vector3<f32>) -> Option<Vector3<f32>> {
        let lowest = start.y.min(end.y);
        let min = cell_of(start.x.min(end.x), start.z.min(end.z));
        let max = cell_of(start.x.max(end.x), start.z.max(end.z));
        let direction = end - start;
        let mut first: Option<f32> = None;
        for x in min.0..=max.0 {
            for z in min.1..=max.1 {
                let Some((triangles, top)) = self.cells.get(&(x, z)) else { continue };
                if lowest > *top {
                    continue;
                }
                for &index in triangles {
                    if let Some(t) = segment_triangle(start, direction, &self.triangles[index as usize]) {
                        if first.is_none_or(|first| t < first) {
                            first = Some(t);
                        }
                    }
                }
            }
        }
        first.map(|t| start + direction * t)
    }

    /// Meters straight down from `position` to the ground under it. Land and
    /// runway win when they're closer than the sea; over open water it's the
    /// sea surface.
    pub fn height_below(&self, position: Vector3<f32>, sea_level: f32) -> f32 {
        let sea = position.y - sea_level;
        let end = Vector3::new(position.x, position.y - 80_000.0, position.z);
        match self.segment_hit(position, end).map(|hit| position.y - hit.y) {
            Some(terrain) if terrain >= 0.0 && terrain < sea => terrain,
            _ => sea.max(0.0),
        }
    }
}

/// Anything a missile can fly into that isn't an aircraft: the level's
/// triangles, the physics world's static bodies, or both.
pub trait Ground {
    /// Where the segment from `start` to `end` first meets it - `None` if
    /// it doesn't.
    fn segment_hit(&self, start: Vector3<f32>, end: Vector3<f32>) -> Option<Vector3<f32>>;
}

impl Ground for WorldCollision {
    fn segment_hit(&self, start: Vector3<f32>, end: Vector3<f32>) -> Option<Vector3<f32>> {
        WorldCollision::segment_hit(self, start, end)
    }
}

/// The physics world's static bodies (terrain, runway, buildings) - what the
/// new scenes' ground is. A hit on a moving body (an aircraft) isn't ground.
pub struct PhysicsGround<'a> {
    pub physics: &'a pankarta_software::physics::PhysicsWorld,
    pub ignore: Option<&'a str>,
}

impl Ground for PhysicsGround<'_> {
    fn segment_hit(&self, start: Vector3<f32>, end: Vector3<f32>) -> Option<Vector3<f32>> {
        let along = end - start;
        let length = along.magnitude();
        if length < 1e-4 {
            return None;
        }
        let hit = self.physics.cast_ray(start, along, length, self.ignore)?;
        let fixed = hit
            .node
            .as_deref()
            .and_then(|node| self.physics.body(node))
            .is_none_or(|body| body.is_fixed());
        fixed.then_some(hit.point)
    }
}

/// Every one of `grounds`, the nearest hit along the segment.
pub struct Grounds<'a>(pub Vec<&'a dyn Ground>);

impl Ground for Grounds<'_> {
    fn segment_hit(&self, start: Vector3<f32>, end: Vector3<f32>) -> Option<Vector3<f32>> {
        self.0
            .iter()
            .filter_map(|ground| ground.segment_hit(start, end))
            .min_by(|a, b| (a - start).norm_squared().total_cmp(&(b - start).norm_squared()))
    }
}

/// Where (0..1 along `direction` from `start`) a segment crosses a triangle,
/// from either side - Möller-Trumbore.
fn segment_triangle(start: Vector3<f32>, direction: Vector3<f32>, [a, b, c]: &[Vector3<f32>; 3]) -> Option<f32> {
    let edge1 = b - a;
    let edge2 = c - a;
    let p = direction.cross(&edge2);
    let determinant = edge1.dot(&p);
    if determinant.abs() < 1e-9 {
        return None;
    }
    let inverse = 1.0 / determinant;
    let offset = start - a;
    let u = offset.dot(&p) * inverse;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = offset.cross(&edge1);
    let v = direction.dot(&q) * inverse;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = edge2.dot(&q) * inverse;
    (0.0..=1.0).contains(&t).then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square hill top 1 km across, 300 m up.
    fn plateau() -> WorldCollision {
        let mut world = WorldCollision::default();
        let vertices = [Vector3::new(-0.5, 0.3, -0.5), Vector3::new(0.5, 0.3, -0.5), Vector3::new(0.5, 0.3, 0.5), Vector3::new(-0.5, 0.3, 0.5)];
        world.add_mesh(&vertices, &[[0, 1, 2], [0, 2, 3]], Vector3::zeros(), Vector3::new(1000.0, 1000.0, 1000.0));
        world
    }

    #[test]
    fn a_dive_into_it_hits_where_it_crosses() {
        let hit = plateau().segment_hit(Vector3::new(10.0, 305.0, 20.0), Vector3::new(10.0, 295.0, 22.0)).expect("hits");
        assert!((hit - Vector3::new(10.0, 300.0, 21.0)).norm() < 1e-3, "{hit:?}");
    }

    #[test]
    fn above_beside_or_short_of_it_misses() {
        let world = plateau();
        assert_eq!(world.segment_hit(Vector3::new(0.0, 400.0, 0.0), Vector3::new(4.0, 399.0, 0.0)), None);
        assert_eq!(world.segment_hit(Vector3::new(800.0, 305.0, 0.0), Vector3::new(800.0, 295.0, 0.0)), None);
        assert_eq!(world.segment_hit(Vector3::new(0.0, 310.0, 0.0), Vector3::new(0.0, 301.0, 0.0)), None);
    }
}
