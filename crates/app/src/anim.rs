//! Federn für weiche Animationen im Stil von Apple (SwiftUI `.spring(response:dampingFraction:)`).

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub v: f32,
    vel: f32,
}

impl Spring {
    pub const fn new(v: f32) -> Self {
        Spring { v, vel: 0.0 }
    }

    /// Sofort auf einen Wert setzen (ohne Animation)
    pub fn snap(&mut self, v: f32) {
        self.v = v;
        self.vel = 0.0;
    }

    /// Einen Schritt Richtung `target`. `response` = Dauer einer Schwingung in Sekunden,
    /// `damping` = 1.0 ohne Nachschwingen, kleiner = leicht federnd. Gibt zurück, ob sie sich noch bewegt.
    pub fn step(&mut self, target: f32, dt: f32, response: f32, damping: f32) -> bool {
        if self.v == target && self.vel == 0.0 {
            return false;
        }
        let w = std::f32::consts::TAU / response.max(0.01);
        let (k, c) = (w * w, 2.0 * damping * w);
        let mut t = dt.min(0.1);
        while t > 0.0 {
            let h = t.min(0.004);
            let a = k * (target - self.v) - c * self.vel;
            self.vel += a * h;
            self.v += self.vel * h;
            t -= h;
        }
        if (target - self.v).abs() < 0.0015 && self.vel.abs() < 0.02 {
            self.snap(target);
            false
        } else {
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kommt_an() {
        let mut s = Spring::new(0.0);
        let mut n = 0;
        while s.step(1.0, 1.0 / 60.0, 0.35, 0.8) {
            n += 1;
            assert!(n < 200);
        }
        assert_eq!(s.v, 1.0);
    }
}
