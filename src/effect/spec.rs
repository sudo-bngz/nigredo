//! The filters, their names and their knobs.

use serde::{Deserialize, Serialize};

use super::MIX;
use crate::patch::{Curve, Knob};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Color,
    Vintage,
    Print,
    Focus,
    Distort,
    Style,
}

impl Family {
    pub const ALL: [Self; 6] =
        [Self::Color, Self::Vintage, Self::Print, Self::Focus, Self::Distort, Self::Style];

    pub fn name(self) -> &'static str {
        match self {
            Self::Color => "Color",
            Self::Vintage => "Vintage and light",
            Self::Print => "Print and texture",
            Self::Focus => "Blur and focus",
            Self::Distort => "Distort",
            Self::Style => "Style",
        }
    }
}

pub struct Spec {
    pub name: &'static str,
    pub about: &'static str,
    pub family: Family,
    pub knobs: &'static [Knob],
}

const fn knob(name: &'static str, low: f32, high: f32, rest: f32, curve: Curve) -> Knob {
    Knob { name, low, high, rest, curve, jack: true }
}

/// From nothing to all of it.
const fn part(name: &'static str, rest: f32) -> Knob {
    knob(name, 0.0, 100.0, rest, Curve::Linear)
}

/// Less or more.
const fn both(name: &'static str, rest: f32) -> Knob {
    knob(name, -100.0, 100.0, rest, Curve::Linear)
}

const fn size(name: &'static str, low: f32, high: f32, rest: f32) -> Knob {
    knob(name, low, high, rest, Curve::Exponential)
}

const fn whole(name: &'static str, low: f32, high: f32, rest: f32) -> Knob {
    knob(name, low, high, rest, Curve::Whole)
}

const fn hue(name: &'static str, rest: f32) -> Knob {
    knob(name, 0.0, 360.0, rest, Curve::Linear)
}

const fn angle(name: &'static str, rest: f32) -> Knob {
    knob(name, -180.0, 180.0, rest, Curve::Linear)
}

/// New chance this many times in a second of the film.
const RATE: Knob = whole("Rate", 0.0, 24.0, 12.0);
/// Turns in a second.
const SPEED: Knob = knob("Speed", -2.0, 2.0, 0.0, Curve::Linear);
const X: Knob = part("X", 50.0);
const Y: Knob = part("Y", 50.0);

macro_rules! filters {
    ($($family:ident { $($id:ident $name:literal $about:literal [$($knob:expr),* $(,)?])* })*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum Filter { $($($id,)*)* }

        impl Filter {
            pub const ALL: &'static [Self] = &[$($(Self::$id,)*)*];

            pub fn spec(self) -> &'static Spec {
                match self {
                    $($(Self::$id => {
                        const KNOBS: &[Knob] = &[$($knob),*];
                        &Spec { name: $name, about: $about, family: Family::$family, knobs: KNOBS }
                    })*)*
                }
            }
        }
    };
}

filters! {
    Color {
        Contrast "Contrast" "Brightness and contrast" [both("Brightness", 0.0), both("Contrast", 20.0)]
        Exposure "Exposure" "Light, as on a camera"
            [knob("Exposure", -3.0, 3.0, 0.5, Curve::Linear), size("Gamma", 0.25, 4.0, 1.0), both("Offset", 0.0)]
        Levels "Levels" "Where black, gray and white are"
            [part("Black", 5.0), size("Gray", 0.2, 5.0, 1.0), part("White", 95.0), part("Low", 0.0), part("High", 100.0)]
        Tones "Shadows and highlights" "Each part of the light by itself"
            [both("Shadows", 30.0), both("Midtones", 0.0), both("Highlights", -20.0)]
        Hue "Hue and saturation" "Turns all the colors" [angle("Hue", 0.0), both("Saturation", 20.0), both("Lightness", 0.0)]
        Vibrance "Vibrance" "Wakes the dull colors first" [both("Vibrance", 50.0), both("Saturation", 0.0)]
        Warmth "White balance" "Warmer or colder" [both("Warmth", 30.0), both("Tint", 0.0)]
        SplitTone "Split toning" "One color for the shadows, one for the light"
            [hue("Shadow hue", 220.0), part("Shadows", 40.0), hue("Light hue", 40.0), part("Light", 40.0), both("Balance", 0.0)]
        Mono "Black and white" "With the weight of each color"
            [part("Red", 30.0), part("Green", 59.0), part("Blue", 11.0), both("Contrast", 10.0)]
        Invert "Invert" "The negative" []
        Posterize "Posterize" "Only a few shades" [whole("Levels", 2.0, 16.0, 4.0)]
        Threshold "Threshold" "Black or white" [part("Level", 50.0), part("Softness", 4.0)]
        Colorize "Colorize" "All in one color" [hue("Hue", 210.0), part("Saturation", 60.0), both("Lightness", 0.0)]
        Duotone "Duotone" "From one ink to another" [hue("Dark hue", 250.0), hue("Light hue", 40.0), part("Color", 80.0)]
        Palette "Gradient map" "Light becomes color"
            [whole("Palette", 1.0, 12.0, 1.0), part("Shift", 0.0), whole("Repeat", 1.0, 6.0, 1.0), SPEED]
        Solarize "Solarize" "Light turned over past a point" [part("Level", 50.0)]
        Channels "Channel swap" "Red, green and blue change places" [whole("Order", 1.0, 5.0, 1.0)]
    }
    Vintage {
        Sepia "Sepia" "An old photograph" [part("Tone", 80.0), part("Fade", 20.0)]
        Faded "Faded" "Years in the sun" [part("Fade", 45.0), both("Warmth", 25.0), hue("Cast hue", 30.0), part("Cast", 12.0)]
        Cross "Cross process" "The wrong chemistry" [part("Strength", 70.0), both("Contrast", 20.0)]
        Instant "Instant photo" "Washed, warm and soft" [part("Wash", 50.0), both("Warmth", 30.0), part("Glow", 35.0), part("Corners", 40.0)]
        Cyanotype "Cyanotype" "A blueprint" [part("Depth", 70.0), both("Contrast", 20.0)]
        OldFilm "Old film" "Dust, scratches and a trembling lamp"
            [part("Grain", 35.0), part("Dust", 35.0), part("Scratches", 35.0), part("Flicker", 25.0), part("Shake", 20.0), RATE]
        Grain "Film grain" "Finer in the light" [part("Amount", 35.0), size("Size", 0.5, 8.0, 1.0), part("Shadows", 60.0), RATE]
        Vignette "Vignette" "Darker or lighter corners"
            [both("Amount", 55.0), part("Size", 55.0), part("Softness", 60.0), part("Roundness", 40.0)]
        Leak "Light leak" "Light through the camera" [part("Strength", 65.0), angle("Side", -30.0), part("Size", 45.0), hue("Hue", 18.0)]
        Halation "Halation" "Red light around the bright" [part("Strength", 60.0), size("Radius", 2.0, 80.0, 18.0), part("Level", 60.0), hue("Hue", 12.0)]
        Bloom "Bloom" "The bright spills over" [part("Strength", 35.0), size("Radius", 2.0, 120.0, 24.0), part("Level", 55.0)]
        Vhs "Video tape" "Smeared color and lost lines"
            [part("Smear", 50.0), part("Shift", 35.0), part("Lines", 35.0), part("Noise", 30.0), part("Tracking", 30.0), RATE]
        Tube "Old screen" "A bulging tube" [part("Lines", 45.0), part("Mask", 30.0), part("Bulge", 35.0), part("Glow", 40.0), size("Size", 2.0, 16.0, 4.0)]
    }
    Print {
        Noise "Noise" "Chance on every point" [part("Amount", 30.0), size("Size", 0.5, 30.0, 1.0), part("Color", 0.0), RATE]
        Paper "Paper" "Its relief and its fibers" [part("Depth", 40.0), size("Size", 1.0, 40.0, 6.0), part("Fibers", 40.0)]
        Weave "Canvas" "Threads under the paint" [part("Depth", 40.0), size("Size", 1.5, 20.0, 4.0)]
        Halftone "Halftone" "Dots of one ink" [size("Size", 2.0, 40.0, 7.0), angle("Angle", 45.0), part("Sharpness", 80.0), part("Color", 0.0)]
        Cmyk "Four color print" "Cyan, magenta, yellow and black dots" [size("Size", 2.0, 40.0, 6.0), part("Black", 60.0), part("Misprint", 10.0)]
        Riso "Risograph" "Two inks that miss each other"
            [hue("First ink", 350.0), hue("Second ink", 195.0), part("Misprint", 35.0), part("Grain", 35.0)]
        Photocopy "Photocopy" "A copy of a copy" [part("Level", 50.0), part("Dirt", 35.0), part("Streaks", 30.0)]
        Dither "Dither" "Few colors, many points" [size("Size", 1.0, 16.0, 2.0), whole("Levels", 2.0, 8.0, 2.0), part("Color", 100.0)]
        Hatch "Engraving" "Lines that cross in the dark" [size("Size", 2.0, 30.0, 5.0), angle("Angle", 30.0), whole("Layers", 1.0, 4.0, 3.0), part("Color", 0.0)]
        Worn "Worn print" "Ink that did not hold" [part("Wear", 35.0), size("Size", 1.0, 60.0, 8.0)]
    }
    Focus {
        Blur "Blur" "Out of focus" [size("Radius", 0.3, 150.0, 6.0)]
        Motion "Motion blur" "Along a line" [size("Length", 1.0, 300.0, 40.0), angle("Angle", 0.0)]
        ZoomBlur "Zoom blur" "Towards a point" [part("Strength", 30.0), X, Y]
        SpinBlur "Spin blur" "Around a point" [part("Strength", 20.0), X, Y]
        Tilt "Tilt shift" "A narrow band stays sharp" [size("Radius", 1.0, 60.0, 14.0), part("Place", 50.0), part("Width", 25.0), angle("Angle", 0.0)]
        Sharpen "Sharpen" "Crisper edges" [knob("Amount", 0.0, 400.0, 100.0, Curve::Linear), size("Radius", 0.3, 40.0, 1.5)]
        Soft "Soft focus" "A veil over the lens" [part("Amount", 50.0), size("Radius", 1.0, 80.0, 12.0)]
    }
    Distort {
        Split "Color split" "Red and blue drift apart" [size("Distance", 0.3, 80.0, 5.0), angle("Angle", 0.0), part("Lens", 0.0)]
        Pixelate "Pixels" "Large squares" [size("Size", 2.0, 120.0, 12.0)]
        Glitch "Glitch" "Blocks out of place" [part("Amount", 45.0), size("Blocks", 4.0, 200.0, 36.0), size("Shift", 1.0, 300.0, 50.0), part("Color", 50.0), RATE]
        Wave "Wave" "Water across the sheet" [size("Height", 0.5, 120.0, 10.0), size("Length", 5.0, 800.0, 120.0), angle("Angle", 0.0), SPEED]
        Ripple "Ripple" "A stone in the water" [size("Height", 0.5, 80.0, 10.0), size("Length", 5.0, 400.0, 60.0), X, Y, SPEED]
        Twirl "Twirl" "Around its middle" [knob("Angle", -720.0, 720.0, 120.0, Curve::Linear), part("Radius", 70.0), X, Y]
        Bulge "Bulge" "Out, or in" [both("Strength", 60.0), part("Radius", 60.0), X, Y]
        Kaleidoscope "Kaleidoscope" "Mirrors around a point" [whole("Segments", 2.0, 24.0, 6.0), angle("Turn", 0.0), size("Zoom", 0.3, 4.0, 1.0), X, Y]
        Heat "Heat" "Hot air" [size("Strength", 0.5, 120.0, 10.0), size("Size", 5.0, 400.0, 60.0), SPEED]
        Crystal "Crystals" "Broken into facets" [size("Size", 3.0, 200.0, 22.0), part("Chance", 90.0)]
        Slices "Slices" "Cut, then moved" [whole("Count", 2.0, 80.0, 14.0), size("Shift", 1.0, 400.0, 40.0), angle("Angle", 0.0), RATE_OFF]
        Sort "Pixel sort" "Lines that melt" [part("Low", 15.0), part("High", 85.0), size("Length", 5.0, 1000.0, 200.0), whole("Down", 0.0, 1.0, 1.0)]
        Tiles "Tiles" "The same, many times" [whole("Count", 1.0, 12.0, 3.0), whole("Mirror", 0.0, 1.0, 1.0)]
    }
    Style {
        Edges "Edges" "Only the outlines" [part("Strength", 60.0), size("Width", 0.5, 12.0, 1.5), part("Dark", 0.0)]
        Emboss "Emboss" "Lit from one side" [part("Height", 50.0), angle("Angle", -135.0), size("Width", 0.5, 20.0, 1.5), part("Color", 0.0)]
        Oil "Oil paint" "Flat strokes" [size("Radius", 1.0, 40.0, 6.0)]
        Rough "Rough edges" "Ink that drinks into the paper" [size("Amount", 0.5, 40.0, 3.0), size("Size", 1.0, 60.0, 6.0)]
        Outline "Outline" "A line around the ink of a layer" [size("Width", 0.5, 40.0, 3.0), hue("Hue", 0.0), part("Color", 0.0), part("Light", 0.0)]
        Shadow "Shadow" "Under the ink of a layer" [size("Distance", 0.5, 150.0, 10.0), angle("Angle", 45.0), size("Blur", 0.5, 80.0, 8.0), part("Darkness", 45.0)]
        Halo "Halo" "Light around the ink of a layer" [part("Strength", 80.0), size("Radius", 1.0, 120.0, 16.0), hue("Hue", 45.0), part("Color", 80.0)]
    }
}

/// Still unless one asks.
const RATE_OFF: Knob = whole("Rate", 0.0, 24.0, 0.0);

impl Filter {
    /// One of its knobs. The mix comes after its own.
    pub fn knob(self, i: usize) -> Option<&'static Knob> {
        let knobs = self.spec().knobs;
        knobs.get(i).or((i == knobs.len()).then_some(&MIX))
    }

    /// Whether it only does something where there is no ink: the sheet has none.
    pub fn needs_layer(self) -> bool {
        matches!(self, Self::Outline | Self::Shadow | Self::Halo)
    }
}
