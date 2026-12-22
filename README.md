# nigredo

A sketching instrument for the shapeless first stage of an idea.

In alchemy, *nigredo* is the blackening: matter returns to chaos before it takes
form. This program is for that moment. You make many shapes quickly, you keep
none of them too seriously, and something looks back at you.

![The nigredo window, with its toolbar and a mirrored drawing](docs/window.png)

It is a new program written in Rust, inspired by
[Alchemy](https://github.com/karldd/Alchemy) by Karl D. D. Willis and Jacob Hina.
It shares ideas with it, not code.

## Run

```sh
cargo run --release
```

On Linux this needs the ALSA headers (`libasound2-dev` on Debian and Ubuntu).

`--seed N` starts from a given seed. `--out DIR` chooses where exports go first; the
default is a `nigredo` folder in your pictures.

## Play

The toolbar follows the original: style, line weight, colour and opacity, then two
menus. **Create** chooses what your hand makes, **Affect** what happens to it. The
strip below shows the options of whatever is active.

![Ten tools, then five of the affects](docs/sheet.png)

| Create | Key | |
| --- | --- | --- |
| Shapes | `f` | a freehand shape or line |
| Speed Shapes | `v` | thrown ahead of your hand, further when you move faster |
| Ink | `i` | a line that follows the weight of your hand |
| Blots | `b` | soft stains |
| Shards | `s` | angular splinters |
| Type Shapes | `l` | letters scattered along the way |
| Web | `w` | threads tied between nearby points of your line |
| Roots | `g` | branches growing out of your line |
| Dry Brush | `u` | separate hairs that run out of ink |
| Mic Shapes | `a` | a line shaken by sound |

| Affect | Key | |
| --- | --- | --- |
| Mirror | `m` | x, y, both |
| Kaleidoscope | `k` | 2 to 12 turns around the centre |
| Echo | `p` | smaller, fainter copies receding to the centre |
| Displace | `j` | a slow field bends everything |
| Glitch | `q` | horizontal slices slip out of place |
| Gradient | `y` | the ink runs out across each shape |
| Color Switcher | `c` | each shape wanders from your colour |
| Sound | `n` | what is heard sets the weight of your hand, for any tool |
| Blindness | `d` | you see the mark only once it is done |

| Key | |
| --- | --- |
| `up` `down` | size |
| `left` `right` | chaos: how far chance may stray from your hand |
| `o` | style: fill or line (not for ink) |
| `x` | foreground or background colour |
| `t` | opacity: 100, 50 or 15 % |
| `r` | reroll: the same gestures, with new chance |
| `e` | export |
| `cmd`/`ctrl` `n` | clear; the sheet is gone unless exported |
| `tab` | hide the toolbar |
| `h` | help |

Changing the background colour also changes everything drawn with it.

Affects add up. Displace and Glitch belong to the drawing, not to the mark:
everything is bent and cut in the same places.

### Sound

Mic Shapes and Sound listen to an audio input. Choose it in the strip, where
there is also a meter and a gain. On an interface with several inputs, the
loudest one counts. Nigredo keeps only how loud it was, never the sound, and
closes the input as soon as nothing uses it.

macOS asks for the microphone on behalf of the application that started nigredo,
which is your terminal. If the meter stays still, allow it in System Settings,
Privacy & Security, Microphone.

### Export

![The export screen, with a preview, the settings and the weight of the file](docs/export.png)

`e` opens the export screen. The preview is the encoded file itself, read back:
what you see, and the weight you read, are what is saved. `enter` exports, `esc`
goes back.

| Format | |
| --- | --- |
| PNG | exact, transparent, with a limited palette if you want, can move |
| JPEG | quality, progressive |
| WebP | quality or lossless, transparent, can move |
| TIFF | exact, transparent, LZW or ZIP |
| GIF | 2 to 256 colors, dither, transparent, can move |
| SVG, PDF | outlines, at any size |

Sizes are in pixels with a print resolution. There are presets for the sheet,
for Instagram, for screens, for A4 and A3, and for record sleeves and labels.
Export the whole sheet or only the drawing.

PNG, WebP and GIF can move. **Replay** shows the drawing making itself, gesture
after gesture. **Boil** loops the same gestures through several seeds.

![A drawing making itself](docs/replay.gif)

There is no undo.

A tablet's pressure sets the weight of the line. With a mouse, a slow hand
leaves more ink.

## How it works

A drawing is a seed and a list of marks. A mark stores the gesture and its
settings, never the resulting outline. The shapes are computed from the gesture
and the seed, so the same seed always gives the same drawing, and `r` only has to
change the seed. The engine is a library (`src/lib.rs`) that knows nothing about
windows.
