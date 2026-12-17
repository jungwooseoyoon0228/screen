//! Alle iPhone-Modelle mit echten Maßen, Bildschirm und Gehäusefarben.
//!
//! Quellen (Stand 09.12.2026): Apple Technische Daten, everymac.com (Modellkennungen).
//! Eckradien aus den iOS-Bildschirmmaßen (Punkte). Farbwerte sind Näherungen der Rahmenfarbe.
//! AirPlay meldet nur die Modellkennung (z. B. "iPhone18,1"), keine Gehäusefarbe:
//! Die Farbe wählt man im Einstellungsmenü, sie wird je Modell gespeichert.

use crate::ui::Style;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Farbe {
    pub name: &'static str,
    /// Rahmen (Metallkante, Tasten)
    pub rand: u32,
    /// Vorderseite um den Bildschirm (nur bei Modellen mit Home-Taste farbig)
    pub front: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anzeige {
    /// Gehäuse Breite × Höhe in mm (hochkant)
    pub w: f32,
    pub h: f32,
    /// Bildschirm in Pixeln (Breite, Höhe) hochkant
    pub px: (u32, u32),
    /// Diagonale in Zoll (für Modelle mit Home-Taste)
    pub zoll: f32,
    /// Eckradius des Bildschirms ÷ Bildschirmbreite
    pub ecke: f32,
    /// Feste Ränder in mm statt gleichmäßigem Rand (faltbares iPhone zugeklappt)
    pub rand: Option<Rand>,
    /// Frontkamera: wie beim Stil üblich, keine (unter dem Display) oder ein Kameraloch
    pub kamera: Kamera,
}

/// Ränder um den Bildschirm in mm (hochkant, Vorderseite)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rand {
    /// Seite mit dem Scharnier (links)
    pub scharnier: f32,
    /// gegenüberliegende Seite (rechts)
    pub seite: f32,
    /// oben und unten
    pub oben: f32,
    /// Eckradius des Bildschirms auf der Scharnierseite ÷ Bildschirmbreite
    pub ecke_scharnier: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kamera {
    /// Dynamic Island bzw. Notch je nach Stil
    Stil,
    /// unsichtbar unter dem Display
    Keine,
    /// rundes Kameraloch: Mitte als Anteil von Bildschirmbreite/-höhe, Durchmesser in mm
    Loch { x: f32, y: f32, d: f32 },
}

impl Anzeige {
    /// Bildschirm Höhe/Breite
    pub fn aspect(&self) -> f32 {
        self.px.1 as f32 / self.px.0 as f32
    }
}

#[derive(Debug, PartialEq)]
pub struct Modell {
    pub ids: &'static [&'static str],
    pub name: &'static str,
    pub style: Style,
    /// Bildschirm (beim faltbaren iPhone: Außenbildschirm, zugeklappt)
    pub aussen: Anzeige,
    /// Innenbildschirm (nur faltbar, aufgeklappt; hochkant gehalten gemessen)
    pub innen: Option<Anzeige>,
    /// Kamerasteuerung-Taste unten rechts
    pub kamera_taste: bool,
    pub farben: &'static [Farbe],
}

impl Modell {
    /// Größe der Notch (Breite × Höhe in mm). Drei Bauformen:
    /// X/XS/11 Pro/12 (ca. 34,8 mm), XR/11 (LCD, etwas größer) und ab iPhone 13 (20 % schmaler, etwas höher).
    pub fn notch_mm(&self) -> (f32, f32) {
        let schmal = ["iPhone 13", "iPhone 14", "iPhone 16e", "iPhone 17e"];
        if schmal.iter().any(|p| self.name.starts_with(p)) {
            (27.5, 5.7)
        } else if self.name == "iPhone XR" || self.name == "iPhone 11" {
            (35.9, 5.4)
        } else {
            (34.8, 5.2)
        }
    }
}

const fn f(name: &'static str, rand: u32) -> Farbe {
    Farbe { name, rand, front: 0x000000 }
}
const fn fw(name: &'static str, rand: u32) -> Farbe {
    Farbe { name, rand, front: 0xf3f3f1 }
}
const fn a(w: f32, h: f32, px: (u32, u32), zoll: f32, ecke: f32) -> Anzeige {
    Anzeige { w, h, px, zoll, ecke, rand: None, kamera: Kamera::Stil }
}

// Eckradien (Punkte ÷ Breite in Punkten)
const E_X: f32 = 39.0 / 375.0;
const E_XMAX: f32 = 39.0 / 414.0;
const E_XR: f32 = 41.5 / 414.0;
const E_MINI: f32 = 44.0 / 375.0;
const E_12: f32 = 47.33 / 390.0;
const E_12MAX: f32 = 53.33 / 428.0;
const E_14P: f32 = 55.0 / 393.0;
const E_14PMAX: f32 = 55.0 / 430.0;
const E_16P: f32 = 62.0 / 402.0;
const E_16PMAX: f32 = 62.0 / 440.0;
const E_AIR: f32 = 62.0 / 420.0;

// Farben
const F_8: &[Farbe] = &[f("Space Grau", 0x4b4b4d), fw("Silber", 0xd9d9d7), fw("Gold", 0xe9d2bb), f("(PRODUCT)RED", 0xa50f1c)];
const F_SE2: &[Farbe] = &[f("Schwarz", 0x1f2020), f("Weiß", 0xf2f2f0), f("(PRODUCT)RED", 0xbf0013)];
const F_SE3: &[Farbe] = &[f("Mitternacht", 0x232a31), f("Polarstern", 0xf0ebe3), f("(PRODUCT)RED", 0xbf0013)];
const F_X: &[Farbe] = &[f("Space Grau", 0x52514f), f("Silber", 0xe3e4e5)];
const F_XS: &[Farbe] = &[f("Space Grau", 0x52514f), f("Silber", 0xe3e4e5), f("Gold", 0xf5dfc4)];
const F_XR: &[Farbe] = &[f("Schwarz", 0x1f2020), f("Weiß", 0xf6f4ef), f("Blau", 0x5fa6d6), f("Gelb", 0xf7d046), f("Koralle", 0xff6e5a), f("(PRODUCT)RED", 0xbf0013)];
const F_11: &[Farbe] = &[f("Schwarz", 0x1f2020), f("Weiß", 0xf6f4ef), f("Grün", 0xaee1cd), f("Gelb", 0xffe681), f("Violett", 0xd1cdda), f("(PRODUCT)RED", 0xba0c2e)];
const F_11P: &[Farbe] = &[f("Mitternachtsgrün", 0x4e5851), f("Space Grau", 0x535150), f("Silber", 0xebebe3), f("Gold", 0xf6d7bd)];
const F_12: &[Farbe] = &[f("Schwarz", 0x25262a), f("Weiß", 0xf6f2ef), f("Blau", 0x1f4f7a), f("Grün", 0xd8efd5), f("Violett", 0xb7afe6), f("(PRODUCT)RED", 0xba0c2f)];
const F_12P: &[Farbe] = &[f("Graphit", 0x52514f), f("Silber", 0xe2e4e1), f("Gold", 0xf4e1c6), f("Pazifikblau", 0x2e4a5c)];
const F_13: &[Farbe] = &[f("Mitternacht", 0x232a31), f("Polarstern", 0xfaf6f2), f("Blau", 0x276787), f("Rosé", 0xfae0d8), f("Grün", 0x394c38), f("(PRODUCT)RED", 0xbf0013)];
const F_13P: &[Farbe] = &[f("Graphit", 0x54524f), f("Gold", 0xf1dfc6), f("Silber", 0xf1f2ed), f("Sierrablau", 0x9bb5ce), f("Alpingrün", 0x576856)];
const F_14: &[Farbe] = &[f("Mitternacht", 0x222930), f("Polarstern", 0xfaf6f2), f("Blau", 0xa0b4c7), f("Violett", 0xe5ddea), f("Gelb", 0xf9e479), f("(PRODUCT)RED", 0xbf0013)];
const F_14P: &[Farbe] = &[f("Space Schwarz", 0x403e3d), f("Silber", 0xf0f2f2), f("Gold", 0xf4e8ce), f("Dunkellila", 0x594f63)];
const F_15: &[Farbe] = &[f("Schwarz", 0x35393b), f("Blau", 0xd5dde0), f("Grün", 0xcad4c5), f("Gelb", 0xf3e7c0), f("Pink", 0xe3c8ca)];
const F_15P: &[Farbe] = &[f("Titan Schwarz", 0x3c3c3d), f("Titan Weiß", 0xf2f1ed), f("Titan Blau", 0x2f4452), f("Titan Natur", 0xbab4a9)];
const F_16: &[Farbe] = &[f("Schwarz", 0x3c4042), f("Weiß", 0xfafafa), f("Pink", 0xf2adda), f("Blaugrün", 0xb0d4d2), f("Ultramarin", 0x9aadf6)];
const F_16P: &[Farbe] = &[f("Titan Schwarz", 0x3c3c3d), f("Titan Weiß", 0xf2f1ed), f("Titan Natur", 0xc2bcb2), f("Titan Wüstensand", 0xbfa48f)];
const F_16E: &[Farbe] = &[f("Schwarz", 0x2c2c2e), f("Weiß", 0xf5f5f0)];
const F_17: &[Farbe] = &[f("Schwarz", 0x2b2c2e), f("Weiß", 0xf5f5f5), f("Nebelblau", 0x96aed1), f("Lavendel", 0xdfcee9), f("Salbei", 0xa9b689)];
const F_AIR: &[Farbe] = &[f("Space Schwarz", 0x2e2e30), f("Wolkenweiß", 0xf3f3f1), f("Hellgold", 0xebd9b8), f("Himmelblau", 0xbfd7ea)];
const F_17P: &[Farbe] = &[f("Cosmic Orange", 0xf77e2d), f("Tiefblau", 0x3b4a6b), f("Silber", 0xe3e4e6)];
const F_17E: &[Farbe] = &[f("Schwarz", 0x2c2c2e), f("Weiß", 0xf5f5f0), f("Zartrosa", 0xf2d6d6)];
const F_18P: &[Farbe] = &[f("Schwarz", 0x2b2b2d), f("Silber", 0xe3e4e6), f("Gletscher", 0xcfe0e8), f("Burgunder", 0x6d2333)];
const F_DUO: &[Farbe] = &[f("Nachthimmel", 0x1e2533), f("Sternenweiß", 0xf2f1ee)];

const fn m(ids: &'static [&'static str], name: &'static str, style: Style, aussen: Anzeige, kamera_taste: bool, farben: &'static [Farbe]) -> Modell {
    Modell { ids, name, style, aussen, innen: None, kamera_taste, farben }
}

use Style::{DynamicIsland as DI, HomeButton as HB, Notch as NO};

pub static MODELLE: &[Modell] = &[
    m(&["iPhone10,1", "iPhone10,4"], "iPhone 8", HB, a(67.3, 138.4, (750, 1334), 4.7, 0.0), false, F_8),
    m(&["iPhone10,2", "iPhone10,5"], "iPhone 8 Plus", HB, a(78.1, 158.4, (1080, 1920), 5.5, 0.0), false, F_8),
    m(&["iPhone12,8"], "iPhone SE (2. Gen.)", HB, a(67.3, 138.4, (750, 1334), 4.7, 0.0), false, F_SE2),
    m(&["iPhone14,6"], "iPhone SE (3. Gen.)", HB, a(67.3, 138.4, (750, 1334), 4.7, 0.0), false, F_SE3),
    m(&["iPhone10,3", "iPhone10,6"], "iPhone X", NO, a(70.9, 143.6, (1125, 2436), 5.8, E_X), false, F_X),
    m(&["iPhone11,2"], "iPhone XS", NO, a(70.9, 143.6, (1125, 2436), 5.8, E_X), false, F_XS),
    m(&["iPhone11,4", "iPhone11,6"], "iPhone XS Max", NO, a(77.4, 157.5, (1242, 2688), 6.5, E_XMAX), false, F_XS),
    m(&["iPhone11,8"], "iPhone XR", NO, a(75.7, 150.9, (828, 1792), 6.1, E_XR), false, F_XR),
    m(&["iPhone12,1"], "iPhone 11", NO, a(75.7, 150.9, (828, 1792), 6.1, E_XR), false, F_11),
    m(&["iPhone12,3"], "iPhone 11 Pro", NO, a(71.4, 144.0, (1125, 2436), 5.8, E_X), false, F_11P),
    m(&["iPhone12,5"], "iPhone 11 Pro Max", NO, a(77.8, 158.0, (1242, 2688), 6.5, E_XMAX), false, F_11P),
    m(&["iPhone13,1"], "iPhone 12 mini", NO, a(64.2, 131.5, (1080, 2340), 5.4, E_MINI), false, F_12),
    m(&["iPhone13,2"], "iPhone 12", NO, a(71.5, 146.7, (1170, 2532), 6.1, E_12), false, F_12),
    m(&["iPhone13,3"], "iPhone 12 Pro", NO, a(71.5, 146.7, (1170, 2532), 6.1, E_12), false, F_12P),
    m(&["iPhone13,4"], "iPhone 12 Pro Max", NO, a(78.1, 160.8, (1284, 2778), 6.7, E_12MAX), false, F_12P),
    m(&["iPhone14,4"], "iPhone 13 mini", NO, a(64.2, 131.5, (1080, 2340), 5.4, E_MINI), false, F_13),
    m(&["iPhone14,5"], "iPhone 13", NO, a(71.5, 146.7, (1170, 2532), 6.1, E_12), false, F_13),
    m(&["iPhone14,2"], "iPhone 13 Pro", NO, a(71.5, 146.7, (1170, 2532), 6.1, E_12), false, F_13P),
    m(&["iPhone14,3"], "iPhone 13 Pro Max", NO, a(78.1, 160.8, (1284, 2778), 6.7, E_12MAX), false, F_13P),
    m(&["iPhone14,7"], "iPhone 14", NO, a(71.5, 146.7, (1170, 2532), 6.1, E_12), false, F_14),
    m(&["iPhone14,8"], "iPhone 14 Plus", NO, a(78.1, 160.8, (1284, 2778), 6.7, E_12MAX), false, F_14),
    m(&["iPhone15,2"], "iPhone 14 Pro", DI, a(71.5, 147.5, (1179, 2556), 6.1, E_14P), false, F_14P),
    m(&["iPhone15,3"], "iPhone 14 Pro Max", DI, a(77.6, 160.7, (1290, 2796), 6.7, E_14PMAX), false, F_14P),
    m(&["iPhone15,4"], "iPhone 15", DI, a(71.6, 147.6, (1179, 2556), 6.1, E_14P), false, F_15),
    m(&["iPhone15,5"], "iPhone 15 Plus", DI, a(77.8, 160.9, (1290, 2796), 6.7, E_14PMAX), false, F_15),
    m(&["iPhone16,1"], "iPhone 15 Pro", DI, a(70.6, 146.6, (1179, 2556), 6.1, E_14P), false, F_15P),
    m(&["iPhone16,2"], "iPhone 15 Pro Max", DI, a(76.7, 159.9, (1290, 2796), 6.7, E_14PMAX), false, F_15P),
    m(&["iPhone17,3"], "iPhone 16", DI, a(71.6, 147.6, (1179, 2556), 6.1, E_14P), true, F_16),
    m(&["iPhone17,4"], "iPhone 16 Plus", DI, a(77.8, 160.9, (1290, 2796), 6.7, E_14PMAX), true, F_16),
    m(&["iPhone17,1"], "iPhone 16 Pro", DI, a(71.5, 149.6, (1206, 2622), 6.3, E_16P), true, F_16P),
    m(&["iPhone17,2"], "iPhone 16 Pro Max", DI, a(77.6, 163.0, (1320, 2868), 6.9, E_16PMAX), true, F_16P),
    m(&["iPhone17,5"], "iPhone 16e", NO, a(71.5, 146.7, (1170, 2532), 6.1, E_12), false, F_16E),
    m(&["iPhone18,3"], "iPhone 17", DI, a(71.5, 149.6, (1206, 2622), 6.3, E_16P), true, F_17),
    m(&["iPhone18,4"], "iPhone Air", DI, a(74.7, 156.2, (1260, 2736), 6.5, E_AIR), true, F_AIR),
    m(&["iPhone18,1"], "iPhone 17 Pro", DI, a(71.9, 150.0, (1206, 2622), 6.3, E_16P), true, F_17P),
    m(&["iPhone18,2"], "iPhone 17 Pro Max", DI, a(78.0, 163.4, (1320, 2868), 6.9, E_16PMAX), true, F_17P),
    m(&["iPhone18,5"], "iPhone 17e", NO, a(71.5, 146.7, (1170, 2532), 6.1, E_12), false, F_17E),
    m(&["iPhone19,2"], "iPhone 18 Pro", DI, a(71.9, 150.0, (1206, 2622), 6.3, E_16P), true, F_18P),
    m(&["iPhone19,3", "iPhone19,7"], "iPhone 18 Pro Max", DI, a(78.0, 163.4, (1320, 2868), 6.9, E_16PMAX), true, F_18P),
    // Faltbar (Apple Technische Daten): zugeklappt 84,1 × 117,8 mm, Außenbildschirm 5,4″ 1398 × 2034 bei 460 ppi
    // (= 77,2 × 112,3 mm); aufgeklappt 164,6 × 117,8 mm, Innenbildschirm 7,6″ 1878 × 2670 bei 430 ppi (= 110,9 × 157,7 mm).
    // Zugeklappt ist es ein breites „Reisepass“-Format (1,4 : 1). Das Scharnier sitzt links: dort ist der Rand breiter
    // und die Bildschirmecken sind fast eckig, rechts groß gerundet (Pressebilder). Die Außenkamera ist ein Loch
    // oben rechts, auf einer Linie mit den Bedienelementen am rechten Rand (Apple HIG „Designing for iPhone Duo“).
    // Die Innenkamera liegt unter dem Display und ist nicht zu sehen.
    // Aufgeklappt wird es hier hochkant gehalten gemessen (117,8 × 164,6), Falz quer in der Mitte.
    Modell {
        ids: &["iPhone19,4"],
        name: "iPhone Duo",
        style: DI,
        aussen: Anzeige {
            w: 84.1,
            h: 117.8,
            px: (1398, 2034),
            zoll: 5.4,
            ecke: 0.115,
            rand: Some(Rand { scharnier: 4.17, seite: 2.75, oben: 2.75, ecke_scharnier: 0.03 }),
            kamera: Kamera::Loch { x: 0.896, y: 0.113, d: 4.6 },
        },
        innen: Some(Anzeige {
            w: 117.8,
            h: 164.6,
            px: (1878, 2670),
            zoll: 7.6,
            ecke: 0.07,
            rand: None,
            kamera: Kamera::Keine,
        }),
        kamera_taste: false,
        farben: F_DUO,
    },
];

/// Modell zur AirPlay-Kennung (z. B. "iPhone18,1")
pub fn finden(id: &str) -> Option<&'static Modell> {
    MODELLE.iter().find(|m| m.ids.contains(&id))
}

/// Gehäusemaße als Anteile der Gehäusebreite
#[derive(Clone, Copy, Debug)]
pub struct Geo {
    /// Rand links/rechts (Gehäusekante bis Bildschirm)
    pub side: f32,
    /// zusätzlicher Rand oben/unten (Home-Taste)
    pub chin: f32,
    /// Eckradius des Gehäuses
    pub body_r: f32,
    /// Eckradius des Bildschirms ÷ Bildschirmbreite
    pub screen_r: f32,
    /// sichtbare Metallkante
    pub rim: f32,
    /// zusätzlicher Rand auf der Scharnierseite (links), 0 bei normalen iPhones
    pub hinge: f32,
    /// Eckradius des Bildschirms auf der Scharnierseite ÷ Bildschirmbreite (sonst = screen_r)
    pub screen_r_hinge: f32,
    /// Eckradius des Gehäuses auf der Scharnierseite (sonst = body_r)
    pub body_r_hinge: f32,
}

impl Geo {
    /// Normales Gehäuse: rundum gleiche Ecken, kein Scharnier
    pub const fn even(side: f32, chin: f32, body_r: f32, screen_r: f32, rim: f32) -> Geo {
        Geo { side, chin, body_r, screen_r, rim, hinge: 0.0, screen_r_hinge: screen_r, body_r_hinge: body_r }
    }

    /// Bildschirmbreite als Anteil der Gehäusebreite
    pub fn screen_w(&self) -> f32 {
        1.0 - 2.0 * self.side - self.hinge
    }

    /// Gehäuse Höhe/Breite bei Bildschirm-Seitenverhältnis `aspect` (Höhe/Breite)
    pub fn ratio(&self, aspect: f32) -> f32 {
        self.screen_w() * aspect + 2.0 * self.side + 2.0 * self.chin
    }
}

impl Anzeige {
    pub fn geo(&self) -> Geo {
        let asp = self.aspect();
        if self.ecke == 0.0 {
            // Home-Taste: Bildschirmbreite aus der Diagonale
            let sw = self.zoll * 25.4 / (1.0 + asp * asp).sqrt();
            let side = ((self.w - sw) / 2.0).max(1.0);
            let chin = ((self.h - sw * asp) / 2.0 - side).max(0.0);
            Geo::even(side / self.w, chin / self.w, 0.16, 0.0, 0.6 / self.w)
        } else if let Some(r) = self.rand {
            // feste Ränder (faltbar zugeklappt): Scharnierseite breiter, Ecken dort fast eckig
            let side = r.seite / self.w;
            let hinge = (r.scharnier - r.seite).max(0.0) / self.w;
            let chin = (r.oben - r.seite).max(0.0) / self.w;
            let sw = 1.0 - 2.0 * side - hinge;
            Geo {
                side,
                chin,
                body_r: self.ecke * sw + side,
                screen_r: self.ecke,
                rim: 1.1 / self.w,
                hinge,
                screen_r_hinge: r.ecke_scharnier,
                body_r_hinge: r.ecke_scharnier * sw + side,
            }
        } else {
            // gleichmäßiger Rand rundum, so dass Bildschirm-Seitenverhältnis und Gehäusemaße passen
            let side = ((asp * self.w - self.h) / (2.0 * (asp - 1.0))).clamp(1.2, 6.0);
            let sw = 1.0 - 2.0 * side / self.w;
            let screen_r = self.ecke;
            Geo::even(side / self.w, 0.0, screen_r * sw + side / self.w, screen_r, 1.1 / self.w)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rahmen_passt_zum_gehaeuse() {
        for m in MODELLE {
            for d in [Some(m.aussen), m.innen].into_iter().flatten() {
                let g = d.geo();
                let ratio = g.ratio(d.aspect());
                let echt = d.h / d.w;
                assert!((ratio - echt).abs() / echt < 0.04, "{}: {ratio} statt {echt}", m.name);
                if d.rand.is_some() {
                    // feste Ränder müssen genau aufgehen (Bildschirm aus Pixeln und ppi)
                    assert!((ratio - echt).abs() / echt < 0.005, "{}: {ratio} statt {echt}", m.name);
                }
                assert!(g.side > 0.01 && g.side < 0.09, "{}: Rand {}", m.name, g.side);
            }
            assert!(!m.farben.is_empty() && m.farben.len() <= 6, "{}", m.name);
        }
        assert_eq!(finden("iPhone18,1").unwrap().name, "iPhone 17 Pro");
    }

    #[test]
    fn iphone_duo_zugeklappt() {
        let m = finden("iPhone19,4").unwrap();
        let d = m.aussen;
        // Reisepass-Format: Gehäuse 1,4 : 1, Bildschirm 1398 × 2034
        assert!((d.h / d.w - 1.40).abs() < 0.01);
        let g = d.geo();
        // Bildschirmbreite in mm muss zur Pixelbreite bei 460 ppi passen (77,2 mm)
        let sw_mm = g.screen_w() * d.w;
        assert!((sw_mm - 1398.0 / 460.0 * 25.4).abs() < 0.3, "{sw_mm}");
        // Rand oben/unten = (117,8 − 112,3) / 2
        let top_mm = (g.side + g.chin) * d.w;
        assert!((top_mm - 2.75).abs() < 0.1, "{top_mm}");
        // Scharnierseite: breiterer Rand, kleinere Ecken
        assert!(g.hinge > 0.0 && g.screen_r_hinge < g.screen_r && g.body_r_hinge < g.body_r);
        assert!(matches!(d.kamera, Kamera::Loch { x, y, .. } if x > 0.8 && y < 0.2));
        // aufgeklappt: Kamera unter dem Display, gleichmäßiger Rand
        let i = m.innen.unwrap();
        assert_eq!(i.kamera, Kamera::Keine);
        assert_eq!(i.geo().hinge, 0.0);
        // Normale iPhones bleiben unverändert symmetrisch
        let p = finden("iPhone18,1").unwrap().aussen.geo();
        assert_eq!(p.hinge, 0.0);
        assert_eq!(p.screen_r_hinge, p.screen_r);
    }
}
