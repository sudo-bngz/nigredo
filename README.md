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

`--seed N` starts from a given seed. `--out DIR` chooses where exports go; the
default is a `nigredo` folder in your pictures.

## Play

The toolbar follows the original: style, line weight, colour and opacity, then two
menus. **Create** chooses what your hand makes, **Affect** what happens to it. The
strip below shows the options of whatever is active.

![The tools: ink, shapes, blots, shards and speed shapes](docs/sheet.png)

| Create | Key | |
| --- | --- | --- |
| Shapes | `f` | a freehand shape or line |
| Speed Shapes | `v` | thrown ahead of your hand, further when you move faster |
| Ink | `i` | a line that follows the weight of your hand |
| Blots | `b` | soft stains |
| Shards | `s` | angular splinters |

| Affect | Key | |
| --- | --- | --- |
| Mirror | `m` | x, y, both |
| Color Switcher | `c` | each shape wanders from your colour |
| Blindness | `d` | you see the mark only once it is done |

| Key | |
| --- | --- |
| `up` `down` | size |
| `left` `right` | chaos: how far chance may stray from your hand |
| `o` | style: fill or line (not for ink) |
| `x` | foreground or background colour |
| `t` | opacity: 100, 50 or 15 % |
| `r` | reroll: the same gestures, with new chance |
| `e` | export SVG and PNG |
| `cmd`/`ctrl` `n` | clear; the sheet is gone unless exported |
| `tab` | hide the toolbar |
| `h` | help |

Changing the background colour also changes everything drawn with it.

There is no undo.

A tablet's pressure sets the weight of the line. With a mouse, a slow hand
leaves more ink.

## How it works

A drawing is a seed and a list of marks. A mark stores the gesture and its
settings, never the resulting outline. The shapes are computed from the gesture
and the seed, so the same seed always gives the same drawing, and `r` only has to
change the seed. The engine is a library (`src/lib.rs`) that knows nothing about
windows.
