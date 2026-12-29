use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// Linear interpolation trait used by keyframes and animators.
pub trait Lerp: Clone {
    fn lerp(&self, other: &Self, t: f32) -> Self;
}

impl Lerp for f32 {
    #[inline]
    fn lerp(&self, other: &Self, t: f32) -> Self {
        self + (other - self) * t
    }
}

impl Lerp for f64 {
    #[inline]
    fn lerp(&self, other: &Self, t: f32) -> Self {
        self + (other - self) * f64::from(t)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };
    pub const ONE: Self = Self { x: 1.0, y: 1.0 };

    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    #[inline]
    pub fn distance(self, other: Self) -> f32 {
        Self::new(self.x - other.x, self.y - other.y).length()
    }

    #[inline]
    pub fn normalized(self) -> Self {
        let len = self.length();
        if len > 1e-6 {
            Self::new(self.x / len, self.y / len)
        } else {
            Self::ZERO
        }
    }
}

impl Lerp for Vec2 {
    #[inline]
    fn lerp(&self, other: &Self, t: f32) -> Self {
        Self::new(self.x.lerp(&other.x, t), self.y.lerp(&other.y, t))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    pub const ONE: Self = Self {
        x: 1.0,
        y: 1.0,
        z: 1.0,
    };

    #[inline]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }
}

impl Lerp for Vec3 {
    #[inline]
    fn lerp(&self, other: &Self, t: f32) -> Self {
        Self::new(
            self.x.lerp(&other.x, t),
            self.y.lerp(&other.y, t),
            self.z.lerp(&other.z, t),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Vec4 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Vec4 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 0.0,
    };

    #[inline]
    pub const fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }
}

impl Lerp for Vec4 {
    #[inline]
    fn lerp(&self, other: &Self, t: f32) -> Self {
        Self::new(
            self.x.lerp(&other.x, t),
            self.y.lerp(&other.y, t),
            self.z.lerp(&other.z, t),
            self.w.lerp(&other.w, t),
        )
    }
}

/// Unit quaternion `(x, y, z, w)` for smooth 3D rotation interpolation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Default for Quat {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quat {
    pub const IDENTITY: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };

    pub const fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }

    pub fn from_euler_z_deg(deg: f32) -> Self {
        let half = deg.to_radians() * 0.5;
        Self::new(0.0, 0.0, half.sin(), half.cos())
    }

    pub fn normalized(self) -> Self {
        let len = (self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w).sqrt();
        if len > 1e-6 {
            Self::new(self.x / len, self.y / len, self.z / len, self.w / len)
        } else {
            Self::IDENTITY
        }
    }

    /// Spherical linear interpolation between two quaternions.
    pub fn slerp(self, other: Self, t: f32) -> Self {
        let a = self.normalized();
        let mut b = other.normalized();
        let mut dot = a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w;
        if dot < 0.0 {
            dot = -dot;
            b = Self::new(-b.x, -b.y, -b.z, -b.w);
        }
        if dot > 0.9995 {
            return Self::new(
                a.x.lerp(&b.x, t),
                a.y.lerp(&b.y, t),
                a.z.lerp(&b.z, t),
                a.w.lerp(&b.w, t),
            )
            .normalized();
        }
        let theta_0 = dot.clamp(-1.0, 1.0).acos();
        let theta = theta_0 * t;
        let sin_theta = theta.sin();
        let sin_theta_0 = theta_0.sin();
        let s0 = theta.cos() - dot * sin_theta / sin_theta_0;
        let s1 = sin_theta / sin_theta_0;
        Self::new(
            s0 * a.x + s1 * b.x,
            s0 * a.y + s1 * b.y,
            s0 * a.z + s1 * b.z,
            s0 * a.w + s1 * b.w,
        )
        .normalized()
    }
}

impl Lerp for Quat {
    #[inline]
    fn lerp(&self, other: &Self, t: f32) -> Self {
        self.slerp(*other, t)
    }
}

/// Column-major 4x4 matrix (WGSL-compatible layout).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Mat4 {
    pub cols: [[f32; 4]; 4],
}

impl Default for Mat4 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Mat4 {
    pub const IDENTITY: Self = Self {
        cols: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
    };

    pub fn translation(x: f32, y: f32, z: f32) -> Self {
        let mut m = Self::IDENTITY;
        m.cols[3] = [x, y, z, 1.0];
        m
    }

    pub fn scale(sx: f32, sy: f32, sz: f32) -> Self {
        let mut m = Self::IDENTITY;
        m.cols[0][0] = sx;
        m.cols[1][1] = sy;
        m.cols[2][2] = sz;
        m
    }

    pub fn rotation_z(radians: f32) -> Self {
        let (s, c) = radians.sin_cos();
        let mut m = Self::IDENTITY;
        m.cols[0][0] = c;
        m.cols[0][1] = s;
        m.cols[1][0] = -s;
        m.cols[1][1] = c;
        m
    }

    /// 2D skew in radians (x = horizontal shear, y = vertical shear).
    pub fn skew_2d(skew_x_rad: f32, skew_y_rad: f32) -> Self {
        let mut m = Self::IDENTITY;
        m.cols[1][0] = skew_x_rad.tan();
        m.cols[0][1] = skew_y_rad.tan();
        m
    }

    #[inline]
    pub fn mul(self, rhs: Self) -> Self {
        let mut out = [[0.0_f32; 4]; 4];
        for c in 0..4 {
            for r in 0..4 {
                out[c][r] = (0..4).map(|k| self.cols[k][r] * rhs.cols[c][k]).sum();
            }
        }
        Self { cols: out }
    }

    #[inline]
    pub fn transform_point(self, p: Vec3) -> Vec3 {
        let x = self.cols[0][0] * p.x
            + self.cols[1][0] * p.y
            + self.cols[2][0] * p.z
            + self.cols[3][0];
        let y = self.cols[0][1] * p.x
            + self.cols[1][1] * p.y
            + self.cols[2][1] * p.z
            + self.cols[3][1];
        let z = self.cols[0][2] * p.x
            + self.cols[1][2] * p.y
            + self.cols[2][2] * p.z
            + self.cols[3][2];
        let w = self.cols[0][3] * p.x
            + self.cols[1][3] * p.y
            + self.cols[2][3] * p.z
            + self.cols[3][3];
        if w.abs() > 1e-6 && (w - 1.0).abs() > 1e-6 {
            Vec3::new(x / w, y / w, z / w)
        } else {
            Vec3::new(x, y, z)
        }
    }

    #[inline]
    pub fn transform_point_2d(self, p: Vec2) -> Vec2 {
        let v = self.transform_point(Vec3::new(p.x, p.y, 0.0));
        Vec2::new(v.x, v.y)
    }

    /// Right-handed perspective projection matrix mapping depth into WebGPU clip Z `[0, 1]`.
    pub fn perspective(fov_deg: f32, aspect: f32, near: f32, far: f32) -> Self {
        let fov_rad = fov_deg.clamp(10.0, 140.0).to_radians();
        let f = 1.0 / (fov_rad * 0.5).tan();
        let a = aspect.max(0.01);
        let n = near.max(0.1);
        let fa = far.max(n + 1.0);
        Self {
            cols: [
                [f / a, 0.0, 0.0, 0.0],
                [0.0, -f, 0.0, 0.0], // Flip Y for top-down canvas coordinates
                [0.0, 0.0, fa / (n - fa), -1.0],
                [0.0, 0.0, (fa * n) / (n - fa), 0.0],
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn contains(self, p: Vec2) -> bool {
        p.x >= self.x && p.x <= self.x + self.width && p.y >= self.y && p.y <= self.y + self.height
    }
}

/// Straight (non-premultiplied) sRGB RGBA color stored in `[0.0, 1.0]` for editing & serialization.
///
/// Rendering MUST convert via [`Color::to_linear_premultiplied`] so all GPU passes stay
/// in **linear color space with premultiplied alpha** (no dark fringe / gamma artifacts).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Default for Color {
    fn default() -> Self {
        Self::WHITE
    }
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba(0.0, 0.0, 0.0, 0.0);
    pub const BLACK: Self = Self::rgba(0.0, 0.0, 0.0, 1.0);
    pub const WHITE: Self = Self::rgba(1.0, 1.0, 1.0, 1.0);

    #[inline]
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    #[inline]
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self::rgba(r, g, b, 1.0)
    }

    pub fn from_rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self::rgba(
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
            f32::from(a) / 255.0,
        )
    }

    pub fn from_hex(hex: &str) -> Result<Self, CoreError> {
        let s = hex.trim().trim_start_matches('#');
        match s.len() {
            6 => {
                let r = u8::from_str_radix(&s[0..2], 16)
                    .map_err(|_| CoreError::InvalidColorHex(hex.to_string()))?;
                let g = u8::from_str_radix(&s[2..4], 16)
                    .map_err(|_| CoreError::InvalidColorHex(hex.to_string()))?;
                let b = u8::from_str_radix(&s[4..6], 16)
                    .map_err(|_| CoreError::InvalidColorHex(hex.to_string()))?;
                Ok(Self::from_rgba8(r, g, b, 255))
            }
            8 => {
                let r = u8::from_str_radix(&s[0..2], 16)
                    .map_err(|_| CoreError::InvalidColorHex(hex.to_string()))?;
                let g = u8::from_str_radix(&s[2..4], 16)
                    .map_err(|_| CoreError::InvalidColorHex(hex.to_string()))?;
                let b = u8::from_str_radix(&s[4..6], 16)
                    .map_err(|_| CoreError::InvalidColorHex(hex.to_string()))?;
                let a = u8::from_str_radix(&s[6..8], 16)
                    .map_err(|_| CoreError::InvalidColorHex(hex.to_string()))?;
                Ok(Self::from_rgba8(r, g, b, a))
            }
            _ => Err(CoreError::InvalidColorHex(hex.to_string())),
        }
    }

    pub fn to_hex(self) -> String {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02X}{:02X}{:02X}{:02X}", q(self.r), q(self.g), q(self.b), q(self.a))
    }

    #[inline]
    pub fn srgb_to_linear_channel(c: f32) -> f32 {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    #[inline]
    pub fn linear_to_srgb_channel(c: f32) -> f32 {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    }

    /// Converts sRGB straight alpha to **linear premultiplied RGBA** (`[r*a, g*a, b*a, a]`).
    #[inline]
    pub fn to_linear_premultiplied(self) -> [f32; 4] {
        let a = self.a.clamp(0.0, 1.0);
        [
            Self::srgb_to_linear_channel(self.r) * a,
            Self::srgb_to_linear_channel(self.g) * a,
            Self::srgb_to_linear_channel(self.b) * a,
            a,
        ]
    }

    /// Converts **linear premultiplied RGBA** back to straight sRGB [`Color`].
    #[inline]
    pub fn from_linear_premultiplied(px: [f32; 4]) -> Self {
        let a = px[3].clamp(0.0, 1.0);
        if a <= 1e-6 {
            return Self::TRANSPARENT;
        }
        Self::rgba(
            Self::linear_to_srgb_channel(px[0] / a),
            Self::linear_to_srgb_channel(px[1] / a),
            Self::linear_to_srgb_channel(px[2] / a),
            a,
        )
    }

    /// Converts HSV (`h` in `[0, 360)`, `s`/`v`/`a` in `[0, 1]`) to sRGB [`Color`].
    pub fn from_hsv(h_deg: f32, s: f32, v: f32, a: f32) -> Self {
        let h = h_deg.rem_euclid(360.0) / 60.0;
        let s = s.clamp(0.0, 1.0);
        let v = v.clamp(0.0, 1.0);
        let c = v * s;
        let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
        let (r1, g1, b1) = match h.floor() as i32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = v - c;
        Self::rgba(r1 + m, g1 + m, b1 + m, a.clamp(0.0, 1.0))
    }

    /// Converts sRGB [`Color`] to `(h_deg, s, v, a)`.
    pub fn to_hsv(self) -> (f32, f32, f32, f32) {
        let r = self.r.clamp(0.0, 1.0);
        let g = self.g.clamp(0.0, 1.0);
        let b = self.b.clamp(0.0, 1.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;
        let h = if delta < 1e-6 {
            0.0
        } else if (max - r).abs() < 1e-6 {
            60.0 * (((g - b) / delta).rem_euclid(6.0))
        } else if (max - g).abs() < 1e-6 {
            60.0 * (((b - r) / delta) + 2.0)
        } else {
            60.0 * (((r - g) / delta) + 4.0)
        };
        let s = if max < 1e-6 { 0.0 } else { delta / max };
        (h, s, max, self.a.clamp(0.0, 1.0))
    }
}

impl Lerp for Color {
    /// Interpolates in **linear premultiplied space** to prevent muddy midpoints.
    fn lerp(&self, other: &Self, t: f32) -> Self {
        let a = self.to_linear_premultiplied();
        let b = other.to_linear_premultiplied();
        Self::from_linear_premultiplied([
            a[0].lerp(&b[0], t),
            a[1].lerp(&b[1], t),
            a[2].lerp(&b[2], t),
            a[3].lerp(&b[3], t),
        ])
    }
}
