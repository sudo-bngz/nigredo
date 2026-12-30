# nigredo

A sketching instrument for the shapeless first stage of an idea.

In alchemy, *nigredo* is the blackening: matter returns to chaos before it takes
form. This program is for that moment. You make many shapes quickly, you keep
none of them too seriously, and something looks back at you.

![The nigredo window, with its toolbar and a mirrored drawing](docs/window.png)

It is a new program written in Rust, inspired by
[Alchemy](https://github.com/karldd/Alchemy) by Karl D. D. Willis and Jacob Hina.
It shares ideas with it, not code.

**[Read the guide](https://sudo-bngz.github.io/nigredo/)**: examples step by step, every
module, and all the presets moving.

## Install

[Download it](https://github.com/sudo-bngz/nigredo/releases/latest) for macOS, Windows or
Linux. MP4, MOV and tracks of your own also need [ffmpeg](https://ffmpeg.org).

## Build it yourself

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
| `x` | foreground or background color |
| `t` | opacity: 100, 50 or 15 % |
| `space` | patch: modules and cables |
| `cmd`/`ctrl` `1` to `9` | draw with this patch |
| `alt` click | pick a mark and its patch |
| `enter` | play and pause |
| `z` | guides: center, thirds, the zones that Instagram covers |
| `r` | reroll: the same gestures, with new chance |
| `e` | export |
| `cmd`/`ctrl` `s` | save, and with `shift` under another name |
| `cmd`/`ctrl` `o` | open |
| `cmd`/`ctrl` `i` | import pictures and videos |
| `cmd`/`ctrl` `n` | clear |
| `cmd`/`ctrl` `z` | undo, and with `shift` redo |
| `cmd`/`ctrl` `k` | keep this version |
| `cmd`/`ctrl` `shift` `h` | history |
| `cmd`/`ctrl` `l` | layers |
| `cmd`/`ctrl` `shift` `n` | new layer |
| `cmd`/`ctrl` `g` | group the chosen layers, and `shift` to ungroup |
| `f2` | rename the layer or the group |
| `cmd`/`ctrl` `t` | arrangement |
| `cmd`/`ctrl` `shift` `l` | live |
| `tab` | hide the toolbar |
| `h` | help |

**Light** and **Dark**, on the right of the toolbar, change the theme of the interface.
Nigredo remembers it. The sheet keeps its own color.

Drawing with the background colour erases the layer you are on.

**Format** gives the sheet a real size: a reel, a post, HD, A4, A3, a record sleeve or
your own. What is on the sheet is what is exported.

![A reel on its grey table, with guides](docs/format.png)

### Plain tools

On the left of the sheet: **Brush**, **Eraser**, **Line**, **Rectangle**, **Ellipse** and
**Fill**, which leave nothing to chance, and **Select**, which moves, turns, resizes,
recolors and copies any mark that is drawn. Their keys are `shift` with `b`, `x`, `l`,
`r`, `e`, `f` and `v`. Holding `shift` while you draw keeps lines and shapes even.

![The plain tools, and a circle that is being resized](docs/plain.png)

Affects add up. Displace and Glitch belong to the drawing, not to the mark:
everything is bent and cut in the same places.

### Live

![The live view: pads that play, two scenes, and the sheet as people see it](docs/live.png)

**Live** plays a drawing in front of people. Each layer or group is a pad, which a
click or its letter starts and stops on the beat, with a transition. A **scene** is a
set of pads under one digit. The space bar taps the tempo, `b` goes to black, and
**Output** opens the window for the projector. You can draw meanwhile.

**Record** writes down what you play: pads, transitions, knobs and black become the
clips and the automation of the arrangement, ready to be corrected and exported.

[Play live, step by step](https://sudo-bngz.github.io/nigredo/first-set.html) teaches it
in eight short films.

The tempo can also come from another machine that sends a **MIDI clock**: choose it under
**Clock**, which is there when one is heard. Its song and the bars here start together.

**Loop my hand** (`n`) records gestures as you make them: each one comes back in time,
every beat, bar or loop, then fades or stays. Draw over them turn after turn, take the
last turn away with backspace, or clear them all. They loop in films and exports too.

Eight **knobs** move the opacity, place, size and turn of a pad, the light of the stage and
the effects of the whole sheet, one thing or several at a time. Press **MIDI**, click a knob,
a pad or a scene, and move something on your controller: it plays it from then on.

The **sound of the room** can turn the knobs too, from a microphone or a sound card: the
kick, the bass, the mids, the hats, the highs or all of it, each knob with its own reach.

![The knobs: one turns a pad, another moves and enlarges it, a third brings in a kaleidoscope](docs/knobs.png)

![The looper: three gestures on a layer of their own, drawn again every bar](docs/loop.png)

Loops are drawn beforehand, in the background, and the graphics card lays them on
one another. A pad can start before its loop is ready: it is only less fluid.

### Files

A drawing is saved as a `.nigredo` file: JSON, with the gestures, layers, patches,
format and loop. It tells where the track is, but does not contain it: keep them in
the same folder to move them together. Give a file to nigredo to open it, or drop it
on the window.

What is not saved is kept aside every few seconds, in `nigredo/aside` in the data
folder of your system, and offered again after a crash.

### Pictures and videos

![A picture under a drawing, with an effect on the picture only](docs/import.png)

Drop files on the window, or press `cmd`/`ctrl` `i`: each one gets a layer, which can
be moved, resized, filtered, arranged and played live. Most kinds of pictures are read
(PNG, JPEG, WebP, TIFF, SVG, EXR, GIF..., and HEIC, RAW and PSD on a Mac), and with
ffmpeg most kinds of videos, for their first five minutes and without their sound.
Pictures are kept in the `.nigredo` file. It only tells where the videos are.

### Layers

![The layers panel, with a group and the effects of a layer](docs/layers.png)

Each layer has an eye, a solo, a lock, an opacity and a blend mode. Drag them to change
their order, double-click a name to change it. `cmd`/`ctrl` or `shift` click chooses several,
and `cmd`/`ctrl` `g` groups them: a group hides, fades and moves as one. Drawing with the background color
erases the layer you are on, and shows what is under it. In an SVG they are groups
with their names.

### History

![The history, with a version shown on the sheet while the pointer is over it](docs/history.png)

Every step has its name. Hold the pointer over one to see the drawing as it was,
click to go there, or drag the slider to travel through them. **Keep this version**
gives the drawing of now a name and saves it in the file, to come back to it another
day.

### Effects

![The browser of filters and looks, on the drawing itself](docs/effects.png)

A layer, a group and the whole sheet each have a list of effects: contrast, levels,
hue, white balance, film grain, light leaks, halftone, risograph, video tape,
blurs, glitches, pixel sorting, oil paint and many more. **Looks** are several of
them that go well together. Hold the pointer over one to try it on the drawing.

They change the picture and never the marks. Drag them to change their order, and
right click a slider of a layer to change it over time, in the arrangement. SVG and
PDF, which are outlines, leave them out.

### Arrange

![The arrangement: layers as tracks, with clips and automation](docs/arrange.png)

`cmd`/`ctrl` `t` puts the layers in time, as strips of paper. Drag them and their
edges, drag their golden beads inwards for a transition: fade, wipe, iris, dissolve,
slide, zoom, or draw. **Cross into the next clip** overlaps two layers. With
**Automation** on, choose a knob of the layer or of its patch, and bend its cable.

`space` plays, `cmd`/`ctrl` `e` splits a clip, `cmd`/`ctrl` `d` copies it, `backspace`
removes it. Exported films follow the arrangement.

### Patch

![The rack: an LFO turns the size of the roots and the hue of their color](docs/patch.png)

`space` opens the rack. It starts with what the toolbar was doing, as modules:
the hand, a tool, the affects, the sheet. Rewire it as you would a modular synth.

Three signals run through the cables. The **gesture** is the trail of your hand,
**ink** is the shapes, and a **control** turns a knob, like a control voltage. A
control is read at every moment of the stroke, so an LFO on the size of the roots
makes them swell along the line.

- Drag from jack to jack to plug a cable, or drop it on a module. Drag a plugged
  end away to unplug it, or double-click it.
- A small knob appears beside a plugged jack: how much the cable turns the big
  one, in either direction.
- Drag knobs up and down, with `shift` for finer moves. Double-click puts one back.
- Drag a title to move a module. Its light switches it off.
- With the rack open, tools and affects from the toolbar or the keys are added as
  modules, already plugged. A second tool brings a mixer.
- `cmd`/`ctrl` `z` undoes the patch, while the rack is open.

The rack holds several patches, as tabs, each with its own undo. `+` adds a copy, the
toolbar or a preset, and `cmd`/`ctrl` `1` to `9` choose one, even with the rack closed.

![Two patches on one drawing](docs/patches.png)

Marks remember the patch that made them. **Knobs change** one mark, the last one, or
all the marks of the patch. `alt` and a click on the sheet picks an older mark, and
brings its patch back.

| Control | |
| --- | --- |
| LFO | sine, triangle, saw or square |
| Sequencer | up to eight steps, sweep across to draw them |
| Chance | sample and hold, decided by the seed |
| Terrain | depends on where you are on the sheet |
| Envelope | rises and falls with each stroke |
| Sound | how loud the audio input is |
| Track | the kick, bass, mids and highs of a piece of music |
| Combine | adds, multiplies or compares two controls |
| Hand | the weight and the speed of your gesture |

LFO, Sequencer and Chance run on one of three clocks: **Time** never stops,
**Stroke** starts again with each mark, and **Length** follows the distance drawn,
however fast. Color, Move, VCA and Mixer are only found in the rack.

**Presets** has more than sixty patches to start from, in eight families: Ink,
Growth, Symmetry, Type, Noise, Motion, Music and Rave. Choose one, draw, then turn
its knobs: your last mark follows.

![All the presets, drawn with the same gesture](docs/presets.png)

Patches are saved as `.patch` files.

### Play

![Two marks that move: a jellyfish and a spark running along a line](docs/film.webp)

`enter` runs the patches. Waves travel along the strokes, sequencers step, fields
drift, and you can go on drawing and patching meanwhile.

- **Flow**, the knob with a small triangle, is how fast a module moves by itself.
  LFO, Sequencer, Chance, Terrain, Envelope, Displace and Glitch have one. At zero
  the module stands still.
- The **Together** clock gives the whole drawing the same value, so that it beats
  as one. With the other clocks the movement runs along the strokes.
- An Envelope set to **Pulse** sends a spark from the start of the stroke to its end.
- The strip has the position in the loop and its length. Every Flow is adjusted so
  that the end of a loop meets its beginning, whatever the length.
- Paused, the film rests on a frame, which can be drawn on and exported. **Stop**
  goes back to the still drawing.

Marks made from the toolbar move too, if they have Displace or Glitch. When the
machine cannot follow, the frames on screen get coarser. Exports never do.

### Music

**Music** in the toolbar loads a track (WAV, AIFF, FLAC, MP3, M4A, OGG...), or you
can drop the file on the window. A built-in groove is there to try it at once. The
tempo is found by itself, and the loop is counted in bars.

- Slide on the picture of the track to choose where the loop begins. It snaps to
  the nearest kick; with shift it does not.
- If the tempo is wrong, drag it or type over it.
- In the rack, the **Track** module has six outputs: **Level**, **Kick**, **Bass**,
  **Mids**, **Hats** and **Highs**. Kick and Hats jump on each hit and fall over the
  **Decay**. Bass, Mids and Highs follow how loud that part is.
- With **Stroke** or **Length** instead of **Together**, the music runs along the
  mark: its end hears what its beginning heard a moment ago. **Spread** sets how
  long ago.
- Exported as MP4 or MOV, the film has its music.

Reading a track needs [ffmpeg](https://ffmpeg.org). The groove does not.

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
| MP4 | H.264, for Instagram and everywhere else |
| MOV | ProRes, for editing, transparent |
| SVG, PDF | outlines, at any size |

Sizes are in pixels with a print resolution. There are presets for the sheet,
for Instagram, for screens, for A4 and A3, and for record sleeves and labels.
Export the whole sheet or only the drawing.

MP4 and MOV need [ffmpeg](https://ffmpeg.org) (`brew install ffmpeg`).

Exporting while the film runs gives the film. Exporting while it is paused gives
that very frame. Three things can move, in MP4, MOV, WebP, GIF and PNG:

- **Loop** runs the patches, and closes without a jump.
- **Replay** shows the drawing making itself, gesture after gesture. The patches
  can run meanwhile.
- **Boil** loops the same gestures through several seeds.

![A drawing making itself](docs/replay.gif)

A tablet's pressure sets the weight of the line. With a mouse, a slow hand
leaves more ink.

## How it works

A drawing is a seed and a list of marks. A mark stores the gesture and the patch
that turns it into shapes, never the shapes themselves. The same seed always gives
the same drawing, and `r` only has to change the seed. The toolbar is a patch like
any other (`src/patch`). The engine is a library (`src/lib.rs`) that knows nothing about
windows.

## Releases

On GitHub, open **Actions**, **release**, press **Run workflow** and give the version, such
as `1.2.3`. A tag does the same: `git tag v1.2.3 && git push origin v1.2.3`.

The program is built for each system (`.github/workflows/release.yml`), and a draft comes
in **Releases**. Try the files, then press **Publish**. The version is taken from there:
nothing has to be changed in the sources.

## The guide

The pages are in `guide/`. Their pictures and films are drawn by nigredo:

```sh
cargo run --release --example guide -- target/guide
```

`cargo run --release --example speed` measures how long the frames of heavy films take.

This needs ffmpeg. GitHub publishes the guide again after each change on `main`.

## Licence

[MIT](LICENSE). What you draw with nigredo is yours. The programs to download also contain
the work of others, under the licences in the `THIRD-PARTY.txt` that comes with them.
