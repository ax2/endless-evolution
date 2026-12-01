//! Read-only astronomy for the observer. Nothing here supplies work to the game ledger.
use crate::evolution::World;
use crate::world::hash;
use serde::Serialize;
use std::f64::consts::{PI, TAU};

pub const MODEL: &str = "kepler-radiative-v1";
pub const DAYS_PER_TICK: f64 = 2.0;
const DAY_SECONDS: f64 = 86_400.0;
// IAU 2012 B2 and IAU 2015 B3.
const AU_METRES: f64 = 149_597_870_700.0;
const SOLAR_GM: f64 = 1.327_124_4e20;
const SOLAR_IRRADIANCE: f64 = 1_361.0;
// NIST 2022 CODATA.
const STEFAN_BOLTZMANN: f64 = 5.670_374_419e-8;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Orbit {
    pub semi_major_au: f64,
    pub eccentricity: f64,
    pub bond_albedo: f64,
    pub stellar_mass_solar: f64,
    pub stellar_luminosity_solar: f64,
    #[serde(skip)]
    start_phase: f64,
    pub texture_seed: u32,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct OrbitPoint {
    pub time_fraction: f64,
    pub x_au: f64,
    pub y_au: f64,
    pub distance_au: f64,
    pub incident_w_m2: f64,
    pub absorbed_w_m2: f64,
    pub equilibrium_k: f64,
    pub light: [f64; 3],
    pub illuminated_fraction: f64,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Ephemeris {
    pub orbit: Orbit,
    pub period_days: f64,
    pub point: OrbitPoint,
}

impl Orbit {
    pub const EARTH: Self = Self {
        semi_major_au: 1.0,
        eccentricity: 0.0167,
        bond_albedo: 0.294,
        stellar_mass_solar: 1.0,
        stellar_luminosity_solar: 1.0,
        start_phase: 0.18,
        texture_seed: 0,
    };

    pub fn for_site(world: &World, site: usize) -> Option<Self> {
        let planet = world.planets.get(site)?;
        let signature = hash(format!("{MODEL}/star/{}/{}", world.seed, planet.star));
        let choice = u8::from_str_radix(&signature[..2], 16).unwrap() as usize;
        // Synthetic main-sequence-like presets, not a stellar evolution solver.
        let presets = [
            (0.79, 0.37),
            (0.92, 0.69),
            (1.00, 1.00),
            (1.08, 1.37),
            (1.17, 1.91),
        ];
        let (mass, luminosity): (f64, f64) = if planet.star == 0 {
            (1.0, 1.0)
        } else {
            presets[choice % presets.len()]
        };
        let signature = hash(format!("{MODEL}/planet/{}/{site}", world.seed));
        let sample = u32::from_str_radix(&signature[..8], 16).unwrap();
        let fraction = |shift| f64::from((sample >> shift) & 255u32) / 255.0;
        let semi_major_au = match site {
            0 => 1.02,
            1 => 1.46,
            _ => luminosity.sqrt() * (0.84 + 0.52 * fraction(0)),
        };
        Some(Self {
            semi_major_au,
            eccentricity: 0.04 + 0.16 * fraction(8),
            bond_albedo: 0.17 + 0.23 * fraction(16),
            stellar_mass_solar: mass,
            stellar_luminosity_solar: luminosity,
            start_phase: fraction(24),
            texture_seed: sample,
        })
    }

    fn period_days(self) -> f64 {
        TAU * ((self.semi_major_au * AU_METRES).powi(3) / (SOLAR_GM * self.stellar_mass_solar))
            .sqrt()
            / DAY_SECONDS
    }

    pub fn at_tick(self, tick: u64) -> Ephemeris {
        let period_days = self.period_days();
        let fraction =
            (tick as f64 * DAYS_PER_TICK / period_days + self.start_phase).rem_euclid(1.0);
        Ephemeris {
            orbit: self,
            period_days,
            point: self.at_fraction(fraction),
        }
    }

    pub fn curve(self) -> Vec<OrbitPoint> {
        (0..=72)
            .map(|i| self.at_fraction(f64::from(i) / 72.0))
            .collect()
    }

    fn at_fraction(self, time_fraction: f64) -> OrbitPoint {
        let mean = TAU * time_fraction;
        let e = self.eccentricity;
        let mut anomaly = mean;
        for _ in 0..7 {
            anomaly -= (anomaly - e * anomaly.sin() - mean) / (1.0 - e * anomaly.cos());
        }
        let x = self.semi_major_au * (anomaly.cos() - e);
        let y = self.semi_major_au * (1.0 - e * e).sqrt() * anomaly.sin();
        let distance_au = x.hypot(y);
        let incident_w_m2 = SOLAR_IRRADIANCE * self.stellar_luminosity_solar / distance_au.powi(2);
        let absorbed_w_m2 = incident_w_m2 * (1.0 - self.bond_albedo) / 4.0;
        let equilibrium_k = (absorbed_w_m2 / STEFAN_BOLTZMANN).sqrt().sqrt();
        // Camera fixed at 30 degrees above the orbital plane. Projection is for viewing only.
        let inclination = PI / 6.0;
        let light = [
            -x / distance_au,
            -y / distance_au * inclination.sin(),
            -y / distance_au * inclination.cos(),
        ];
        let illuminated_fraction = (1.0 + light[2]) * 0.5;
        OrbitPoint {
            time_fraction,
            x_au: x,
            y_au: y,
            distance_au,
            incident_w_m2,
            absorbed_w_m2,
            equilibrium_k,
            light,
            illuminated_fraction,
        }
    }
}

#[derive(Serialize)]
pub struct Observatory {
    pub model: &'static str,
    pub tick: u64,
    pub days_per_tick: f64,
    pub sites: Vec<Ephemeris>,
    pub earth: Ephemeris,
}

impl Observatory {
    pub fn from_world(w: &World) -> Self {
        Self {
            model: MODEL,
            tick: w.tick,
            days_per_tick: DAYS_PER_TICK,
            sites: (0..w.planets.len())
                .map(|site| Orbit::for_site(w, site).unwrap().at_tick(w.tick))
                .collect(),
            earth: Orbit::EARTH.at_tick(w.tick),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Sample {
    pub tick: u64,
    pub sites: Vec<SiteSample>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SiteSample {
    pub cells: usize,
    pub organisms: usize,
    pub stock: u16,
    pub work: u16,
}

impl Sample {
    pub fn from_world(w: &World) -> Self {
        Self {
            tick: w.tick,
            sites: w
                .planets
                .iter()
                .map(|p| SiteSample {
                    cells: p.cells.len(),
                    organisms: p.surface.as_ref().map_or(0, |s| s.bodies.len()),
                    stock: p.stock,
                    work: p.charge,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earth_benchmark_energy_balance_and_au_scaling() {
        let reference = Orbit {
            eccentricity: 0.0,
            ..Orbit::EARTH
        };
        let reading = reference.at_tick(500);
        assert!((reading.period_days - 365.26).abs() < 0.02);
        assert!((reading.point.incident_w_m2 - 1361.0).abs() < 1e-9);
        assert!((reading.point.absorbed_w_m2 - 240.2165).abs() < 1e-9);
        assert!((reading.point.equilibrium_k - 255.13).abs() < 0.08);
        let distant = Orbit {
            semi_major_au: 2.0,
            ..reference
        }
        .at_tick(500);
        assert!((reading.point.incident_w_m2 / distant.point.incident_w_m2 - 4.0).abs() < 1e-9);
        assert!(
            (reading.point.equilibrium_k / distant.point.equilibrium_k - 2.0_f64.sqrt()).abs()
                < 1e-9
        );
    }

    #[test]
    fn elliptical_extremes_and_projected_light_agree_with_geometry() {
        let orbit = Orbit {
            semi_major_au: 1.3,
            eccentricity: 0.2,
            ..Orbit::EARTH
        };
        let points = orbit.curve();
        assert!((points[0].distance_au - 1.04).abs() < 1e-9);
        assert!((points[36].distance_au - 1.56).abs() < 1e-9);
        assert!((points[0].incident_w_m2 / points[36].incident_w_m2 - 2.25).abs() < 1e-9);
        for p in points {
            assert!((p.light.iter().map(|v| v * v).sum::<f64>() - 1.0).abs() < 1e-9);
            assert!((p.illuminated_fraction - 0.5 - p.light[2] / 2.0).abs() < 1e-9);
        }
    }
}
