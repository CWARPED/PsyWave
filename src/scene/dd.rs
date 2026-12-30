//! Nombre à ~31 chiffres (deux f64). Le f64 seul s'épuise vers un zoom de 10^13.
use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy, Debug, Default)]
pub struct Dd(pub f64, pub f64);

fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let s = a + b;
    let bb = s - a;
    (s, (a - (s - bb)) + (b - bb))
}
fn split(a: f64) -> (f64, f64) {
    let t = 134217729.0 * a;
    let h = t - (t - a);
    (h, a - h)
}
impl From<f64> for Dd {
    fn from(x: f64) -> Self {
        Dd(x, 0.0)
    }
}
impl Add for Dd {
    type Output = Dd;
    fn add(self, o: Dd) -> Dd {
        let (s, e) = two_sum(self.0, o.0);
        let e = e + self.1 + o.1;
        let h = s + e;
        Dd(h, e - (h - s))
    }
}
impl Sub for Dd {
    type Output = Dd;
    fn sub(self, o: Dd) -> Dd {
        self + Dd(-o.0, -o.1)
    }
}
impl Mul for Dd {
    type Output = Dd;
    fn mul(self, o: Dd) -> Dd {
        let p = self.0 * o.0;
        let ((ah, al), (bh, bl)) = (split(self.0), split(o.0));
        let e = ((ah * bh - p) + ah * bl + al * bh) + al * bl;
        let e = e + self.0 * o.1 + self.1 * o.0;
        let h = p + e;
        Dd(h, e - (h - p))
    }
}

#[test]
fn garde_les_petits_ecarts() {
    let x = Dd::from(0.3) + Dd::from(1e-25);
    assert!(((x - Dd::from(0.3)).0 - 1e-25).abs() < 1e-32);
    let sq = x * x - Dd::from(0.3) * Dd::from(0.3);
    assert!((sq.0 - 6e-26).abs() < 1e-31);
}
