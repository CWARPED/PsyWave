//! Résolution de rendu automatique : vise un temps par image, change en douceur.
pub struct Adapt {
    /// Part de la résolution finale réellement calculée (par côté).
    pub scale: f32,
    pub min: f32,
    pub max: f32,
    pub budget_ms: f32,
    pub enabled: bool,
    sum: f32,
    count: u32,
    good: u32,
}
impl Adapt {
    pub fn new() -> Self {
        Self {
            scale: 0.75,
            min: 0.4,
            max: 1.0,
            budget_ms: 1000.0 / 60.0 * 0.75,
            enabled: true,
            sum: 0.0,
            count: 0,
            good: 0,
        }
    }
    pub fn sample(&mut self, ms: f32) {
        self.sum += ms;
        self.count += 1;
        // Grosse surcharge : on réagit sans attendre la fin de la moyenne.
        let urgent = self.count >= 3 && self.sum / self.count as f32 > self.budget_ms * 1.4;
        if self.count < 16 && !urgent {
            return;
        }
        let ratio = self.budget_ms / (self.sum / self.count as f32).max(0.01);
        self.sum = 0.0;
        self.count = 0;
        if !self.enabled {
            return;
        }
        if ratio < 1.0 {
            self.good = 0;
            self.scale *= ratio.sqrt().max(0.8);
        } else if ratio > 1.25 {
            // On ne remonte qu'après confirmation, par petits pas : pas d'effet de pompe.
            self.good += 1;
            if self.good >= 3 {
                self.scale *= (ratio / 1.12).sqrt().min(1.04);
            }
        }
        self.scale = self.scale.clamp(self.min, self.max);
    }
}
impl Default for Adapt {
    fn default() -> Self {
        Self::new()
    }
}
#[test]
fn se_cale_sous_le_budget_et_y_reste() {
    let mut a = Adapt::new();
    a.budget_ms = 6.0;
    let mut late = vec![];
    for i in 0..4000 {
        a.sample(1.0 + 14.0 * a.scale * a.scale); // carte trop lente pour 100 %
        if i > 3000 {
            late.push(a.scale);
        }
    }
    let (lo, hi) = late.iter().fold((9.0f32, 0.0f32), |(l, h), s| (l.min(*s), h.max(*s)));
    assert!(1.0 + 14.0 * hi * hi <= 6.1 && hi - lo < 0.01, "{lo} {hi}");
}
