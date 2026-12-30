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
    /// Part du budget utilisable : baisse quand d'autres programmes occupent la carte.
    share: f32,
    calm: u32,
    tries: u32,
    before: f32,
    pause: u32,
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
            share: 1.0,
            calm: 0,
            tries: 0,
            before: 0.0,
            pause: 0,
        }
    }

    /// Une fois par seconde : images/s obtenues et part d'images en retard. Le temps de
    /// calcul ne dit pas tout : une carte partagée peut nous faire attendre.
    pub fn pacing(&mut self, fps: f32, late: f32) {
        if self.pause > 0 {
            self.pause -= 1;
        } else if late > 0.06 {
            self.calm = 0;
            if self.tries == 0 {
                self.before = fps;
            }
            self.tries += 1;
            self.share = (self.share * 0.8).max(0.3);
            if self.tries >= 6 {
                // Alléger n'a rien changé : le frein est ailleurs, on rend la netteté.
                if fps < self.before * 1.05 {
                    self.share = 1.0;
                    self.pause = 60;
                }
                self.tries = 0;
            }
        } else {
            self.calm += 1;
            if self.calm >= 8 {
                self.calm = 5;
                self.tries = 0;
                self.share = (self.share * 1.04).min(1.0);
            }
        }
    }
    /// Une fois par seconde, quand le temps de calcul n'est pas mesurable (WebGL) : on ne
    /// voit que les retards. Une remontée qui échoue fait attendre plus longtemps la suivante.
    pub fn blind(&mut self, late: f32) {
        if !self.enabled {
            return;
        }
        if late > 0.06 {
            self.scale *= if late > 0.4 { 0.75 } else { 0.9 };
            self.tries = if self.calm < 4 { (self.tries + 1).min(5) } else { self.tries };
            self.calm = 0;
        } else {
            self.calm += 1;
            if self.calm >= 4 << self.tries {
                self.scale *= 1.06;
                self.calm = 0;
            }
        }
        self.scale = self.scale.clamp(self.min, self.max);
    }
    pub fn sample(&mut self, ms: f32) {
        self.sum += ms;
        self.count += 1;
        // Grosse surcharge : on réagit sans attendre la fin de la moyenne.
        let urgent = self.count >= 3 && self.sum / self.count as f32 > self.budget_ms * self.share * 1.4;
        if self.count < 16 && !urgent {
            return;
        }
        let ratio = self.budget_ms * self.share / (self.sum / self.count as f32).max(0.01);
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

#[test]
fn carte_partagee_on_allege_puis_on_revient() {
    let mut a = Adapt::new();
    a.budget_ms = 12.0;
    a.scale = 1.0;
    // Notre image prend 8 ms, mais un autre programme en prend autant avant la nôtre.
    let run = |a: &mut Adapt, other: f32, secs: usize| {
        let mut fps = 0.0;
        for _ in 0..secs {
            let ms = 1.0 + 7.0 * a.scale * a.scale;
            fps = (1000.0 / (ms + other)).min(60.0);
            (0..fps as usize).for_each(|_| a.sample(ms));
            a.pacing(fps, 1.0 - fps / 60.0);
        }
        fps
    };
    assert!(run(&mut a, 12.0, 60) > 56.0);
    run(&mut a, 0.0, 200);
    assert!(a.scale > 0.95, "{}", a.scale);
    // Frein sans rapport avec la carte : la netteté ne doit pas être sacrifiée.
    let mut b = Adapt::new();
    b.budget_ms = 12.0;
    for _ in 0..40 {
        (0..40).for_each(|_| b.sample(1.0 + 7.0 * b.scale * b.scale));
        b.pacing(40.0, 0.5);
    }
    assert!(b.scale > 0.95, "{}", b.scale);
}
