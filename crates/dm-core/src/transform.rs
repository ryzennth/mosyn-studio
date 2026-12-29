use serde::{Deserialize, Serialize};

use crate::keyframe::Keyable;
use crate::math::{Color, Mat4, Vec2, Vec3};

/// Evaluated transform at a specific timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub location: Vec3,
    pub pivot: Vec2,
    pub scale: Vec2,
    pub orientation: f32,
    pub size: f32,
    pub rotation: f32,
    pub opacity: f32,
    pub skew: Vec2,
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform {
    pub const IDENTITY: Self = Self {
        location: Vec3::ZERO,
        pivot: Vec2::ZERO,
        scale: Vec2::ONE,
        orientation: 0.0,
        size: 1.0,
        rotation: 0.0,
        opacity: 1.0,
        skew: Vec2::ZERO,
    };

    /// Computes local TRS + skew + pivot 4x4 matrix in column-major order.
    pub fn local_matrix(&self) -> Mat4 {
        let translate = Mat4::translation(self.location.x, self.location.y, self.location.z);
        let rot = Mat4::rotation_z((self.rotation + self.orientation).to_radians());
        let skew = Mat4::skew_2d(self.skew.x.to_radians(), self.skew.y.to_radians());
        let scale = Mat4::scale(
            self.scale.x * self.size,
            self.scale.y * self.size,
            self.size,
        );
        let pivot_inv = Mat4::translation(-self.pivot.x, -self.pivot.y, 0.0);
        translate.mul(rot).mul(skew).mul(scale).mul(pivot_inv)
    }
}

/// Keyframed transform attached to a scene element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyableTransform {
    pub location: Keyable<Vec3>,
    pub pivot: Keyable<Vec2>,
    pub scale: Keyable<Vec2>,
    pub orientation: Keyable<f32>,
    pub size: Keyable<f32>,
    pub rotation: Keyable<f32>,
    pub opacity: Keyable<f32>,
    pub skew: Keyable<Vec2>,
}

impl Default for KeyableTransform {
    fn default() -> Self {
        Self {
            location: Keyable::constant(Vec3::ZERO),
            pivot: Keyable::constant(Vec2::ZERO),
            scale: Keyable::constant(Vec2::ONE),
            orientation: Keyable::constant(0.0),
            size: Keyable::constant(1.0),
            rotation: Keyable::constant(0.0),
            opacity: Keyable::constant(1.0),
            skew: Keyable::constant(Vec2::ZERO),
        }
    }
}

impl KeyableTransform {
    pub fn evaluate(&self, local_time_ms: f64) -> Transform {
        Transform {
            location: self.location.evaluate(local_time_ms),
            pivot: self.pivot.evaluate(local_time_ms),
            scale: self.scale.evaluate(local_time_ms),
            orientation: self.orientation.evaluate(local_time_ms),
            size: self.size.evaluate(local_time_ms),
            rotation: self.rotation.evaluate(local_time_ms),
            opacity: self.opacity.evaluate(local_time_ms).clamp(0.0, 1.0),
            skew: self.skew.evaluate(local_time_ms),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraType {
    #[default]
    Perspective,
    Orthographic,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CameraProperties {
    pub camera_type: CameraType,
    pub fov: Keyable<f32>,
    pub focus_blur_enabled: bool,
    pub focus_blur_strength: Keyable<f32>,
    pub focus_depth_of_field: Keyable<f32>,
    pub focus_distance: Keyable<f32>,
    pub fog_enabled: bool,
    pub fog_color: Keyable<Color>,
    pub fog_near_z: Keyable<f32>,
    pub fog_far_z: Keyable<f32>,
}

impl CameraProperties {
    /// Computes the camera distance where the composition plane (`z = 0`) fills `height` exactly.
    pub fn plane_distance(height: f32, fov_deg: f32) -> f32 {
        let half_fov = fov_deg.clamp(10.0, 140.0).to_radians() * 0.5;
        (height.max(1.0) * 0.5) / half_fov.tan().max(1e-4)
    }

    /// Computes Gaussian blur radius (pixels) for depth-of-field at `layer_z`.
    pub fn dof_blur_radius(&self, local_t_ms: f64, layer_z: f32) -> f32 {
        if !self.focus_blur_enabled {
            return 0.0;
        }
        let strength = self.focus_blur_strength.evaluate(local_t_ms).max(0.0);
        let focus_dist = self.focus_distance.evaluate(local_t_ms);
        let dof = self.focus_depth_of_field.evaluate(local_t_ms).max(1.0);
        let delta = (layer_z.abs() - (focus_dist - 1000.0).abs()).abs();
        let excess = (delta - dof * 0.5).max(0.0);
        (excess / dof).clamp(0.0, 1.0) * strength
    }

    /// Computes linear fog blend factor `[0, 1]` for a layer at camera distance `depth`.
    pub fn fog_factor(&self, local_t_ms: f64, depth: f32) -> f32 {
        if !self.fog_enabled {
            return 0.0;
        }
        let near = self.fog_near_z.evaluate(local_t_ms);
        let far = self.fog_far_z.evaluate(local_t_ms).max(near + 1.0);
        ((depth - near) / (far - near)).clamp(0.0, 1.0)
    }
}

impl Default for CameraProperties {
    fn default() -> Self {
        Self {
            camera_type: CameraType::Perspective,
            fov: Keyable::constant(45.0),
            focus_blur_enabled: false,
            focus_blur_strength: Keyable::constant(0.0),
            focus_depth_of_field: Keyable::constant(100.0),
            focus_distance: Keyable::constant(1000.0),
            fog_enabled: false,
            fog_color: Keyable::constant(Color::BLACK),
            fog_near_z: Keyable::constant(500.0),
            fog_far_z: Keyable::constant(3000.0),
        }
    }
}
