//! Nombre à virgule fixe, aussi précis qu'on veut : sans lui, un zoom s'arrête quand le
//! 64 bits n'a plus de chiffres.

/// Signe et grandeur. Morceaux de 32 bits, du plus petit au plus grand ; le dernier est la
/// partie entière.
#[derive(Clone, Debug, PartialEq)]
pub struct Big {
    neg: bool,
    m: Vec<u32>,
}
impl Big {
    pub fn new(v: f64, limbs: usize) -> Self {
        let mut m = vec![0u32; limbs];
        let bits = v.abs().to_bits();
        if v != 0.0 && bits >> 52 != 0 {
            let mant = (bits & ((1 << 52) - 1) | 1 << 52) as u128;
            let at = (bits >> 52) as i64 - 1075 + 32 * (limbs as i64 - 1);
            let (mant, at) = if at < 0 { (mant.checked_shr(-at as u32).unwrap_or(0), 0) } else { (mant, at as usize) };
            let wide = mant << (at % 32);
            for i in 0..3 {
                if let Some(l) = m.get_mut(at / 32 + i) {
                    *l = (wide >> (32 * i)) as u32;
                }
            }
        }
        Self { neg: v < 0.0, m }
    }
    pub fn limbs(&self) -> usize {
        self.m.len()
    }
    /// Même valeur avec plus ou moins de chiffres.
    pub fn resized(&self, limbs: usize) -> Self {
        let n = self.m.len();
        let m = (0..limbs).map(|i| (i + n).checked_sub(limbs).map_or(0, |j| self.m[j])).collect();
        Self { neg: self.neg, m }
    }
    pub fn get(&self) -> f64 {
        let n = self.m.len();
        let Some(top) = self.m.iter().rposition(|l| *l != 0) else { return 0.0 };
        let v = (top.saturating_sub(2)..=top)
            .map(|i| f64::from(self.m[i]) * 2f64.powi(32 * (i as i32 - n as i32 + 1)))
            .sum::<f64>();
        if self.neg { -v } else { v }
    }
    pub fn add(&self, o: &Self) -> Self {
        let n = self.m.len();
        if self.neg == o.neg {
            let mut c = 0u64;
            let m = (0..n)
                .map(|i| {
                    c += u64::from(self.m[i]) + u64::from(o.m[i]);
                    let l = c as u32;
                    c >>= 32;
                    l
                })
                .collect();
            return Self { neg: self.neg, m };
        }
        let (a, b) = if self.m.iter().rev().ge(o.m.iter().rev()) { (self, o) } else { (o, self) };
        let mut c = 0i64;
        let m = (0..n)
            .map(|i| {
                c += i64::from(a.m[i]) - i64::from(b.m[i]);
                let l = c as u32;
                c >>= 32;
                l
            })
            .collect();
        Self { neg: a.neg, m }
    }
    pub fn minus(&self) -> Self {
        Self { neg: !self.neg, m: self.m.clone() }
    }
    pub fn twice(&self) -> Self {
        self.add(self)
    }
    pub fn mul(&self, o: &Self) -> Self {
        let n = self.m.len();
        let mut p = vec![0u32; 2 * n];
        for i in 0..n {
            let mut c = 0u64;
            // Les produits bien trop petits pour compter sont sautés.
            for j in n.saturating_sub(i + 3)..n {
                c += u64::from(self.m[i]) * u64::from(o.m[j]) + u64::from(p[i + j]);
                p[i + j] = c as u32;
                c >>= 32;
            }
            p[i + n] = c as u32;
        }
        Self { neg: self.neg != o.neg, m: p[n - 1..2 * n - 1].to_vec() }
    }
}

#[test]
fn calcule_juste_a_toute_echelle() {
    for limbs in [3, 6, 34] {
        for (a, b) in [(1.5, -0.7), (-0.743, 0.131), (7.25, 3.0), (-1e-7, 2e-9), (0.3, 0.3)] {
            let (x, y) = (Big::new(a, limbs), Big::new(b, limbs));
            assert!((x.get() - a).abs() < 1e-16 && (x.add(&y).get() - (a + b)).abs() < 1e-15);
            assert!((x.mul(&y).get() - a * b).abs() < 1e-14, "{limbs} {a} {b}");
        }
    }
    let one = Big::new(1.0, 34);
    let x = one.add(&Big::new(3e-250, 34));
    let gap = x.mul(&x).add(&one.minus()).get();
    assert!((gap / 6e-250 - 1.0).abs() < 1e-12);
    assert_eq!(x.resized(40).add(&one.resized(40).minus()).get(), x.add(&one.minus()).get());
}
