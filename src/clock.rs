//! Durée d'image lissée : un micro-retard du système ne se voit pas dans le mouvement.

pub struct Clock {
    /// Durée moyenne d'une image, et temps réel pas encore rendu à la scène.
    mean: f32,
    debt: f32,
}
impl Default for Clock {
    fn default() -> Self {
        Self { mean: 1.0 / 60.0, debt: 0.0 }
    }
}
impl Clock {
    /// `real` : secondes depuis l'image précédente. Renvoie celles à faire avancer.
    pub fn tick(&mut self, real: f32) -> f32 {
        self.debt += real.min(0.25);
        self.mean += (real.min(0.1) - self.mean) * 0.1;
        let dt = (self.mean + 0.1 * (self.debt - self.mean)).clamp(0.0, 0.1);
        self.debt -= dt;
        dt
    }
}

/// Le temps rendu à la scène suit le temps réel, sans à-coup sur un retard isolé.
#[test]
fn un_retard_isole_ne_se_voit_pas() {
    let mut c = Clock::default();
    let (mut real, mut given) = (0.0, 0.0);
    for i in 0..600 {
        let t = if i % 100 == 50 { 0.033 } else { 1.0 / 60.0 };
        let dt = c.tick(t);
        (real, given) = (real + t, given + dt);
        assert!((dt - 1.0 / 60.0).abs() < 0.005, "image {i} : {dt}");
    }
    assert!((real - given).abs() < 0.03, "{real} contre {given}");
}
