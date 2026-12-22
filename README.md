# nigredo

A sketching instrument for the shapeless first stage of an idea.

In alchemy, *nigredo* is the blackening: matter returns to chaos before it takes
form. This program is for that moment. You make many shapes quickly, you keep
none of them too seriously, and something looks back at you.

![The four tools: ink, form, blot and shard](docs/sheet.png)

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

| Key | |
| --- | --- |
| `i` `f` `b` `s` | ink, form, blot, shard |
| `up` `down` | size |
| `left` `right` | chaos: how far chance may stray from your hand |
| `x` | black or white |
| `t` | tone: 100, 50 or 15 % |
| `o` | outline only (not for ink) |
| `m` | mirror: x, y, both |
| `r` | reroll: the same gestures, with new chance |
| `e` | export SVG and PNG |
| `cmd`/`ctrl` `n` | new sheet; the current one is gone unless exported |
| `tab` | hide the bar |
| `h` | help |

There is no undo.

A tablet's pressure sets the weight of the line. With a mouse, a slow hand
leaves more ink.

## How it works

A drawing is a seed and a list of marks. A mark stores the gesture and its
settings, never the resulting outline. The shapes are computed from the gesture
and the seed, so the same seed always gives the same drawing, and `r` only has to
change the seed. The engine is a library (`src/lib.rs`) that knows nothing about
windows.
