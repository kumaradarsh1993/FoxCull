//! The looks: each one is a handful of numbers, not a picture-processing step of
//! its own, so a photo and a video get exactly the same thing from one table.
//!
//! A look may turn hues, change how strong each hue is, bend the tones and tint
//! the shadows and highlights. What it may not do is spoil people: `skin` says how
//! much of a face's own hue and strength of colour is kept whatever else happens.
//!
//! To add one: copy an entry of [`LOOKS`], give it a new `id` (it is stored in the
//! catalog, so never rename or reuse one) and look at it on the contact sheet
//! described in `docs/design/develop.md`.

use crate::color::{self, Curve};

/// The eight hues a look can address, as OKLCh degrees: red, orange, yellow,
/// green, teal, blue, violet, pink. Colours between two get some of each.
const HUES: [f32; 8] = [28.0, 58.0, 105.0, 142.0, 195.0, 254.0, 305.0, 350.0];
const RED: usize = 0;
const ORANGE: usize = 1;
const YELLOW: usize = 2;
const GREEN: usize = 3;
const TEAL: usize = 4;
const BLUE: usize = 5;
const VIOLET: usize = 6;
const PINK: usize = 7;

/// What happens to one hue: turned by degrees (up is towards the next hue in the
/// list), times this strong, this much lighter.
#[derive(Clone, Copy, Debug)]
pub struct Band {
    pub turn: f32,
    pub sat: f32,
    pub light: f32,
}
const fn band(turn: f32, sat: f32, light: f32) -> Band {
    Band { turn, sat, light }
}
const SAME: Band = band(0.0, 1.0, 0.0);

/// A tint: hue in degrees and how much of it.
#[derive(Clone, Copy, Debug)]
pub struct Tint(pub f32, pub f32);
const NONE: Tint = Tint(0.0, 0.0);

#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// Stored with each photo: never change it.
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    /// One line for the tooltip.
    pub note: &'static str,
    /// Tone curve through these points, in JPEG values.
    pub curve: &'static [(f32, f32)],
    /// How much of a curve's extra richness is kept (see `tone_keeping_hue`).
    pub rich: f32,
    /// Strength of all colours.
    pub sat: f32,
    /// The same in shadows, mid-tones and highlights.
    pub sat_by_light: [f32; 3],
    /// How much a strong colour also darkens, as dye on film does.
    pub density: f32,
    pub bands: [Band; 8],
    pub shadows: Tint,
    pub mids: Tint,
    pub highlights: Tint,
    /// How much of skin's own colour is kept, 0..1.
    pub skin: f32,
    /// Black and white: `bands[..].light` then says how bright each colour becomes.
    pub mono: bool,
}

const BASE: Look = Look {
    id: "",
    name: "",
    group: "",
    note: "",
    curve: &[(0.0, 0.0), (1.0, 1.0)],
    rich: 0.7,
    sat: 1.0,
    sat_by_light: [1.0, 1.0, 1.0],
    density: 0.0,
    bands: [SAME; 8],
    shadows: NONE,
    mids: NONE,
    highlights: NONE,
    skin: 0.6,
    mono: false,
};

pub const GROUPS: [&str; 5] = ["Natural", "Film", "Cinema", "Social", "Black & white"];

pub static LOOKS: &[Look] = &[
    // ── Natural ──
    Look {
        id: "clean",
        name: "Clean",
        group: "Natural",
        note: "A little more contrast and colour. Hard to go wrong with.",
        curve: &[(0.0, 0.0), (0.12, 0.10), (0.3, 0.29), (0.55, 0.585), (0.8, 0.845), (1.0, 1.0)],
        sat: 1.1,
        density: 0.05,
        bands: [SAME, SAME, band(-2.0, 0.97, 0.0), band(-3.0, 0.95, -0.01), SAME, band(0.0, 1.05, -0.01), SAME, SAME],
        skin: 0.6,
        ..BASE
    },
    Look {
        id: "vivid",
        name: "Vivid",
        group: "Natural",
        note: "Deep, rich colour for travel and landscapes.",
        curve: &[(0.0, 0.0), (0.12, 0.075), (0.3, 0.265), (0.55, 0.585), (0.8, 0.86), (1.0, 1.0)],
        rich: 0.85,
        sat: 1.24,
        density: 0.16,
        bands: [
            band(2.0, 1.0, -0.01), SAME, band(-4.0, 0.98, 0.0), band(4.0, 0.98, -0.03), band(5.0, 1.08, -0.02),
            band(-2.0, 1.1, -0.035), SAME, SAME,
        ],
        skin: 0.65,
        ..BASE
    },
    Look {
        id: "airy",
        name: "Airy",
        group: "Natural",
        note: "Bright, soft and clean, with light shadows.",
        curve: &[(0.0, 0.035), (0.12, 0.17), (0.3, 0.41), (0.55, 0.70), (0.8, 0.905), (1.0, 1.0)],
        rich: 0.3,
        sat: 1.02,
        sat_by_light: [0.8, 1.05, 0.95],
        bands: [
            band(4.0, 0.98, 0.01), band(2.0, 0.98, 0.01), band(-5.0, 0.78, 0.02), band(8.0, 0.72, 0.03), band(5.0, 0.9, 0.02),
            band(-8.0, 0.95, 0.03), SAME, SAME,
        ],
        shadows: Tint(240.0, 0.006),
        highlights: Tint(75.0, 0.005),
        skin: 0.55,
        ..BASE
    },
    Look {
        id: "golden",
        name: "Golden hour",
        group: "Natural",
        note: "Low sun: amber light, warm skin, deep shadows.",
        curve: &[(0.0, 0.0), (0.12, 0.10), (0.3, 0.29), (0.55, 0.59), (0.8, 0.85), (1.0, 0.99)],
        sat: 1.1,
        density: 0.08,
        bands: [
            band(6.0, 1.04, 0.0), band(4.0, 1.08, 0.01), band(-12.0, 1.04, 0.01), band(-18.0, 0.84, 0.0), band(-4.0, 0.78, 0.0),
            band(-4.0, 0.82, -0.01), SAME, band(10.0, 1.0, 0.0),
        ],
        shadows: Tint(38.0, 0.010),
        mids: Tint(60.0, 0.020),
        highlights: Tint(74.0, 0.036),
        skin: 0.4,
        ..BASE
    },
    Look {
        id: "earth",
        name: "Earthy",
        group: "Natural",
        note: "Olive greens, warm browns, quiet blues.",
        curve: &[(0.0, 0.012), (0.12, 0.10), (0.3, 0.275), (0.55, 0.55), (0.8, 0.82), (1.0, 0.985)],
        sat: 0.94,
        density: 0.1,
        bands: [
            band(8.0, 0.95, -0.01), band(3.0, 1.0, 0.0), band(-6.0, 0.84, -0.015), band(-12.0, 0.76, -0.04), band(-4.0, 0.68, -0.02),
            band(-8.0, 0.74, -0.02), band(0.0, 0.7, 0.0), band(0.0, 0.8, 0.0),
        ],
        shadows: Tint(95.0, 0.007),
        mids: Tint(75.0, 0.008),
        highlights: Tint(80.0, 0.009),
        skin: 0.6,
        ..BASE
    },
    // ── Film ──
    Look {
        id: "portrait-film",
        name: "Portrait film",
        group: "Film",
        note: "Gentle contrast and creamy skin. Made for people.",
        curve: &[(0.0, 0.028), (0.12, 0.125), (0.3, 0.32), (0.55, 0.61), (0.8, 0.85), (1.0, 0.985)],
        rich: 0.55,
        sat: 0.98,
        sat_by_light: [0.85, 1.06, 0.95],
        density: 0.06,
        bands: [
            band(7.0, 0.95, 0.01), band(3.0, 0.98, 0.012), band(-8.0, 0.86, 0.01), band(-13.0, 0.68, 0.01), band(0.0, 0.8, 0.0),
            band(-12.0, 0.84, 0.01), band(-6.0, 0.8, 0.0), band(10.0, 0.9, 0.0),
        ],
        shadows: Tint(170.0, 0.007),
        mids: Tint(65.0, 0.008),
        highlights: Tint(78.0, 0.018),
        skin: 0.45,
        ..BASE
    },
    Look {
        id: "slide-film",
        name: "Slide film",
        group: "Film",
        note: "Old travel slides: deep reds, warm yellows, inky blues.",
        curve: &[(0.0, 0.0), (0.12, 0.058), (0.3, 0.235), (0.55, 0.565), (0.8, 0.865), (1.0, 0.995)],
        rich: 0.8,
        sat: 1.08,
        sat_by_light: [0.95, 1.1, 0.95],
        density: 0.30,
        bands: [
            band(-2.0, 1.16, -0.02), band(-3.0, 1.03, 0.0), band(-10.0, 1.08, 0.0), band(8.0, 0.74, -0.035), band(16.0, 0.85, -0.03),
            band(5.0, 1.08, -0.05), band(0.0, 0.9, -0.02), band(8.0, 1.05, -0.01),
        ],
        shadows: Tint(20.0, 0.004),
        mids: Tint(60.0, 0.006),
        highlights: Tint(85.0, 0.016),
        skin: 0.55,
        ..BASE
    },
    Look {
        id: "soft-chrome",
        name: "Soft chrome",
        group: "Film",
        note: "Magazine colour: muted, firm shadows, dusty blue skies.",
        curve: &[(0.0, 0.0), (0.12, 0.085), (0.3, 0.255), (0.55, 0.54), (0.8, 0.82), (1.0, 0.98)],
        rich: 0.35,
        sat: 0.84,
        sat_by_light: [0.95, 1.0, 0.8],
        density: 0.22,
        bands: [
            band(6.0, 0.98, -0.02), band(4.0, 0.9, 0.0), band(-8.0, 0.9, -0.01), band(-14.0, 0.72, -0.03), band(4.0, 0.8, -0.02),
            band(-16.0, 0.92, -0.045), band(-10.0, 0.75, -0.01), band(8.0, 0.8, 0.0),
        ],
        shadows: Tint(215.0, 0.008),
        highlights: Tint(90.0, 0.010),
        skin: 0.5,
        ..BASE
    },
    Look {
        id: "lush-film",
        name: "Lush film",
        group: "Film",
        note: "Landscape slide film: velvet greens, violet dusk skies.",
        curve: &[(0.0, 0.0), (0.12, 0.062), (0.3, 0.25), (0.55, 0.57), (0.8, 0.86), (1.0, 1.0)],
        rich: 0.9,
        sat: 1.22,
        density: 0.26,
        bands: [
            band(-6.0, 1.08, -0.01), band(-4.0, 1.0, 0.0), band(2.0, 1.02, 0.0), band(9.0, 1.06, -0.05), band(8.0, 1.1, -0.03),
            band(6.0, 1.1, -0.04), band(4.0, 1.12, -0.01), band(-6.0, 1.1, 0.0),
        ],
        shadows: Tint(285.0, 0.008),
        highlights: Tint(20.0, 0.006),
        skin: 0.72,
        ..BASE
    },
    Look {
        id: "faded-film",
        name: "Faded film",
        group: "Film",
        note: "A print left in the sun: milky blacks, soft yellow light.",
        curve: &[(0.0, 0.105), (0.12, 0.175), (0.3, 0.335), (0.55, 0.575), (0.8, 0.79), (1.0, 0.925)],
        rich: 0.4,
        sat: 0.88,
        sat_by_light: [0.8, 0.95, 0.85],
        bands: [
            band(6.0, 0.92, 0.0), band(3.0, 0.95, 0.0), band(-8.0, 0.85, 0.0), band(-10.0, 0.66, 0.0), band(-4.0, 0.8, 0.0),
            band(-22.0, 0.8, 0.0), band(0.0, 0.7, 0.0), band(8.0, 0.85, 0.0),
        ],
        shadows: Tint(228.0, 0.017),
        mids: Tint(52.0, 0.007),
        highlights: Tint(76.0, 0.028),
        skin: 0.6,
        ..BASE
    },
    Look {
        id: "old-print",
        name: "Old print",
        group: "Film",
        note: "Seventies family album: red shadows, honey highlights.",
        curve: &[(0.0, 0.07), (0.12, 0.155), (0.3, 0.33), (0.55, 0.595), (0.8, 0.82), (1.0, 0.95)],
        rich: 0.5,
        sat: 0.92,
        sat_by_light: [0.9, 1.0, 0.85],
        density: 0.08,
        bands: [
            band(8.0, 1.05, 0.0), band(4.0, 1.05, 0.0), band(-14.0, 0.95, 0.0), band(-20.0, 0.66, -0.01), band(-10.0, 0.78, 0.0),
            band(-18.0, 0.78, 0.0), band(20.0, 0.75, 0.0), band(16.0, 0.95, 0.0),
        ],
        shadows: Tint(8.0, 0.030),
        mids: Tint(40.0, 0.014),
        highlights: Tint(76.0, 0.036),
        skin: 0.3,
        ..BASE
    },
    // ── Cinema ──
    Look {
        id: "teal-orange",
        name: "Teal and orange",
        group: "Cinema",
        note: "The film poster look: warm people against cool shadows.",
        curve: &[(0.0, 0.0), (0.12, 0.085), (0.3, 0.27), (0.55, 0.575), (0.8, 0.85), (1.0, 0.99)],
        rich: 0.6,
        sat: 1.02,
        density: 0.12,
        bands: [
            band(16.0, 1.06, 0.0), band(2.0, 1.18, 0.012), band(-28.0, 0.9, 0.0), band(20.0, 0.42, -0.035), band(6.0, 1.08, -0.02),
            band(-32.0, 1.0, -0.03), band(-60.0, 0.6, -0.01), band(30.0, 0.8, 0.0),
        ],
        shadows: Tint(218.0, 0.042),
        mids: Tint(225.0, 0.004),
        highlights: Tint(62.0, 0.018),
        skin: 0.72,
        ..BASE
    },
    Look {
        id: "steel",
        name: "Cold steel",
        group: "Cinema",
        note: "Thriller grey: hard contrast, little colour.",
        curve: &[(0.0, 0.0), (0.12, 0.052), (0.3, 0.225), (0.55, 0.56), (0.8, 0.87), (1.0, 1.0)],
        rich: 0.25,
        sat: 0.56,
        density: 0.1,
        bands: [
            band(4.0, 1.15, -0.01), band(0.0, 1.05, 0.0), band(-6.0, 0.8, 0.0), band(20.0, 0.62, -0.02), band(10.0, 1.0, -0.01),
            band(-14.0, 1.1, -0.02), band(-20.0, 0.8, 0.0), SAME,
        ],
        shadows: Tint(238.0, 0.022),
        mids: Tint(230.0, 0.010),
        highlights: Tint(215.0, 0.006),
        skin: 0.8,
        ..BASE
    },
    Look {
        id: "moody-green",
        name: "Moody forest",
        group: "Cinema",
        note: "Dark, quiet greens and soft light. Good under trees.",
        curve: &[(0.0, 0.022), (0.12, 0.085), (0.3, 0.232), (0.55, 0.488), (0.8, 0.768), (1.0, 0.955)],
        rich: 0.45,
        sat: 0.88,
        density: 0.12,
        bands: [
            band(8.0, 0.95, -0.01), band(2.0, 1.0, 0.01), band(-6.0, 0.72, -0.03), band(16.0, 0.6, -0.055), band(-14.0, 0.7, -0.03),
            band(-26.0, 0.62, -0.03), band(-30.0, 0.5, -0.01), band(0.0, 0.8, 0.0),
        ],
        shadows: Tint(168.0, 0.022),
        mids: Tint(140.0, 0.006),
        highlights: Tint(82.0, 0.016),
        skin: 0.62,
        ..BASE
    },
    Look {
        id: "neon",
        name: "Neon night",
        group: "Cinema",
        note: "City lights: blue shadows, pink and cyan glow.",
        curve: &[(0.0, 0.0), (0.12, 0.085), (0.3, 0.275), (0.55, 0.59), (0.8, 0.86), (1.0, 1.0)],
        rich: 0.8,
        sat: 1.16,
        density: 0.08,
        bands: [
            band(-22.0, 1.14, 0.0), band(-24.0, 0.98, 0.0), band(-34.0, 0.82, 0.0), band(44.0, 0.8, -0.01), band(10.0, 1.2, 0.0),
            band(8.0, 1.2, -0.01), band(12.0, 1.2, 0.0), band(-6.0, 1.2, 0.0),
        ],
        shadows: Tint(272.0, 0.046),
        mids: Tint(305.0, 0.018),
        highlights: Tint(350.0, 0.014),
        skin: 0.8,
        ..BASE
    },
    Look {
        id: "blue-dusk",
        name: "Blue dusk",
        group: "Cinema",
        note: "After sunset: cool air, warm lamps.",
        curve: &[(0.0, 0.008), (0.12, 0.092), (0.3, 0.258), (0.55, 0.53), (0.8, 0.805), (1.0, 0.975)],
        rich: 0.6,
        sat: 0.96,
        density: 0.1,
        bands: [
            band(8.0, 1.06, 0.0), band(2.0, 1.14, 0.01), band(-10.0, 0.92, 0.0), band(30.0, 0.55, -0.02), band(12.0, 1.0, -0.01),
            band(4.0, 1.12, -0.02), band(-12.0, 1.0, 0.0), band(0.0, 0.95, 0.0),
        ],
        shadows: Tint(262.0, 0.042),
        mids: Tint(255.0, 0.022),
        highlights: Tint(62.0, 0.012),
        skin: 0.74,
        ..BASE
    },
    Look {
        id: "desert",
        name: "Desert",
        group: "Cinema",
        note: "Sand and heat: everything leans to ochre.",
        curve: &[(0.0, 0.012), (0.12, 0.105), (0.3, 0.29), (0.55, 0.565), (0.8, 0.825), (1.0, 0.98)],
        rich: 0.4,
        sat: 0.74,
        density: 0.08,
        bands: [
            band(16.0, 1.1, 0.0), band(6.0, 1.22, 0.0), band(-26.0, 1.2, 0.015), band(-62.0, 0.92, 0.03), band(-30.0, 0.42, 0.0),
            band(-20.0, 0.42, 0.0), band(0.0, 0.4, 0.0), band(20.0, 0.6, 0.0),
        ],
        shadows: Tint(45.0, 0.014),
        mids: Tint(72.0, 0.030),
        highlights: Tint(82.0, 0.038),
        skin: 0.3,
        ..BASE
    },
    // ── Social ──
    Look {
        id: "peach",
        name: "Peach glow",
        group: "Social",
        note: "Soft pink light and glowing skin.",
        curve: &[(0.0, 0.03), (0.12, 0.145), (0.3, 0.36), (0.55, 0.65), (0.8, 0.875), (1.0, 0.99)],
        rich: 0.5,
        sat: 1.0,
        sat_by_light: [0.85, 1.05, 0.95],
        bands: [
            band(4.0, 1.0, 0.01), band(-4.0, 1.02, 0.015), band(-16.0, 0.82, 0.01), band(-10.0, 0.58, 0.02), band(0.0, 0.76, 0.01),
            band(8.0, 0.8, 0.02), band(10.0, 0.9, 0.0), band(6.0, 1.06, 0.01),
        ],
        shadows: Tint(330.0, 0.014),
        mids: Tint(28.0, 0.013),
        highlights: Tint(52.0, 0.022),
        skin: 0.35,
        ..BASE
    },
    Look {
        id: "cafe",
        name: "Coffee shop",
        group: "Social",
        note: "Cream whites, brown shadows, calm colours.",
        curve: &[(0.0, 0.04), (0.12, 0.13), (0.3, 0.3), (0.55, 0.565), (0.8, 0.82), (1.0, 0.97)],
        rich: 0.45,
        sat: 0.84,
        density: 0.1,
        bands: [
            band(10.0, 0.98, -0.01), band(4.0, 1.08, 0.0), band(-18.0, 0.62, 0.0), band(-20.0, 0.24, -0.02), band(0.0, 0.36, -0.01),
            band(-12.0, 0.46, -0.01), band(0.0, 0.6, 0.0), band(12.0, 0.8, 0.0),
        ],
        shadows: Tint(48.0, 0.018),
        mids: Tint(60.0, 0.014),
        highlights: Tint(80.0, 0.024),
        skin: 0.45,
        ..BASE
    },
    Look {
        id: "pop",
        name: "Pop",
        group: "Social",
        note: "Bright and punchy. Stands out in a feed.",
        curve: &[(0.0, 0.0), (0.12, 0.098), (0.3, 0.315), (0.55, 0.645), (0.8, 0.90), (1.0, 1.0)],
        rich: 0.75,
        sat: 1.24,
        sat_by_light: [1.05, 1.08, 0.95],
        density: 0.06,
        bands: [
            band(-2.0, 1.04, 0.0), SAME, band(-8.0, 0.98, 0.01), band(6.0, 0.88, -0.01), band(4.0, 1.12, 0.0), band(-10.0, 1.08, 0.0),
            band(0.0, 1.05, 0.0), band(0.0, 1.08, 0.0),
        ],
        shadows: Tint(250.0, 0.006),
        skin: 0.68,
        ..BASE
    },
    Look {
        id: "pastel",
        name: "Pastel",
        group: "Social",
        note: "Light, powdery colours with a hint of lilac.",
        curve: &[(0.0, 0.075), (0.12, 0.2), (0.3, 0.41), (0.55, 0.675), (0.8, 0.87), (1.0, 0.975)],
        rich: 0.15,
        sat: 0.84,
        sat_by_light: [0.75, 0.95, 1.05],
        bands: [
            band(-6.0, 0.92, 0.02), band(-2.0, 0.96, 0.02), band(-6.0, 0.85, 0.02), band(16.0, 0.68, 0.035), band(6.0, 0.95, 0.03),
            band(10.0, 0.96, 0.035), band(0.0, 1.0, 0.02), band(-4.0, 1.0, 0.02),
        ],
        shadows: Tint(285.0, 0.016),
        mids: Tint(320.0, 0.006),
        highlights: Tint(75.0, 0.012),
        skin: 0.5,
        ..BASE
    },
    // ── Black & white ──
    Look {
        id: "mono",
        name: "Classic",
        group: "Black & white",
        note: "Full, even greys with a firm black.",
        curve: &[(0.0, 0.0), (0.12, 0.085), (0.3, 0.27), (0.55, 0.575), (0.8, 0.855), (1.0, 1.0)],
        bands: [
            band(0.0, 1.0, 0.04), band(0.0, 1.0, 0.075), band(0.0, 1.0, 0.045), band(0.0, 1.0, -0.015), band(0.0, 1.0, -0.03),
            band(0.0, 1.0, -0.07), band(0.0, 1.0, -0.03), band(0.0, 1.0, 0.0),
        ],
        mono: true,
        ..BASE
    },
    Look {
        id: "mono-bold",
        name: "Dramatic",
        group: "Black & white",
        note: "Dark skies, bright skin, strong contrast.",
        curve: &[(0.0, 0.0), (0.12, 0.04), (0.3, 0.205), (0.55, 0.565), (0.8, 0.895), (1.0, 1.0)],
        bands: [
            band(0.0, 1.0, 0.12), band(0.0, 1.0, 0.135), band(0.0, 1.0, 0.07), band(0.0, 1.0, -0.05), band(0.0, 1.0, -0.13),
            band(0.0, 1.0, -0.22), band(0.0, 1.0, -0.10), band(0.0, 1.0, 0.03),
        ],
        shadows: Tint(250.0, 0.003),
        mono: true,
        ..BASE
    },
    Look {
        id: "mono-soft",
        name: "Warm matte",
        group: "Black & white",
        note: "Soft greys with a warm paper tone.",
        curve: &[(0.0, 0.075), (0.12, 0.16), (0.3, 0.335), (0.55, 0.6), (0.8, 0.825), (1.0, 0.955)],
        bands: [
            band(0.0, 1.0, 0.03), band(0.0, 1.0, 0.06), band(0.0, 1.0, 0.045), band(0.0, 1.0, 0.0), band(0.0, 1.0, -0.02),
            band(0.0, 1.0, -0.04), band(0.0, 1.0, -0.02), band(0.0, 1.0, 0.02),
        ],
        shadows: Tint(50.0, 0.014),
        mids: Tint(65.0, 0.012),
        highlights: Tint(85.0, 0.014),
        mono: true,
        ..BASE
    },
];

pub fn find(id: &str) -> Option<&'static Look> {
    LOOKS.iter().find(|l| l.id == id)
}

/// A look with its curve worked out, ready to be put on many colours.
pub struct Baked {
    look: &'static Look,
    curve: Curve,
}

impl Baked {
    pub fn new(look: &'static Look) -> Self {
        Self { look, curve: Curve::new(look.curve) }
    }

    /// A JPEG's colour to the look's.
    pub fn apply(&self, c: [f32; 3]) -> [f32; 3] {
        let l = self.look;
        let start = color::oklab(color::decode3(c));
        let was = color::chroma(start);
        if l.mono {
            return self.grey(start, was);
        }
        let skin = color::skin(start) * l.skin;
        let b = blend_bands(&l.bands, start, was);

        // Each hue: turned, stronger or weaker, lighter or darker.
        let h = color::hue(start) + b.turn;
        let by_light = {
            let [s, m, hi] = l.sat_by_light;
            let t = start[0];
            if t < 0.5 { color::lerp(s, m, color::smooth(0.1, 0.5, t)) } else { color::lerp(m, hi, color::smooth(0.55, 0.95, t)) }
        };
        let strong = was * l.sat * b.sat * by_light;
        let amount = (was / 0.12).min(1.0);
        let light = start[0] + b.light * amount - l.density * strong * strong * 1.6;
        let turned = color::fit_gamut(color::lch(light, strong, h), was);
        let c1 = color::encode3(color::from_oklab(turned).map(|v| v.clamp(0.0, 1.0)));

        // Tone.
        let c2 = crate::develop::tone_keeping_hue(c1, |v| self.curve.at(v).clamp(0.0, 1.0), l.rich);
        let mut lab = color::oklab(color::decode3(c2));

        // Skin goes back to its own hue, and most of the way to its own strength.
        if skin > 0.0 && was > 1e-4 {
            let own = color::hue(start);
            let now = color::hue(lab);
            let k = color::chroma(lab);
            let target = was * (lab[0] / start[0].max(0.05)).clamp(0.75, 1.25);
            lab = color::lch(lab[0], color::lerp(k, target, skin * 0.8), now + color::hue_gap(now, own) * skin);
        }

        // Tints, most in the shadows and highlights they are for; none in pure black.
        let lab = self.tint(lab, 1.0 - 0.45 * skin);
        let edge = color::chroma(lab).min(was);
        color::encode3(color::from_oklab(color::fit_gamut(lab, edge)).map(|v| v.clamp(0.0, 1.0)))
    }

    fn tint(&self, lab: [f32; 3], k: f32) -> [f32; 3] {
        let l = self.look;
        let t = lab[0];
        let low = (1.0 - color::smooth(0.18, 0.62, t)) * color::smooth(0.02, 0.2, t);
        let high = color::smooth(0.55, 0.92, t);
        let mid = color::smooth(0.15, 0.45, t) * (1.0 - color::smooth(0.7, 0.98, t));
        let mut out = lab;
        for (Tint(h, s), w) in [(l.shadows, low), (l.mids, mid), (l.highlights, high)] {
            if s > 0.0 {
                let d = color::lch(0.0, s * w * k, h);
                out[1] += d[1];
                out[2] += d[2];
            }
        }
        out
    }

    fn grey(&self, start: [f32; 3], was: f32) -> [f32; 3] {
        let b = blend_bands(&self.look.bands, start, was);
        // Strong colours are told apart, near-greys stay where they are.
        let light = (start[0] + b.light * (was / 0.13).min(1.4)).clamp(0.0, 1.0);
        let v = color::encode(light * light * light);
        let v = self.curve.at(v).clamp(0.0, 1.0);
        let lab = self.tint(color::oklab(color::decode3([v, v, v])), 1.0);
        color::encode3(color::from_oklab(lab).map(|v| v.clamp(0.0, 1.0)))
    }
}

/// The settings for a hue between two of the eight.
fn blend_bands(bands: &[Band; 8], lab: [f32; 3], chroma: f32) -> Band {
    // Near grey a hue is only noise: no turning there.
    let sure = color::smooth(0.004, 0.03, chroma);
    let h = color::hue(lab);
    let mut i = 7;
    for (k, at) in HUES.iter().enumerate() {
        if h >= *at {
            i = k;
        }
    }
    if h < HUES[0] {
        i = 7;
    }
    let j = (i + 1) % 8;
    let span = (HUES[j] - HUES[i]).rem_euclid(360.0);
    let t = color::smooth(0.0, 1.0, (h - HUES[i]).rem_euclid(360.0) / span);
    let (a, b) = (bands[i], bands[j]);
    Band {
        turn: color::lerp(a.turn, b.turn, t) * sure,
        sat: color::lerp(1.0, color::lerp(a.sat, b.sat, t), sure),
        light: color::lerp(a.light, b.light, t) * sure,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_sound() {
        let mut ids: Vec<_> = LOOKS.iter().map(|l| l.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), LOOKS.len(), "ids are stored: one each");
        for l in LOOKS {
            assert!(GROUPS.contains(&l.group), "{}", l.id);
            assert!(!l.name.is_empty() && l.note.ends_with('.'), "{}", l.id);
            assert!(l.curve.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1), "{}: the curve rises", l.id);
            assert!(l.id.chars().all(|c| c.is_ascii_lowercase() || c == '-'));
        }
        // Reading order on screen: the groups in their order, each in one piece.
        let order: Vec<usize> = LOOKS.iter().map(|l| GROUPS.iter().position(|g| *g == l.group).unwrap()).collect();
        assert!(order.windows(2).all(|w| w[0] <= w[1]));
        let _ = (RED, ORANGE, YELLOW, GREEN, TEAL, BLUE, VIOLET, PINK);
    }

    /// Brighter in stays brighter out, and neighbours stay neighbours: what
    /// keeps steps and blotches out of skies.
    #[test]
    fn looks_are_smooth() {
        for l in LOOKS {
            let b = Baked::new(l);
            let mut last = -1.0;
            for i in 0..=255 {
                let v = i as f32 / 255.0;
                let y = color::luma(b.apply([v, v, v]));
                assert!(y >= last - 1e-3, "{} at {i}", l.id);
                last = y;
            }
            for h in 0..72 {
                for (light, c) in [(0.35, 0.06), (0.6, 0.1), (0.8, 0.05)] {
                    let at = |d: f32| color::oklab(color::decode3(b.apply(color::encode3(color::from_oklab(color::lch(light, c, h as f32 * 5.0 + d))))));
                    let (p, q) = (at(0.0), at(1.0));
                    let step = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
                    assert!(step < 0.02, "{} jumps at hue {}: {step}", l.id, h * 5);
                }
            }
        }
    }

    /// No look may turn a face green, grey or orange.
    #[test]
    fn skin_stays_skin() {
        let mut bad = Vec::new();
        for l in LOOKS.iter().filter(|l| !l.mono) {
            let b = Baked::new(l);
            // A neon sign may reach a face a little; nothing else may.
            let most = if l.id == "neon" { 26.0 } else { 18.0 };
            for c in [[224, 172, 138], [198, 134, 94], [141, 85, 54], [104, 66, 46], [236, 188, 160]] {
                let c = c.map(|v| v as f32 / 255.0);
                let (p, q) = (color::oklab(color::decode3(c)), color::oklab(color::decode3(b.apply(c))));
                let turn = color::hue_gap(color::hue(p), color::hue(q));
                let k = color::chroma(q) / color::chroma(p);
                if turn.abs() > most || !(0.5..1.5).contains(&k) {
                    bad.push(format!("{} turns {c:.2?} by {turn:.0} degrees, {k:.2} times as strong", l.id));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
