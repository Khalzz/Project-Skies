/*
    The weapon's look: its model file and how it's scaled and turned to face the game's way.
*/

use serde::Deserialize;

/// `model: ( ... )` - the same fields as a plane's.
#[derive(Clone, Debug, Deserialize)]
pub struct ProjectileModel {
    /// Relative to the weapon's folder in data.ron - resolved to its full
    /// path when read (`assets/weapons/missiles/aim-9x/model/aim-9x.glb`).
    pub model: String,
    /// Optional - 1.0 when left out.
    #[serde(default = "one")]
    pub scale: f32,
    /// Optional - meshes drawn two-sided (no backface culling).
    #[serde(default)]
    pub double_sided: Vec<String>,
    /// Optional - how the model is turned to face the game's way (nose
    /// +Z, up +Y), degrees about X, Y and Z. Blender's glTF export turns
    /// its +Y into -Z, so a model built pointing +Y in Blender comes out
    /// backwards: `(0.0, 180.0, 0.0)` turns it round.
    #[serde(default)]
    pub rotation: (f32, f32, f32),
}

impl ProjectileModel {
    /// `rotation` as a rotation.
    pub fn rotation(&self) -> nalgebra::UnitQuaternion<f32> {
        let (x, y, z) = self.rotation;
        nalgebra::UnitQuaternion::from_euler_angles(x.to_radians(), y.to_radians(), z.to_radians())
    }
}

fn one() -> f32 { 1.0 }
