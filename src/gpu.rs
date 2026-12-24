//! Lays the pads on one another on the graphics card, and does the effects of the
//! sheet there.
//!
//! Every picture has its top row first, and premultiplied colours, as everywhere
//! else in the program.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::Arc;

use eframe::egui::TextureId;
use eframe::glow::{self, HasContext, PixelUnpackData};
use nigredo::effect::{Effect, Filter as F, Lens, apply};
use nigredo::live::Pad;
use nigredo::timeline::{Mask, Pose};
use nigredo::{Blend, Colour};
use tiny_skia::Pixmap;

/// What is laid on the sheet: the loop of a pad, or what the hand has just made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ink {
    Loop(Pad),
    Sketch(Pad),
}

/// One of the pictures of the sheet, from the bottom.
pub struct Plate {
    pub ink: Ink,
    pub pose: Pose,
    pub blend: Blend,
}

struct Picture {
    texture: glow::Texture,
    /// The part of it that has ink, in pixels.
    area: [u32; 4],
}

/// A picture that can be drawn on.
#[derive(Clone, Copy)]
struct Target {
    texture: glow::Texture,
    buffer: glow::Framebuffer,
    size: [u32; 2],
}

pub struct Gpu {
    gl: Arc<glow::Context>,
    lay: glow::Program,
    effect: glow::Program,
    /// The names of the places where values go in the programs.
    places: HashMap<(glow::Program, &'static str), Option<glow::UniformLocation>>,
    corners: glow::VertexArray,
    pictures: HashMap<Ink, Picture>,
    masks: HashMap<Ink, glow::Texture>,
    /// Two sheets: each step reads one and draws on the other.
    sheets: [Target; 2],
    small: Vec<[Target; 2]>,
    /// What people see, and the same with what they do not see yet.
    out: Target,
    ghost: Target,
    out_id: TextureId,
    ghost_id: TextureId,
    /// Colours that the last effects gave to a grid of others.
    table: glow::Texture,
    toned: Option<(Vec<Effect>, f32)>,
}

const VERTEX: &str = "
out vec2 at;
void main() {
    // One triangle that covers it all.
    vec2 p = vec2(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0);
    at = p * 0.5 + 0.5;
    gl_Position = vec4(p, 0.0, 1.0);
}";

const LAY: &str = "
in vec2 at;
out vec4 colour;
uniform sampler2D under;
uniform sampler2D ink;
uniform sampler2D mask;
uniform vec2 size;
uniform vec4 area;
uniform vec2 shift;
uniform vec2 turn;
uniform float zoom;
uniform float opacity;
uniform int blend;
uniform int masked;
uniform int direct;

float mixed(float b, float s) {
    if (blend == 1) return b * s;
    if (blend == 2) return b + s - b * s;
    if (blend == 3) return b < 0.5 ? 2.0 * b * s : 1.0 - 2.0 * (1.0 - b) * (1.0 - s);
    if (blend == 4) return min(b, s);
    if (blend == 5) return max(b, s);
    if (blend == 6) return abs(b - s);
    return s;
}

void main() {
    vec2 d = (at - 0.5 - shift) * size;
    vec2 p = vec2(d.x * turn.x + d.y * turn.y, d.y * turn.x - d.x * turn.y) / zoom + size * 0.5;
    vec4 s = vec4(0.0);
    if (p.x >= area.x && p.y >= area.y && p.x <= area.z && p.y <= area.w) {
        // Beyond the border there may be ink of another frame.
        s = texture(ink, clamp(p, area.xy + 0.5, area.zw - 0.5) / size);
    }
    s *= opacity;
    if (masked == 1) s *= texture(mask, at).r;
    if (direct == 1) {
        colour = s;
        return;
    }
    vec3 b = texture(under, at).rgb;
    if (blend == 0) {
        colour = vec4(s.rgb + b * (1.0 - s.a), 1.0);
        return;
    }
    vec3 c = s.a > 0.0 ? s.rgb / s.a : vec3(0.0);
    vec3 m = vec3(mixed(b.r, c.r), mixed(b.g, c.g), mixed(b.b, c.b));
    colour = vec4(mix(b, m, s.a), 1.0);
}";

/// The effects that need more than the colour of a pixel. They follow those that
/// the processor does, in `effect/run.rs`.
const EFFECT: &str = "
in vec2 at;
out vec4 colour;
uniform sampler2D src;
uniform sampler2D near;
uniform vec2 size;
uniform int kind;
uniform float k[8];
uniform float part;
uniform float scale;
uniform int seed;

const float TAU = 6.2831853;

uniform vec2 from;
vec3 read2(vec2 u, vec2 d) { return texture(src, u + d / from).rgb; }
vec3 read(vec2 p) { return texture(src, p / size).rgb; }
float luma(vec3 c) { return dot(c, vec3(0.299, 0.587, 0.114)); }
float smooth2(float a, float b, float v) { return smoothstep(a, b, v); }
vec3 light(vec3 p, vec3 by) { return 1.0 - (1.0 - p) * (1.0 - clamp(by, 0.0, 1.0)); }
vec3 shade(vec3 c, float by) { return by < 0.0 ? c * (1.0 + by) : c + (1.0 - c) * by; }
float bounce(float v) { v = mod(v, 2.0); return v > 1.0 ? 2.0 - v : v; }

float hash(float x, float y, int s) {
    uvec3 v = uvec3(uint(int(floor(x)) + 70001), uint(int(floor(y)) + 90001), uint(s));
    v = v * 1664525u + 1013904223u;
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    v ^= v >> 16u;
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    return float(v.x >> 8u) / 16777216.0;
}

float grain(vec2 p, float wide, int s) {
    float cell = max(wide * scale, 1.0);
    return hash(p.x / cell, p.y / cell, s) - 0.5;
}

vec3 toned(vec3 c) {
    // A grid of 32 values each way, whose blue goes from square to square.
    c = clamp(c, 0.0, 1.0) * 31.0;
    float low = min(floor(c.b), 30.0);
    vec2 in_square = (c.rg + 0.5) / vec2(1024.0, 32.0);
    vec3 a = texture(near, in_square + vec2(low / 32.0, 0.0)).rgb;
    vec3 b = texture(near, in_square + vec2((low + 1.0) / 32.0, 0.0)).rgb;
    return mix(a, b, c.b - low);
}

void main() {
    vec2 p = at * size;
    vec2 middle = size * 0.5;
    vec3 c = texture(src, at).rgb;
    vec3 o = c;
    if (kind == 0) {
        o = c * k[0];
    } else if (kind == 1) {
        o = toned(c);
    } else if (kind == 2) {
        // Smaller, and only the bright parts if there is a level.
        vec3 sum = vec3(0.0);
        for (int i = 0; i < 16; i++) {
            vec2 d = (vec2(float(i % 4), float(i / 4)) - 1.5) * k[0] / 4.0;
            sum += read2(at, d);
        }
        o = sum / 16.0;
        if (k[1] > -0.5) o *= smooth2(k[1] - 0.15, k[1] + 0.2, luma(o));
    } else if (kind == 3) {
        // Half of a bell, in one direction.
        vec3 sum = vec3(0.0);
        float all = 0.0;
        for (int i = -16; i <= 16; i++) {
            float w = exp(-0.5 * float(i * i) / (k[2] * k[2]));
            sum += texture(src, at + vec2(k[0], k[1]) * float(i)).rgb * w;
            all += w;
        }
        o = sum / all;
    } else if (kind == 4) {
        o = texture(near, at).rgb;
    } else if (kind == 5) {
        o = light(c, vec3(k[0], k[1], k[2]) * luma(texture(near, at).rgb));
    } else if (kind == 6) {
        o = light(c, texture(near, at).rgb * k[0]);
    } else if (kind == 7) {
        o = mix(c, light(texture(near, at).rgb, c * 0.35), k[0]);
    } else if (kind == 8) {
        vec2 d = p - middle;
        float away = mix(length(d / size * 2.0), length(d) / max(size.x, size.y) * 2.0, k[3]);
        float from = 0.25 + k[1];
        o = shade(c, -k[0] * smooth2(from - k[2] * 0.6, from + k[2] * 0.9 + 0.01, away));
    } else if (kind == 9) {
        float n = grain(p, k[1], seed) * 0.7 + grain(p, k[1] * 1.9, seed ^ 5) * 0.5;
        o = c + n * k[0] * mix(1.0, (1.0 - luma(c)) * 1.3 + 0.15, k[2]);
    } else if (kind == 10) {
        float n = grain(p, k[1], seed);
        vec3 own = vec3(grain(p, k[1], seed ^ 256), grain(p, k[1], seed ^ 512), grain(p, k[1], seed ^ 768));
        o = c + mix(vec3(n), own, k[2]) * k[0] * 1.4;
    } else if (kind == 11) {
        vec2 d = mix(vec2(k[1], k[2]), (at - 0.5) * 2.4, k[3]) * k[0];
        o = vec3(read(p - d).r, c.g, read(p + d).b);
    } else if (kind == 12) {
        vec3 sum = vec3(0.0);
        for (int i = 0; i < 16; i++) {
            vec2 d = vec2(float(i % 4), float(i / 4)) / 4.0 - 0.375 + 0.5;
            sum += read((floor(p / k[0]) + d) * k[0]);
        }
        o = sum / 16.0;
    } else if (kind == 13) {
        float tall = k[1] * (0.4 + 1.2 * hash(p.y / k[1] / 3.0, 1.0, seed));
        float row = floor(p.y / tall);
        float block = floor(p.x / (k[1] * 5.0) + hash(row, 2.0, seed) * 3.0);
        float cut = hash(row, 3.0, seed) > 0.6 ? block : 0.0;
        if (hash(row, cut + 9.0, seed) <= k[0] * 0.8) {
            float dx = (hash(row, cut + 40.0, seed) - 0.5) * 2.0 * k[2];
            float apart = k[3] * k[1] * 0.25 * hash(row, 5.0, seed);
            o = vec3(read(p + vec2(dx - apart, 0.0)).r, read(p + vec2(dx, 0.0)).g,
                     read(p + vec2(dx + apart, 0.0)).b);
        }
    } else if (kind == 14) {
        float d = sin(dot(p, vec2(k[2], k[3])) / k[1] * TAU + k[4]) * k[0];
        o = read(p + vec2(-k[3], k[2]) * d);
    } else if (kind == 15) {
        vec2 v = p - vec2(k[2], k[3]);
        float r = max(length(v), 0.001);
        o = read(p + v / r * sin(r / k[1] * TAU - k[4]) * k[0] * max(1.0 - r / (size.x + size.y), 0.0));
    } else if (kind == 16) {
        vec2 m = vec2(k[2], k[3]);
        vec2 v = p - m;
        float t = max(1.0 - length(v) / k[1], 0.0);
        float a = k[0] * t * t;
        o = read(m + vec2(v.x * cos(a) - v.y * sin(a), v.x * sin(a) + v.y * cos(a)));
    } else if (kind == 17) {
        vec2 m = vec2(k[2], k[3]);
        float r = length(p - m) / k[1];
        if (r < 1.0) o = read(m + (p - m) * (1.0 - k[0] * 0.8 * (1.0 - r * r) * (1.0 - r * r)));
    } else if (kind == 18) {
        vec2 v = p - middle;
        float a = bounce(atan(v.y, v.x) / k[0]) * k[0] + k[1];
        vec2 q = (vec2(k[3], k[4]) + vec2(cos(a), sin(a)) * length(v) / k[2]) / size;
        o = texture(src, vec2(bounce(q.x), bounce(q.y))).rgb;
    } else if (kind == 19) {
        float across = (at.y - 0.5) * k[2] - (at.x - 0.5) * k[3];
        float d = (hash((across + 1.0) * k[0], 6.0, seed) - 0.5) * 2.0 * k[1];
        o = read(p + vec2(k[2], k[3]) * d);
    } else if (kind == 20) {
        vec3 sum = vec3(0.0);
        for (int i = 0; i < 4; i++) {
            vec2 q = (p + (vec2(float(i % 2), float(i / 2)) - 0.5) * 0.5) / size * k[0];
            sum += texture(src, k[1] > 0.5 ? vec2(bounce(q.x), bounce(q.y)) : fract(q)).rgb;
        }
        o = sum / 4.0;
    } else if (kind == 21) {
        vec2 u = at * 2.0 - 1.0;
        vec2 q = u * (1.0 + u.yx * u.yx * k[0]);
        float edge = max(abs(q.x), abs(q.y));
        o = texture(src, q * 0.5 + 0.5).rgb * (1.0 - smooth2(0.985, 1.0, edge));
    } else if (kind == 22) {
        float dark = 1.0 - (cos(p.y / k[2] * TAU) * 0.5 + 0.5) * k[0] * 0.75;
        int third = int(p.x / k[2] * 3.0) % 3;
        vec3 own = vec3(1.0 - k[1] * 0.6);
        if (third == 0) own.r = 1.0 + k[1] * 0.35;
        if (third == 1) own.g = 1.0 + k[1] * 0.35;
        if (third == 2) own.b = 1.0 + k[1] * 0.35;
        o = light(min(c * dark * own, 1.0), texture(near, at).rgb * k[3] * 0.7);
    }
    colour = vec4(clamp(mix(c, o, part), 0.0, 1.0), 1.0);
}";

/// Whether an effect only depends on the colour of each pixel.
fn is_tone(f: F) -> bool {
    use nigredo::effect::Family;
    f.spec().family == Family::Color || matches!(f, F::Sepia | F::Faded | F::Cross | F::Cyanotype)
}

/// Whether the graphics card knows this effect.
pub fn knows(f: F) -> bool {
    let others = [
        F::Grain,
        F::Vignette,
        F::Halation,
        F::Bloom,
        F::Tube,
        F::Noise,
        F::Blur,
        F::Soft,
        F::Split,
        F::Pixelate,
        F::Glitch,
        F::Wave,
        F::Ripple,
        F::Twirl,
        F::Bulge,
        F::Kaleidoscope,
        F::Slices,
        F::Tiles,
    ];
    is_tone(f) || others.contains(&f)
}

/// What these effects make of a grid of colours: 32 squares side by side, one for
/// each blue, with red across and green down.
fn grid(effects: &[Effect], lens: &Lens) -> Option<Pixmap> {
    let mut p = Pixmap::new(1024, 32)?;
    let shade = |v: usize| (v * 255 / 31) as u8;
    for (i, q) in p.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % 1024, i / 1024);
        *q = [shade(x % 32), shade(y), shade(x / 32), 255];
    }
    apply(&mut p, effects, lens);
    Some(p)
}

impl Gpu {
    /// `name` gives the numbers under which the interface shows the pictures.
    pub fn new(
        gl: &Arc<glow::Context>,
        mut name: impl FnMut(glow::Texture) -> TextureId,
    ) -> Result<Self, String> {
        let version = eframe::egui_glow::ShaderVersion::get(gl);
        if !version.is_new_shader_interface() {
            return Err("This graphics card is too old for the live view.".into());
        }
        let head = version.version_declaration();
        // SAFETY: eframe makes this context the current one on this thread before it
        // calls the program, and all the values come from it.
        unsafe {
            let lay = program(gl, head, LAY)?;
            let effect = program(gl, head, EFFECT)?;
            let corners = gl.create_vertex_array()?;
            let target = || target(gl, [16, 16]);
            let (sheets, out, ghost) = ([target()?, target()?], target()?, target()?);
            let table = texture(gl)?;
            for t in [out, ghost] {
                // They are mostly shown smaller than they are.
                gl.bind_texture(glow::TEXTURE_2D, Some(t.texture));
                let how = glow::LINEAR_MIPMAP_LINEAR.cast_signed();
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, how);
                gl.generate_mipmap(glow::TEXTURE_2D);
            }
            let (out_id, ghost_id) = (name(out.texture), name(ghost.texture));
            Ok(Self {
                gl: gl.clone(),
                lay,
                effect,
                places: HashMap::new(),
                corners,
                pictures: HashMap::new(),
                masks: HashMap::new(),
                sheets,
                small: Vec::new(),
                out,
                ghost,
                out_id,
                ghost_id,
                table,
                toned: None,
            })
        }
    }

    /// Everything is drawn at this size from now on.
    /// Returns whether it was another one, which empties the pictures.
    pub fn resize(&mut self, size: [u32; 2]) -> bool {
        if self.out.size == size {
            return false;
        }
        self.keep(|_| false);
        let gl = &self.gl;
        // SAFETY: as in `new`.
        unsafe {
            let others = [&mut self.out, &mut self.ghost];
            for t in self.sheets.iter_mut().chain(others) {
                room(gl, t.texture, size);
                t.size = size;
            }
            for t in self.small.drain(..).flatten() {
                gl.delete_framebuffer(t.buffer);
                gl.delete_texture(t.texture);
            }
        }
        true
    }

    /// Drops the pictures that are of no more use.
    pub fn keep(&mut self, wanted: impl Fn(&Ink) -> bool) {
        // SAFETY: as in `new`.
        unsafe {
            for (_, p) in self.pictures.extract_if(|ink, _| !wanted(ink)) {
                self.gl.delete_texture(p.texture);
            }
            for (_, t) in self.masks.extract_if(|ink, _| !wanted(ink)) {
                self.gl.delete_texture(t);
            }
        }
    }

    pub fn has(&self, ink: Ink) -> bool {
        self.pictures.contains_key(&ink)
    }

    /// Takes a new picture, of which only one part has ink.
    pub fn take(&mut self, ink: Ink, area: [u32; 4], pixels: &[u8]) -> Result<(), String> {
        let [x, y, w, h] = area;
        let [wide, high] = self.out.size;
        // One that was asked for before the size changed.
        if x + w > wide || y + h > high || pixels.len() != (w * h * 4) as usize {
            return Ok(());
        }
        let gl = &self.gl;
        // SAFETY: as in `new`. The length of `pixels` was just checked.
        unsafe {
            let known = self.pictures.get(&ink).map(|p| p.texture);
            let texture = match known {
                Some(texture) => texture,
                None => {
                    let texture = texture(gl)?;
                    room(gl, texture, self.out.size);
                    texture
                }
            };
            if w > 0 && h > 0 {
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    x as i32,
                    y as i32,
                    w as i32,
                    h as i32,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    PixelUnpackData::Slice(Some(pixels)),
                );
            }
            self.pictures.insert(ink, Picture { texture, area });
        }
        Ok(())
    }

    /// Draws the sheet. `ghost` is what the hand makes on a pad that is off, which
    /// only the one who plays sees. Returns the picture of each.
    pub fn show(
        &mut self,
        paper: Colour,
        plates: &[Plate],
        ghost: Option<Pad>,
        effects: &[Effect],
        lens: &Lens,
        brightness: f32,
    ) -> Result<(TextureId, TextureId), String> {
        let gl = self.gl.clone();
        // SAFETY: as in `new`.
        unsafe {
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::STENCIL_TEST);
            gl.color_mask(true, true, true, true);
            gl.bind_vertex_array(Some(self.corners));
            let [r, g, b] = paper.map(|v| f32::from(v) / 255.0);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.sheets[0].buffer));
            gl.clear_color(r, g, b, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        for plate in plates {
            let mask = match plate.pose.mask {
                Some(mask) => Some(self.cut(plate.ink, &mask)?),
                None => None,
            };
            if plate.blend == Blend::Normal {
                // Right on the sheet: the card does this by itself.
                self.lay(self.sheets[0], self.sheets[0], plate, mask);
            } else {
                self.lay(self.sheets[0], self.sheets[1], plate, mask);
                self.sheets.swap(0, 1);
            }
        }
        // One that a knob has not brought in yet costs nothing.
        let mixed = |e: &Effect| e.value(e.filter.spec().knobs.len()) > 0.0;
        let does = |e: &&Effect| !e.off && knows(e.filter) && mixed(e);
        let mut wanted = effects.iter().filter(does).peekable();
        while let Some(e) = wanted.next() {
            if !is_tone(e.filter) {
                self.do_effect(e, lens)?;
                continue;
            }
            // Those that follow each other take one step together.
            let mut tones = vec![e.clone()];
            while let Some(e) = wanted.next_if(|e| is_tone(e.filter)) {
                tones.push(e.clone());
            }
            self.tone(tones, lens);
        }
        self.step(self.out, 0, &[brightness], 1.0, lens, None);
        if let Some(pad) = ghost {
            let pose = Pose::resting(1.0);
            let plate = Plate { ink: Ink::Sketch(pad), pose, blend: Blend::Normal };
            self.lay(self.out, self.ghost, &plate, None);
        }
        // SAFETY: as in `new`. The interface sets again all that it needs, except
        // these.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.active_texture(glow::TEXTURE0);
            for t in [Some(self.out), ghost.map(|_| self.ghost)].into_iter().flatten() {
                gl.bind_texture(glow::TEXTURE_2D, Some(t.texture));
                gl.generate_mipmap(glow::TEXTURE_2D);
            }
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
        Ok((self.out_id, if ghost.is_some() { self.ghost_id } else { self.out_id }))
    }

    /// The mask of a transition, made small: its edge is soft.
    fn cut(&mut self, ink: Ink, mask: &Mask) -> Result<glow::Texture, String> {
        let size = self.out.size.map(|v| v.div_ceil(2));
        let (w, h) = (size[0] as usize, size[1] as usize);
        let mut rows = vec![255; w * h * 4];
        mask.apply(&mut rows, 0, (w, h));
        let gl = &self.gl;
        // SAFETY: as in `new`. There are as many bytes as the size asks for.
        unsafe {
            let texture = match self.masks.get(&ink) {
                Some(t) => *t,
                None => texture(gl)?,
            };
            self.masks.insert(ink, texture);
            fill(gl, texture, size, &rows);
            Ok(texture)
        }
    }

    fn lay(&mut self, from: Target, to: Target, plate: &Plate, mask: Option<glow::Texture>) {
        let Some(picture) = self.pictures.get(&plate.ink) else {
            // Nothing to lay: the sheet goes on as it is.
            if from.buffer != to.buffer {
                self.copy(from, to);
            }
            return;
        };
        let [x, y, w, h] = picture.area.map(|v| v as f32);
        let ink = picture.texture;
        let size = from.size.map(|v| v as f32);
        let blend = Blend::ALL.iter().position(|b| *b == plate.blend).unwrap_or(0);
        let gl = self.gl.clone();
        let program = self.lay;
        // A picture cannot be read while it is drawn on.
        let direct = from.buffer == to.buffer;
        // SAFETY: as in `new`.
        unsafe {
            gl.use_program(Some(program));
            bind(&gl, 0, if direct { ink } else { from.texture });
            gl.uniform_1_i32(self.place(program, "direct").as_ref(), i32::from(direct));
            bind(&gl, 1, ink);
            bind(&gl, 2, mask.unwrap_or(ink));
            gl.uniform_1_i32(self.place(program, "under").as_ref(), 0);
            gl.uniform_1_i32(self.place(program, "ink").as_ref(), 1);
            gl.uniform_1_i32(self.place(program, "mask").as_ref(), 2);
            gl.uniform_1_i32(self.place(program, "masked").as_ref(), i32::from(mask.is_some()));
            gl.uniform_1_i32(self.place(program, "blend").as_ref(), blend as i32);
            gl.uniform_2_f32(self.place(program, "size").as_ref(), size[0], size[1]);
            gl.uniform_4_f32(self.place(program, "area").as_ref(), x, y, x + w, y + h);
            let (dx, dy) = plate.pose.shift;
            gl.uniform_2_f32(self.place(program, "shift").as_ref(), dx, dy);
            let (sin, cos) = plate.pose.turn.to_radians().sin_cos();
            gl.uniform_2_f32(self.place(program, "turn").as_ref(), cos, sin);
            gl.uniform_1_f32(self.place(program, "zoom").as_ref(), plate.pose.size);
            gl.uniform_1_f32(self.place(program, "opacity").as_ref(), plate.pose.opacity);
            if direct {
                gl.enable(glow::BLEND);
                gl.blend_equation(glow::FUNC_ADD);
                gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            }
            paint(&gl, to);
            gl.disable(glow::BLEND);
        }
    }

    fn copy(&mut self, from: Target, to: Target) {
        self.run(from, to, 0, &[1.0], 1.0, (1.0, 0), None);
    }

    /// Does one step of an effect on the sheet, and draws it on `to`.
    fn step(
        &mut self,
        to: Target,
        kind: i32,
        k: &[f32],
        part: f32,
        lens: &Lens,
        near: Option<glow::Texture>,
    ) {
        self.run(self.sheets[0], to, kind, k, part, (lens.scale, 0), near);
    }

    #[expect(clippy::too_many_arguments, reason = "what the program of an effect reads")]
    fn run(
        &mut self,
        from: Target,
        to: Target,
        kind: i32,
        k: &[f32],
        part: f32,
        (scale, seed): (f32, i32),
        near: Option<glow::Texture>,
    ) {
        let mut all = [0.0; 8];
        all[..k.len()].copy_from_slice(k);
        let gl = self.gl.clone();
        let program = self.effect;
        // SAFETY: as in `new`.
        unsafe {
            gl.use_program(Some(program));
            bind(&gl, 0, from.texture);
            bind(&gl, 1, near.unwrap_or(from.texture));
            gl.uniform_1_i32(self.place(program, "src").as_ref(), 0);
            gl.uniform_1_i32(self.place(program, "near").as_ref(), 1);
            let size = to.size.map(|v| v as f32);
            gl.uniform_2_f32(self.place(program, "size").as_ref(), size[0], size[1]);
            let old = from.size.map(|v| v as f32);
            gl.uniform_2_f32(self.place(program, "from").as_ref(), old[0], old[1]);
            gl.uniform_1_i32(self.place(program, "kind").as_ref(), kind);
            gl.uniform_1_f32_slice(self.place(program, "k").as_ref(), &all);
            gl.uniform_1_f32(self.place(program, "part").as_ref(), part);
            gl.uniform_1_f32(self.place(program, "scale").as_ref(), scale);
            gl.uniform_1_i32(self.place(program, "seed").as_ref(), seed);
            paint(&gl, to);
        }
    }

    /// Effects that only change colours, all together.
    fn tone(&mut self, effects: Vec<Effect>, lens: &Lens) {
        // One of them may change with time.
        let now = if effects.iter().any(Effect::lives) { lens.clock.now } else { 0.0 };
        if !self.toned.as_ref().is_some_and(|(e, at)| *e == effects && *at == now) {
            if let Some(grid) = grid(&effects, lens) {
                // SAFETY: as in `new`. A pixmap has the bytes that its size asks for.
                unsafe { fill(&self.gl, self.table, [1024, 32], grid.data()) };
            }
            self.toned = Some((effects, now));
        }
        self.step(self.sheets[1], 1, &[], 1.0, lens, Some(self.table));
        self.sheets.swap(0, 1);
    }

    /// The sheet out of focus, or only its bright parts, in a smaller picture.
    fn blurred(&mut self, radius: f32, level: Option<f32>) -> Result<glow::Texture, String> {
        let by = (radius / 5.0).ceil().clamp(1.0, 16.0);
        let size = self.out.size.map(|v| (v as f32 / by).ceil() as u32);
        let known = self.small.iter().find(|t| t[0].size == size).copied();
        let [a, b] = match known {
            Some(pair) => pair,
            None => {
                // SAFETY: as in `new`.
                let pair = unsafe { [target(&self.gl, size)?, target(&self.gl, size)?] };
                self.small.push(pair);
                pair
            }
        };
        let [w, h] = size.map(|v| v as f32);
        self.run(self.sheets[0], a, 2, &[by, level.unwrap_or(-1.0)], 1.0, (1.0, 0), None);
        let bell = (radius * 0.9 / by).max(0.3);
        // The bell goes on for more pixels than are read when it is wide.
        let far = (bell * 2.6 / 16.0).max(1.0);
        self.run(a, b, 3, &[far / w, 0.0, bell / far], 1.0, (1.0, 0), None);
        self.run(b, a, 3, &[0.0, far / h, bell / far], 1.0, (1.0, 0), None);
        Ok(a.texture)
    }

    fn do_effect(&mut self, e: &Effect, lens: &Lens) -> Result<(), String> {
        let (s, [w, h]) = (lens.scale, self.out.size.map(|v| v as f32));
        let long = w.max(h);
        let p = |i: usize| e.value(i) / 100.0;
        let px = |i: usize| e.value(i) * s;
        let part = p(e.filter.spec().knobs.len());
        let turn = |i: usize| {
            let (sin, cos) = e.value(i).to_radians().sin_cos();
            (cos, sin)
        };
        let turns = |i: usize| lens.clock.turns(e.value(i)) * TAU;
        let tick = |i: usize| ((lens.clock.now * e.value(i)) as i32) << 10;
        let mut seed = (lens.seed as i32 ^ (e.id as i32) << 20) & 0x3fff_ffff;
        let mut near = None;
        let (kind, k): (i32, Vec<f32>) = match e.filter {
            F::Blur => {
                near = Some(self.blurred(px(0), None)?);
                (4, vec![])
            }
            F::Halation => {
                near = Some(self.blurred(px(1), Some(p(2)))?);
                // The red of the film, from its hue.
                let red = hue(e.value(3)).map(|v| v * p(0) * 1.5);
                (5, red.to_vec())
            }
            F::Bloom => {
                near = Some(self.blurred(px(1), Some(p(2)))?);
                (6, vec![p(0) * 1.4])
            }
            F::Soft => {
                near = Some(self.blurred(px(1), None)?);
                (7, vec![p(0)])
            }
            F::Vignette => (8, vec![p(0), p(1), p(2), p(3)]),
            F::Grain => {
                seed ^= tick(3);
                (9, vec![p(0) * 0.7, e.value(1), p(2)])
            }
            F::Noise => {
                seed ^= tick(3);
                (10, vec![p(0), e.value(1), p(2)])
            }
            F::Split => {
                let (cos, sin) = turn(1);
                (11, vec![px(0), cos, sin, p(2)])
            }
            F::Pixelate => (12, vec![px(0).max(2.0)]),
            F::Glitch => {
                seed ^= tick(4);
                (13, vec![p(0), px(1), px(2), p(3)])
            }
            F::Wave => {
                let (cos, sin) = turn(2);
                (14, vec![px(0), px(1), cos, sin, turns(3)])
            }
            F::Ripple => (15, vec![px(0), px(1), w * p(2), h * p(3), turns(4)]),
            F::Twirl => {
                let far = (p(1) * long * 0.75).max(1.0);
                (16, vec![e.value(0).to_radians(), far, w * p(2), h * p(3)])
            }
            F::Bulge => (17, vec![p(0), (p(1) * long * 0.75).max(1.0), w * p(2), h * p(3)]),
            F::Kaleidoscope => {
                let (each, turn) = (TAU / 2.0 / e.value(0), e.value(1).to_radians());
                (18, vec![each, turn, e.value(2), w * p(3), h * p(4)])
            }
            F::Slices => {
                seed ^= tick(3);
                let (cos, sin) = turn(2);
                (19, vec![e.value(0), px(1), cos, sin])
            }
            F::Tiles => (20, vec![e.value(0), e.value(1)]),
            F::Tube => {
                self.step(self.sheets[1], 21, &[p(2) * 0.16], part, lens, None);
                self.sheets.swap(0, 1);
                let size = px(4).max(2.0);
                near = Some(self.blurred(size * 2.5, None)?);
                (22, vec![p(0), p(1), size, p(3)])
            }
            _ => return Ok(()),
        };
        self.run(self.sheets[0], self.sheets[1], kind, &k, part, (s, seed), near);
        self.sheets.swap(0, 1);
        Ok(())
    }

    fn place(
        &mut self,
        program: glow::Program,
        name: &'static str,
    ) -> Option<glow::UniformLocation> {
        let gl = &self.gl;
        // SAFETY: as in `new`.
        let find = || unsafe { gl.get_uniform_location(program, name) };
        *self.places.entry((program, name)).or_insert_with(find)
    }
}

/// A pure colour, from its hue in degrees.
fn hue(degrees: f32) -> [f32; 3] {
    [0.0, 8.0, 4.0].map(|n| {
        let k = (n + degrees.rem_euclid(360.0) / 30.0) % 12.0;
        0.5 - 0.5 * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}

/// All of these need the context to be the current one, as it is while eframe calls
/// the program.
unsafe fn program(gl: &glow::Context, head: &str, text: &str) -> Result<glow::Program, String> {
    unsafe {
        let program = gl.create_program()?;
        let fine = "precision highp float;\nprecision highp int;\nprecision highp sampler2D;\n";
        let mut parts = Vec::new();
        for (kind, text) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, text)] {
            let shader = gl.create_shader(kind)?;
            // Only the small version of OpenGL has precisions.
            let fine = if head.contains(" es") { fine } else { "" };
            gl.shader_source(shader, &format!("{head}\n{fine}{text}"));
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                return Err(format!("live view: {}", gl.get_shader_info_log(shader)));
            }
            gl.attach_shader(program, shader);
            parts.push(shader);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(format!("live view: {}", gl.get_program_info_log(program)));
        }
        for shader in parts {
            gl.detach_shader(program, shader);
            gl.delete_shader(shader);
        }
        Ok(program)
    }
}

unsafe fn texture(gl: &glow::Context) -> Result<glow::Texture, String> {
    unsafe {
        let texture = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        for (what, how) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, what, how.cast_signed());
        }
        Ok(texture)
    }
}

/// Makes room for a picture of this size.
unsafe fn room(gl: &glow::Context, texture: glow::Texture, size: [u32; 2]) {
    unsafe { image(gl, texture, size, None) }
}

unsafe fn fill(gl: &glow::Context, texture: glow::Texture, size: [u32; 2], data: &[u8]) {
    unsafe { image(gl, texture, size, Some(data)) }
}

unsafe fn image(gl: &glow::Context, texture: glow::Texture, [w, h]: [u32; 2], data: Option<&[u8]>) {
    unsafe {
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8.cast_signed(),
            w as i32,
            h as i32,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            PixelUnpackData::Slice(data),
        );
    }
}

unsafe fn target(gl: &glow::Context, size: [u32; 2]) -> Result<Target, String> {
    unsafe {
        let texture = texture(gl)?;
        room(gl, texture, size);
        let buffer = gl.create_framebuffer()?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(buffer));
        gl.framebuffer_texture_2d(
            glow::FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::TEXTURE_2D,
            Some(texture),
            0,
        );
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        Ok(Target { texture, buffer, size })
    }
}

unsafe fn bind(gl: &glow::Context, unit: u32, texture: glow::Texture) {
    unsafe {
        gl.active_texture(glow::TEXTURE0 + unit);
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
    }
}

unsafe fn paint(gl: &glow::Context, to: Target) {
    unsafe {
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(to.buffer));
        gl.viewport(0, 0, to.size[0] as i32, to.size[1] as i32);
        gl.draw_arrays(glow::TRIANGLES, 0, 3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nigredo::Clock;
    use nigredo::geometry::pt;

    /// The table that the card reads is only right for effects that do not look at
    /// where a pixel is.
    #[test]
    fn tones_do_not_depend_on_the_place() {
        let clock = Clock { now: 0.3, length: 4.0 };
        let lens =
            Lens { scale: 1.0, origin: pt(0.0, 0.0), paper: [250; 3], whole: true, seed: 3, clock };
        let mut one = Pixmap::new(64, 16).unwrap();
        for (i, q) in one.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *q = [(i * 37 % 256) as u8, (i * 91 % 256) as u8, (i * 13 % 256) as u8, 255];
        }
        let mut two = one.clone();
        two.data_mut().as_chunks_mut::<4>().0.reverse();
        for f in F::ALL.iter().filter(|f| is_tone(**f)) {
            let (mut a, mut b) = (one.clone(), two.clone());
            apply(&mut a, &[Effect::new(*f)], &lens);
            apply(&mut b, &[Effect::new(*f)], &lens);
            b.data_mut().as_chunks_mut::<4>().0.reverse();
            assert_eq!(a.data(), b.data(), "{f:?}");
        }
    }
    /// The guide tells how many there are.
    #[test]
    fn the_card_knows_most_effects_of_the_sheet() {
        assert_eq!(F::ALL.iter().filter(|f| knows(**f)).count(), 39);
        assert!(!F::ALL.iter().any(|f| knows(*f) && f.needs_layer()));
    }
}
