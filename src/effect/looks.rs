//! Several effects at once, tuned to go together.

use super::Effect;
use super::Filter as F;

pub struct Look {
    pub name: &'static str,
    pub about: &'static str,
    list: &'static [(F, &'static [f32])],
}

impl Look {
    pub fn effects(&self) -> Vec<Effect> {
        self.list.iter().map(|(filter, values)| Effect::new(*filter).with(values)).collect()
    }
}

pub const LOOKS: &[Look] = &[
    Look {
        name: "Super 8",
        about: "A summer of 1974",
        list: &[
            (F::Faded, &[30.0, 45.0, 30.0, 14.0]),
            (F::Halation, &[45.0, 14.0, 60.0, 14.0]),
            (F::OldFilm, &[45.0, 40.0, 30.0, 30.0, 35.0]),
            (F::Vignette, &[60.0, 50.0]),
        ],
    },
    Look {
        name: "Daguerreotype",
        about: "Silver on copper",
        list: &[
            (F::Mono, &[40.0, 50.0, 10.0, 30.0]),
            (F::Sepia, &[45.0, 25.0]),
            (F::Soft, &[45.0, 8.0]),
            (F::Worn, &[18.0, 14.0]),
            (F::Vignette, &[80.0, 40.0, 75.0]),
        ],
    },
    Look {
        name: "Riso zine",
        about: "Two inks, printed fast",
        list: &[(F::Riso, &[345.0, 200.0, 40.0, 40.0]), (F::Paper, &[25.0, 4.0, 40.0])],
    },
    Look {
        name: "Newspaper",
        about: "Yesterday's",
        list: &[
            (F::Halftone, &[4.5, 45.0, 75.0, 0.0]),
            (F::Faded, &[35.0, 20.0, 45.0, 16.0]),
            (F::Paper, &[35.0, 5.0, 60.0]),
        ],
    },
    Look {
        name: "Comic",
        about: "Dots and thick lines",
        list: &[(F::Vibrance, &[60.0, 25.0]), (F::Posterize, &[5.0]), (F::Cmyk, &[5.0, 40.0, 0.0])],
    },
    Look {
        name: "Lost tape",
        about: "Recorded over twice",
        list: &[
            (F::Vibrance, &[40.0, 10.0]),
            (F::Vhs, &[65.0, 45.0, 45.0, 40.0, 50.0]),
            (F::Tube, &[30.0, 15.0, 30.0, 30.0, 3.0]),
        ],
    },
    Look {
        name: "Broken screen",
        about: "It fell",
        list: &[
            (F::Glitch, &[60.0, 28.0, 80.0, 80.0]),
            (F::Split, &[7.0, 0.0, 30.0]),
            (F::Tube, &[35.0, 35.0, 0.0, 30.0, 3.0]),
        ],
    },
    Look {
        name: "Blueprint",
        about: "White on blue",
        list: &[(F::Invert, &[]), (F::Cyanotype, &[85.0, 25.0]), (F::Paper, &[30.0, 5.0, 35.0])],
    },
    Look {
        name: "Noir",
        about: "Rain and one lamp",
        list: &[
            (F::Mono, &[25.0, 45.0, 30.0, 45.0]),
            (F::Bloom, &[35.0, 30.0, 60.0]),
            (F::Grain, &[45.0, 1.0, 70.0]),
            (F::Vignette, &[90.0, 38.0, 70.0]),
        ],
    },
    Look {
        name: "Instant 1979",
        about: "Shaken, not faster",
        list: &[
            (F::Instant, &[60.0, 40.0, 45.0, 45.0]),
            (F::Grain, &[20.0, 1.2, 50.0]),
            (F::Leak, &[40.0, -40.0, 35.0, 18.0]),
        ],
    },
    Look {
        name: "Cross roll",
        about: "Green shadows, yellow light",
        list: &[(F::Cross, &[90.0, 35.0]), (F::Grain, &[25.0, 1.0]), (F::Vignette, &[45.0, 55.0])],
    },
    Look {
        name: "Night drive",
        about: "Teal and orange",
        list: &[
            (F::Exposure, &[-1.3, 0.8, 0.0]),
            (F::SplitTone, &[195.0, 80.0, 28.0, 60.0, -20.0]),
            (F::Contrast, &[0.0, 25.0]),
            (F::Vignette, &[60.0, 50.0, 70.0, 40.0]),
            (F::Bloom, &[18.0, 26.0, 55.0]),
        ],
    },
    Look {
        name: "Infrared",
        about: "Heat instead of light",
        list: &[(F::Palette, &[2.0, 0.0, 1.0]), (F::Bloom, &[45.0, 18.0, 45.0])],
    },
    Look {
        name: "Acid",
        about: "The colors run",
        list: &[
            (F::Palette, &[4.0, 0.0, 2.0, 0.2]),
            (F::Heat, &[8.0, 90.0, 0.2]),
            (F::Split, &[4.0, 90.0, 40.0]),
        ],
    },
    Look {
        name: "Engraving",
        about: "From an old book",
        list: &[
            (F::Hatch, &[4.0, 35.0, 3.0, 0.0]),
            (F::Sepia, &[40.0, 15.0]),
            (F::Paper, &[35.0, 6.0, 50.0]),
        ],
    },
    Look {
        name: "Photocopied",
        about: "Glued on the walls of the club",
        list: &[(F::Contrast, &[5.0, 40.0]), (F::Photocopy, &[50.0, 55.0, 45.0])],
    },
    Look {
        name: "Stained glass",
        about: "Facets with light behind",
        list: &[
            (F::Vibrance, &[70.0, 30.0]),
            (F::Crystal, &[26.0, 95.0]),
            (F::Bloom, &[40.0, 14.0, 50.0]),
        ],
    },
    Look {
        name: "Oil on canvas",
        about: "Still wet",
        list: &[(F::Oil, &[5.0]), (F::Vibrance, &[25.0, 5.0]), (F::Weave, &[35.0, 3.5])],
    },
    Look {
        name: "Neon",
        about: "Tubes in the dark",
        list: &[
            (F::Edges, &[90.0, 2.0, 0.0]),
            (F::Vibrance, &[80.0, 40.0]),
            (F::Bloom, &[90.0, 16.0, 20.0]),
        ],
    },
    Look { name: "One bit", about: "A computer of 1984", list: &[(F::Dither, &[2.5, 2.0, 0.0])] },
    Look {
        name: "Rave tape",
        about: "Filmed at 5 am, copied by a friend",
        list: &[
            (F::Bloom, &[45.0, 22.0, 30.0]),
            (F::Halation, &[45.0, 34.0, 40.0, 290.0]),
            (F::Vhs, &[45.0, 22.0, 24.0, 16.0, 14.0]),
            (F::Tube, &[28.0, 12.0, 16.0, 30.0, 3.0]),
            (F::Contrast, &[14.0, 26.0]),
            (F::Grain, &[34.0, 1.2, 80.0]),
            (F::Vignette, &[55.0, 55.0, 70.0, 40.0]),
        ],
    },
    Look {
        name: "Flyer",
        about: "Found on a car after the party",
        list: &[
            (F::Contrast, &[0.0, 30.0]),
            (F::Halftone, &[6.0, 45.0, 70.0, 100.0]),
            (F::Split, &[3.0, 0.0, 30.0]),
            (F::Grain, &[40.0, 1.4, 70.0]),
        ],
    },
    Look {
        name: "Laser haze",
        about: "Smoke in front of the lights",
        list: &[
            (F::ZoomBlur, &[30.0, 50.0, 50.0, 55.0]),
            (F::Bloom, &[80.0, 40.0, 14.0]),
            (F::Split, &[3.0, 0.0, 60.0]),
            (F::Grain, &[30.0, 1.0, 80.0]),
        ],
    },
];
