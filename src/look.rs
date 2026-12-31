//! Per-circuit look: terrain and rock palette, sky tint, horizon haze and one
//! signature landmark. Mars Equator keeps the values the game already draws.

use crate::menu::MapId;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Landmark {
    None,
    /// Mars hangs large in the Phobos sky.
    MarsInSky,
    /// Pale frost shelves on the Hellas basin floor.
    FrostShelf,
    /// Pale caldera rim blocks above the Olympus climb.
    CalderaRim,
    /// Layered red-violet canyon wall beside Valles Run.
    CanyonWall,
}

#[derive(Clone, Copy)]
pub struct Look {
    /// Multiplies terrain and strata colours.
    pub terrain: [f32; 3],
    /// Added after the multiply.
    pub lift: [f32; 3],
    /// Multiplies rock and spire colours.
    pub rock: [f32; 3],
    /// Sky gradient scale, then lift.
    pub sky: [f32; 3],
    pub sky_lift: [f32; 3],
    /// Horizon haze strength and colour.
    pub haze: f32,
    pub haze_color: [f32; 3],
    pub landmark: Landmark,
    /// Desaturate scenery into cold grey, compensating for the warm sunlight.
    pub cold_grey: bool,
}

const EQUATOR: Look = Look {
    terrain: [1.0, 1.0, 1.0],
    lift: [0.0; 3],
    rock: [1.0, 1.0, 1.0],
    sky: [1.0, 1.0, 1.0],
    sky_lift: [0.0; 3],
    haze: 1.0,
    haze_color: [1.0, 1.0, 1.0],
    landmark: Landmark::None,
    cold_grey: false,
};

pub fn look(map: MapId) -> Look {
    match map {
        MapId::MarsClassic => EQUATOR,
        // Cold grey regolith under a dark blue sky.
        MapId::PhobosTight => Look {
            terrain: [0.38, 0.42, 0.52],
            lift: [0.10, 0.10, 0.12],
            rock: [0.30, 0.48, 0.80],
            sky: [0.42, 0.46, 0.72],
            sky_lift: [6.0, 8.0, 22.0],
            haze: 0.45,
            haze_color: [0.75, 0.76, 0.86],
            landmark: Landmark::MarsInSky,
            cold_grey: true,
        },
        // Pale ochre basin with a frosty floor.
        MapId::HellasWide => Look {
            terrain: [1.35, 1.18, 0.72],
            lift: [0.16, 0.14, 0.08],
            rock: [1.2, 1.08, 0.7],
            sky: [1.05, 1.0, 0.86],
            sky_lift: [10.0, 8.0, 4.0],
            haze: 1.45,
            haze_color: [1.08, 0.98, 0.78],
            landmark: Landmark::FrostShelf,
            cold_grey: false,
        },
        // Darker rock and a thinner, darker sky at altitude.
        MapId::OlympusClimb => Look {
            terrain: [0.55, 0.42, 0.46],
            lift: [0.0, 0.0, 0.02],
            rock: [0.48, 0.38, 0.42],
            sky: [0.42, 0.36, 0.58],
            sky_lift: [0.0, 0.0, 6.0],
            haze: 0.35,
            haze_color: [0.7, 0.62, 0.78],
            landmark: Landmark::CalderaRim,
            cold_grey: false,
        },
        // Red-violet layered canyon strata under a deep dusky sky.
        MapId::VallesRun => Look {
            terrain: [1.05, 0.52, 0.92],
            lift: [0.06, 0.0, 0.05],
            rock: [0.95, 0.42, 0.88],
            sky: [0.38, 0.28, 0.52],
            sky_lift: [8.0, 2.0, 14.0],
            haze: 1.28,
            haze_color: [0.72, 0.38, 0.62],
            landmark: Landmark::CanyonWall,
            cold_grey: false,
        },
    }
}

pub fn tint(color: &mut [f32; 4], scale: [f32; 3], lift: [f32; 3]) {
    for k in 0..3 {
        color[k] = (color[k] * scale[k] + lift[k]).clamp(0.0, 1.0);
    }
}

/// Neutralise a warm albedo while keeping its light and dark strata.
/// The sun is about (11, 7, 4.2), so the albedo leans blue to come out grey.
pub fn cold_grey(color: &mut [f32; 4]) {
    let strength = color[0].max(color[1]).max(color[2]);
    let v = (0.10 + strength * 0.85).min(1.0);
    color[0] = v * 0.34;
    color[1] = v * 0.52;
    color[2] = v * 0.88;
}
