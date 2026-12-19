//! Mesh data the game reads or builds itself: points straight from a glTF
//! file (a plane's wing outlines, its colliders, the world's collision).

use std::path::Path;

use gltf::Gltf;
use nalgebra::{Quaternion, UnitQuaternion, Vector3};

/// Every point of the mesh on the node named `node_name` in the model file
/// at `path` (relative to where the game runs) - in the model's own space,
/// placed by its node (and parents) like it's drawn.
pub fn load_mesh_points(path: &Path, node_name: &str) -> anyhow::Result<Vec<Vector3<f32>>> {
    let data = std::fs::read(path)?;
    let gltf = Gltf::from_slice(&data)?;
    let buffer_data = gltf.buffers().map(|buffer| match buffer.source() {
        gltf::buffer::Source::Bin => Ok(gltf.blob.clone().unwrap_or_default()),
        gltf::buffer::Source::Uri(uri) => Ok(std::fs::read(path.parent().unwrap_or(Path::new("")).join(uri))?),
    }).collect::<anyhow::Result<Vec<Vec<u8>>>>()?;

    fn find(node: gltf::Node<'_>, node_name: &str, buffer_data: &[Vec<u8>], parent: Option<(Vector3<f32>, UnitQuaternion<f32>, Vector3<f32>)>, points: &mut Vec<Vector3<f32>>) {
        if node.name() == Some(node_name) {
            collect_geometry(node, buffer_data, parent, points, &mut Vec::new());
            return;
        }
        // Its children are placed by it - the same composition as
        // collect_geometry's.
        let placed = compose(parent, &node);
        for child in node.children() {
            find(child, node_name, buffer_data, Some(placed), points);
        }
    }

    let mut points = Vec::new();
    for scene in gltf.scenes() {
        for node in scene.nodes() {
            find(node, node_name, &buffer_data, None, &mut points);
        }
    }
    if points.is_empty() {
        anyhow::bail!("{} has no mesh named '{node_name}'", path.display());
    }
    Ok(points)
}

/// `node`'s transform placed under `parent` (scale, then rotate, then
/// translate at each level).
fn compose(parent: Option<(Vector3<f32>, UnitQuaternion<f32>, Vector3<f32>)>, node: &gltf::Node<'_>) -> (Vector3<f32>, UnitQuaternion<f32>, Vector3<f32>) {
    let (translation, rotation, scale) = node.transform().decomposed();
    let (translation, rotation, scale) = (Vector3::from(translation), UnitQuaternion::from_quaternion(Quaternion::from(rotation)), Vector3::from(scale));
    match parent {
        Some((parent_translation, parent_rotation, parent_scale)) => (
            parent_translation + parent_rotation * parent_scale.component_mul(&translation),
            parent_rotation * rotation,
            parent_scale.component_mul(&scale),
        ),
        None => (translation, rotation, scale),
    }
}

/// Every triangle of `node` and its children - positions and indices only.
fn collect_geometry(
    node: gltf::Node<'_>,
    buffer_data: &[Vec<u8>],
    parent_transform: Option<(Vector3<f32>, UnitQuaternion<f32>, Vector3<f32>)>,
    vertices: &mut Vec<Vector3<f32>>,
    indices: &mut Vec<[u32; 3]>,
) {
    let (world_translation, world_rotation, world_scale) = compose(parent_transform, &node);

    if let Some(mesh) = node.mesh() {
        for primitive in mesh.primitives() {
            let reader = primitive.reader(|buffer| Some(&buffer_data[buffer.index()]));

            let base_index = vertices.len() as u32;
            if let Some(positions) = reader.read_positions() {
                for position in positions {
                    vertices.push(world_translation + world_rotation * world_scale.component_mul(&Vector3::from(position)));
                }
            }
            if let Some(indices_raw) = reader.read_indices() {
                let flat: Vec<u32> = indices_raw.into_u32().collect();
                for triangle in flat.chunks_exact(3) {
                    indices.push([base_index + triangle[0], base_index + triangle[1], base_index + triangle[2]]);
                }
            }
        }
    }

    for child in node.children() {
        collect_geometry(child, buffer_data, Some((world_translation, world_rotation, world_scale)), vertices, indices);
    }
}

/// Every triangle of the model file `path` (inside the assets folder) -
/// positions placed like they're drawn, and indices - for collision and the
/// tactical map's contours.
pub fn load_trimesh_geometry(path: &str) -> anyhow::Result<(Vec<Vector3<f32>>, Vec<[u32; 3]>)> {
    let file = pankarta_software::asset_manager::asset_path(path);
    let data = std::fs::read(&file)?;
    let gltf = Gltf::from_slice(&data)?;
    let buffer_data = gltf.buffers().map(|buffer| match buffer.source() {
        gltf::buffer::Source::Bin => Ok(gltf.blob.clone().unwrap_or_default()),
        gltf::buffer::Source::Uri(uri) => Ok(std::fs::read(file.parent().unwrap_or(Path::new("")).join(uri))?),
    }).collect::<anyhow::Result<Vec<Vec<u8>>>>()?;
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for scene in gltf.scenes() {
        for node in scene.nodes() {
            collect_geometry(node, &buffer_data, None, &mut vertices, &mut indices);
        }
    }
    Ok((vertices, indices))
}


/// A part of an object in a model file (see `part_with_material`): what the
/// engine calls it, and its vertices - each where the model places it, and
/// its texture coordinates.
pub struct Part {
    pub key: String,
    pub vertices: Vec<(Vector3<f32>, [f32; 2])>,
    /// Which way each vertex faces (in the model, as `vertices`) - empty when the model has no normals.
    pub normals: Vec<Vector3<f32>>,
}

/// The part of the object `node_name` in the model file at `path` drawn with
/// the glTF material `material`, as the engine names it: the object's name
/// for its first primitive, `<name>#prim<n>` for a later one (see the
/// engine's Model::set_part_material) - an MFD object's glass among its
/// bezel and buttons, say. Blender's copies of a material ("Screen.005")
/// count as it, when no part has it by its own name.
pub fn part_with_material(path: &Path, node_name: &str, material: &str) -> anyhow::Result<Part> {
    let data = std::fs::read(path)?;
    let gltf = Gltf::from_slice(&data)?;
    let buffer_data = gltf.buffers().map(|buffer| match buffer.source() {
        gltf::buffer::Source::Bin => Ok(gltf.blob.clone().unwrap_or_default()),
        gltf::buffer::Source::Uri(uri) => Ok(std::fs::read(path.parent().unwrap_or(Path::new("")).join(uri))?),
    }).collect::<anyhow::Result<Vec<Vec<u8>>>>()?;

    // The object, and how the model places it (its parents' transforms and its own)
    fn find<'a>(node: gltf::Node<'a>, name: &str, parent: Option<(Vector3<f32>, UnitQuaternion<f32>, Vector3<f32>)>) -> Option<(gltf::Node<'a>, (Vector3<f32>, UnitQuaternion<f32>, Vector3<f32>))> {
        let placed = compose(parent, &node);
        if node.name() == Some(name) {
            return Some((node, placed));
        }
        node.children().find_map(|child| find(child, name, Some(placed)))
    }
    let (node, (translation, rotation, scale)) = gltf
        .scenes()
        .flat_map(|scene| scene.nodes())
        .find_map(|node| find(node, node_name, None))
        .ok_or_else(|| anyhow::anyhow!("{} has no object named '{node_name}'", path.display()))?;
    let mesh = node.mesh().ok_or_else(|| anyhow::anyhow!("{}'s '{node_name}' has no mesh", path.display()))?;

    // Blender names a copied material "Screen.005": that's "Screen" too, if no part is "Screen" itself
    let blender_copy = |name: &str| {
        name.rsplit_once('.')
            .is_some_and(|(base, number)| base == material && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
    };
    let names: Vec<Option<&str>> = mesh.primitives().map(|primitive| primitive.material().name()).collect();
    let index = names
        .iter()
        .position(|name| *name == Some(material))
        .or_else(|| names.iter().position(|name| name.is_some_and(blender_copy)))
        .ok_or_else(|| anyhow::anyhow!("{}'s '{node_name}' has no part drawn with the material '{material}'", path.display()))?;

    let primitive = mesh.primitives().nth(index).expect("found above");
    let reader = primitive.reader(|buffer| Some(&buffer_data[buffer.index()]));
    let positions: Vec<Vector3<f32>> = reader
        .read_positions()
        .map(|points| points.map(|point| translation + rotation * scale.component_mul(&Vector3::from(point))).collect())
        .unwrap_or_default();
    let uvs: Vec<[f32; 2]> = reader.read_tex_coords(0).map(|uvs| uvs.into_f32().collect()).unwrap_or_default();
    let normals: Vec<Vector3<f32>> = reader
        .read_normals()
        .map(|normals| normals.map(|normal| (rotation * Vector3::from(normal)).normalize()).collect())
        .unwrap_or_default();
    Ok(Part {
        key: if index == 0 { node_name.to_owned() } else { format!("{node_name}#prim{index}") },
        vertices: positions.into_iter().zip(uvs).collect(),
        normals,
    })
}

#[cfg(test)]
mod part_tests {
    use super::*;

    #[test]
    fn the_f16s_left_mfd_glass_is_the_objects_21st_part() {
        let path = Path::new("assets/planes/f16/model/f16.glb");
        let glass = part_with_material(path, "mfd-l", "Screen").unwrap();
        assert_eq!(glass.key, "mfd-l#prim20");
        assert_eq!(glass.vertices.len(), 4, "a quad, with its texture coordinates");
        // Its "Screen.005", Blender's copy
        assert_eq!(part_with_material(path, "mfd-r", "Screen").unwrap().key, "mfd-r#prim20");
        assert!(part_with_material(path, "mfd-l", "Velvet").is_err());
        assert!(part_with_material(path, "mfd-x", "Screen").is_err());
    }
}
