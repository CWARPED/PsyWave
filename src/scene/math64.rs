//! Vecteurs en 64 bits, pour les positions que le 32 bits arrondirait trop.
use super::orbit::V3;

pub type D3 = [f64; 3];
pub const X: D3 = [1.0, 0.0, 0.0];
pub const Y: D3 = [0.0, 1.0, 0.0];
pub const Z: D3 = [0.0, 0.0, 1.0];

pub fn dot64(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
/// `a + b * k`
pub fn offset(a: D3, b: D3, k: f64) -> D3 {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}
/// Reflet de `v` par le miroir de normale `n`, qui passe par l'origine.
pub fn reflect(v: D3, n: D3) -> D3 {
    offset(v, n, -2.0 * dot64(v, n))
}
pub fn to64(a: V3) -> D3 {
    a.map(f64::from)
}
pub fn to32(a: D3) -> V3 {
    a.map(|v| v as f32)
}
