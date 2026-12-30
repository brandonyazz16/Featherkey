//! Drawing. Everything on screen is one kind of thing, a rectangle with a shape or a letter in it, sent to the
//! graphics card in a single batch.
use crate::perf::Watch;
use crate::skin::Image;
use std::{collections::HashMap, sync::Arc};
use wgpu::util::DeviceExt;
use winit::window::Window;

pub type Rgba = [f32; 4];

pub const fn grey(v: u8) -> Rgba {
    let x = v as f32 / 255.;
    [x, x, x, 1.]
}

pub const fn alpha(c: Rgba, a: f32) -> Rgba {
    [c[0], c[1], c[2], c[3] * a]
}

pub const WHITE: Rgba = [1., 1., 1., 1.];
pub const BLACK: Rgba = [0., 0., 0., 1.];

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Quad {
    rect: [f32; 4],
    texture_area: [f32; 4],
    color: Rgba,
    shape: [f32; 4],
    turn: [f32; 4],
} // turn: the point to turn around, sine, cosine. shape: kind, corner radius, outline width, softness
#[derive(Clone, Copy, PartialEq)]
struct Clip {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

#[derive(Clone, Copy)]
struct Cut {
    from: u32,
    clip: Clip,
    tex: u32,
}

/// How to put a picture down. `uv` is the part of it to show, `up` turns it upside down, `light` adds it on top like
/// a glow.
#[derive(Clone, Copy)]
pub struct Put {
    pub texture_area: [f32; 4],
    pub color: Rgba,
    pub light: bool,
    pub tile: bool,
    pub joins: bool,
}

const SHADER: &str = r#"
struct Screen {
    size: vec2f,
    pad: vec2f,
    veil: vec4f
};
@group(0) @binding(0) var<uniform> screen: Screen;
@group(0) @binding(1) var glyphs: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var tile: sampler;
@group(1) @binding(0) var pic: texture_2d<f32>;
struct Out {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
    @location(2) local: vec2f,
    @location(3) @interpolate(flat) half: vec2f,
    @location(4) @interpolate(flat) shape: vec4f
};
// shape.x: 0 shape, 1 letter, 3 picture, 4 repeating picture, 5 picture that must meet its neighbor without a gap. Plus 8 under the veil, plus 16 to add light.
@vertex fn vs(@builtin(vertex_index) i: u32, @location(0) rect: vec4f, @location(1) uv: vec4f, @location(2) color: vec4f, @location(3) shape: vec4f, @location(4) turn: vec4f) -> Out {
    let c = vec2f(f32(i & 1u), f32(i >> 1u));
    var o: Out;
    let kind = u32(shape.x) & 7u;
    let grow = select(1.0, 0.0, kind == 1u || kind >= 4u);
    let p = rect.xy - grow + c * (rect.zw + 2.0 * grow);
    let d = p - turn.xy;
    let q = turn.xy + vec2f(d.x * turn.w - d.y * turn.z, d.x * turn.z + d.y * turn.w);
    o.pos = vec4f(q.x / screen.size.x * 2.0 - 1.0, 1.0 - q.y / screen.size.y * 2.0, 0.0, 1.0);
    o.uv = mix(uv.xy, uv.zw, (p - rect.xy) / max(rect.zw, vec2f(0.001)));
    o.color = color;
    o.half = rect.zw * 0.5;
    o.local = p - rect.xy - o.half;
    o.shape = shape;
    return o;
}
fn ramp(v: f32, a: f32, b: f32) -> f32 {
    return clamp((v - a) / (b - a), 0.0, 1.0);
}
// How much of a note shows at a height, 0 at the top and 1 at the line. This is what Hidden, Fade in and Flashlight are.
fn seen(y: f32) -> f32 {
    let v = (y - screen.veil.x) / (screen.veil.y - screen.veil.x);
    let m = u32(screen.veil.z);
    let h = screen.veil.w;
    var o = 1.0;
    if ((m & 1u) != 0u) {
        o *= 1.0 - ramp(v, 0.5, 0.74);
    }
    if ((m & 2u) != 0u) {
        o *= ramp(v, 0.34, 0.54);
    }
    if ((m & 4u) != 0u) {
        o *= ramp(v, 0.64 - h, 0.7 - h) * (1.0 - ramp(v, 0.7 + h, 0.76 + h));
    }
    return o;
}
@fragment fn fs(i: Out) -> @location(0) vec4f {
    let f = u32(i.shape.x);
    let kind = f & 7u;
    let dx = dpdx(i.uv) * 0.7;
    let dy = dpdy(i.uv) * 0.7;
    var c = vec4f(i.color.rgb * i.color.a, i.color.a);
    if (kind == 1u) {
        c *= textureSampleLevel(glyphs, samp, i.uv, 0.0).r;
    } else if (kind >= 3u) {
        let d = max(abs(i.local.x) - i.half.x, abs(i.local.y) - i.half.y);
        var t: vec4f;
        if (kind != 4u) {
            t = textureSampleGrad(pic, samp, i.uv, dx, dy);
        } else {
            t = textureSampleGrad(pic, tile, i.uv, dx, dy);
        }
        c = t * vec4f(i.color.rgb, 1.0) * i.color.a * select(1.0, clamp(0.5 - d, 0.0, 1.0), kind == 3u);
    } else {
        let r = min(i.shape.y, min(i.half.x, i.half.y));
        let q = abs(i.local) - i.half + r;
        let d = length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
        let soft = max(i.shape.w, 1.0);
        var a = clamp(0.5 - d / soft, 0.0, 1.0);
        if (i.shape.z > 0.0) {
            a = min(a, clamp(0.5 + (d + i.shape.z) / soft, 0.0, 1.0));
        }
        c *= a;
    }
    if ((f & 8u) != 0u) {
        c *= seen(i.pos.y);
    }
    if ((f & 16u) != 0u) {
        c.a = 0.0;
    }
    return c;
}
"#;

#[derive(Clone, Copy)]
struct Glyph {
    uv: [f32; 4],
    w: f32,
    h: f32,
    dx: f32,
    dy: f32,
    advance: f32,
}

const ATLAS: usize = 2048;
/// A plain, fast way to look letters up. Nothing here comes from strangers, so it needs no protection.
#[derive(Default)]
struct Quick(u64);

impl std::hash::Hasher for Quick {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, b: &[u8]) {
        for x in b {
            self.write_u32(*x as u32)
        }
    }

    fn write_u32(&mut self, v: u32) {
        self.0 = (self.0.rotate_left(5) ^ v as u64).wrapping_mul(0x517cc1b727220a95)
    }

    fn write_u16(&mut self, v: u16) {
        self.write_u32(v as u32)
    }

    fn write_u8(&mut self, v: u8) {
        self.write_u32(v as u32)
    }
}

/// Letters are drawn once per size and kept. Fonts from Windows fill in what the main font lacks, such as Japanese.
struct Letters {
    fonts: [fontdue::Font; 2],
    extra: Vec<fontdue::Font>,
    paths: Vec<(String, u32)>,
    map: HashMap<(char, u16, bool), Glyph, std::hash::BuildHasherDefault<Quick>>,
    pix: Vec<u8>,
    pen: (usize, usize, usize),
    dirty: Option<(usize, usize)>,
    full: bool,
}

impl Letters {
    fn new() -> Self {
        let f = |b: &[u8]| {
            fontdue::Font::from_bytes(
                b,
                fontdue::FontSettings {
                    scale: 48.,
                    ..Default::default()
                },
            )
            .unwrap()
        };
        let root = std::env::var("WINDIR").unwrap_or("C:\\Windows".into());
        let mut paths: Vec<(String, u32)> = [
            ("YuGothB.ttc", 0),
            ("meiryo.ttc", 0),
            ("msgothic.ttc", 0),
            ("malgun.ttf", 0),
            ("msyh.ttc", 0),
            ("segoeui.ttf", 0),
            ("seguisym.ttf", 0),
        ]
        .iter()
        .map(|(n, i)| (format!("{root}\\Fonts\\{n}"), *i))
        .collect();
        if !cfg!(windows) {
            paths = [
                "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            ]
            .iter()
            .map(|x| (x.to_string(), 0))
            .collect()
        }
        Letters {
            fonts: [
                f(include_bytes!("../assets/familjen-500.ttf")),
                f(include_bytes!("../assets/familjen-700.ttf")),
            ],
            extra: vec![],
            paths,
            map: HashMap::default(),
            pix: vec![0; ATLAS * ATLAS],
            pen: (1, 1, 0),
            dirty: None,
            full: false,
        }
    }

    fn get(&mut self, c: char, px: u16, bold: bool) -> Glyph {
        if let Some(g) = self.map.get(&(c, px, bold)) {
            return *g;
        }
        let main = &self.fonts[bold as usize];
        let mut pick: Option<&fontdue::Font> =
            (main.lookup_glyph_index(c) != 0 || c.is_control() || c == ' ').then_some(main);
        if pick.is_none() {
            while !self.extra.iter().any(|f| f.lookup_glyph_index(c) != 0) {
                // opened only when a letter needs it
                if self.paths.is_empty() {
                    break;
                }
                let (p, i) = self.paths.remove(0);
                if let Ok(b) = std::fs::read(&p) {
                    if let Ok(f) = fontdue::Font::from_bytes(
                        b,
                        fontdue::FontSettings {
                            collection_index: i,
                            scale: 48.,
                            ..Default::default()
                        },
                    ) {
                        self.extra.push(f)
                    }
                }
            }
            pick = self
                .extra
                .iter()
                .find(|f| f.lookup_glyph_index(c) != 0)
                .or(Some(&self.fonts[bold as usize]));
        }
        let (m, bits) = pick.unwrap().rasterize(c, px as f32);
        let (w, h) = (m.width, m.height);
        if self.pen.0 + w + 1 > ATLAS {
            self.pen = (1, self.pen.1 + self.pen.2 + 1, 0)
        }
        if self.pen.1 + h + 1 > ATLAS {
            self.full = true;
            return Glyph {
                uv: [0.; 4],
                w: 0.,
                h: 0.,
                dx: 0.,
                dy: 0.,
                advance: m.advance_width,
            };
        }
        let (x, y) = (self.pen.0, self.pen.1);
        for r in 0..h {
            self.pix[(y + r) * ATLAS + x..][..w].copy_from_slice(&bits[r * w..][..w])
        }
        self.pen.0 += w + 1;
        self.pen.2 = self.pen.2.max(h);
        let d = self.dirty.get_or_insert((y, y + h));
        *d = (d.0.min(y), d.1.max(y + h));
        let a = ATLAS as f32;
        let g = Glyph {
            uv: [x as f32 / a, y as f32 / a, (x + w) as f32 / a, (y + h) as f32 / a],
            w: w as f32,
            h: h as f32,
            dx: m.xmin as f32,
            dy: -(m.ymin as f32) - h as f32,
            advance: m.advance_width,
        };
        self.map.insert((c, px, bold), g);
        g
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// The list of things to draw. Sizes are in interface units, `zoom` turns them into pixels.
pub struct Pen {
    quads: Vec<Quad>,
    cuts: Vec<Cut>,
    clips: Vec<Clip>,
    tex: u32,
    flags: f32,
    veil: [f32; 4],
    turn: [f32; 4],
    fresh: std::collections::VecDeque<(u32, Image)>,
    gone: Vec<u32>,
    count: u32,
    letters: Letters,
    pub zoom: f32,
    pub fade: f32,
    screen: (u32, u32),
    off: (f32, f32),
    scale: f32,
}

impl Pen {
    /// A pen without a graphics card, for the speed test.
    pub fn blank(w: u32, h: u32) -> Pen {
        let mut p = Pen {
            quads: vec![],
            cuts: vec![],
            clips: vec![],
            tex: 0,
            flags: 0.,
            veil: [0., 1., 0., 0.],
            turn: [0., 0., 0., 1.],
            fresh: Default::default(),
            gone: vec![],
            count: 1,
            letters: Letters::new(),
            zoom: 1.,
            fade: 1.,
            screen: (w, h),
            off: (0., 0.),
            scale: 1.,
        };
        p.wipe();
        p
    }

    pub fn wipe(&mut self) {
        self.quads.clear();
        self.cuts.clear();
        self.clips.clear();
        self.fade = 1.;
        self.unplace();
        self.straight();
        self.tex = 0;
        self.flags = 0.;
        let f = self.full();
        self.clips.push(f);
        self.cut()
    }

    /// Everything that will be drawn, as numbers, to compare two ways of drawing.
    pub fn list(&self) -> Vec<f32> {
        bytemuck::cast_slice(&self.quads).to_vec()
    }

    fn full(&self) -> Clip {
        Clip {
            x: 0,
            y: 0,
            w: self.screen.0,
            h: self.screen.1,
        }
    }

    pub fn width(&self) -> f32 {
        self.screen.0 as f32 / self.zoom
    }

    pub fn height(&self) -> f32 {
        self.screen.1 as f32 / self.zoom
    }

    fn push(&mut self, r: [f32; 4], uv: [f32; 4], mut c: Rgba, shape: [f32; 4]) {
        c[3] *= self.fade;
        if c[3] <= 0.002 {
            return;
        }
        self.quads.push(Quad {
            rect: r,
            texture_area: uv,
            color: c,
            shape: [shape[0] + self.flags, shape[1], shape[2], shape[3]],
            turn: self.turn,
        })
    }

    fn cut(&mut self) {
        let c = Cut {
            from: self.quads.len() as u32,
            clip: *self.clips.last().unwrap(),
            tex: self.tex,
        };
        if let Some(l) = self.cuts.last_mut() {
            if l.from == c.from {
                *l = c;
                return;
            }
        }
        self.cuts.push(c)
    }

    /// Hands pictures to the graphics card. They keep their order, starting at the number returned.
    pub fn add_pictures(&mut self, l: Vec<Image>) -> u32 {
        let a = self.count;
        self.count += l.len() as u32;
        self.fresh
            .extend(l.into_iter().enumerate().map(|(i, x)| (a + i as u32, x)));
        a
    }

    pub fn drop_pictures(&mut self, from: u32, n: u32) {
        self.fresh.retain(|x| x.0 < from || x.0 >= from + n);
        self.gone.extend(from..from + n)
    }

    /// Whether every picture before this one is on the graphics card.
    pub fn has_all(&self, before: u32) -> bool {
        self.fresh.iter().all(|x| x.0 >= before)
    }

    pub fn picture(&mut self, tex: u32, x: f32, y: f32, w: f32, h: f32, o: Put) {
        if w <= 0. || h <= 0. {
            return;
        }
        let r = self.px(x, y, w, h);
        if self.turn[2] == 0. && (r[1] > self.screen.1 as f32 || r[1] + r[3] < 0.) {
            return;
        }
        if self.tex != tex {
            self.tex = tex;
            self.cut()
        }
        let k = if o.tile {
            4.
        } else if o.joins {
            5.
        } else {
            3.
        } + if o.light { 16. } else { 0. };
        self.push(r, o.texture_area, o.color, [k, 0., 0., 0.])
    }

    /// From here on, things fade by height, from `top` (0) to `line` (1), until `veil_off`. Bits: 1 hidden, 2 fade
    /// in, 4 flashlight.
    pub fn veil_on(&mut self, top: f32, line: f32, bits: u8, light: f32) {
        let (a, b) = (self.px(0., top, 0., 0.)[1], self.px(0., line, 0., 0.)[1]);
        self.veil = [a, b, bits as f32, light];
        self.flags = 8.
    }

    /// Turns what follows around a point, clockwise in degrees, until `straight`.
    pub fn turned(&mut self, x: f32, y: f32, deg: f32) {
        if deg == 0. {
            return self.straight();
        }
        let o = self.px(x, y, 0., 0.);
        let (s, c) = deg.to_radians().sin_cos();
        self.turn = [o[0], o[1], s, c]
    }

    pub fn straight(&mut self) {
        self.turn = [0., 0., 0., 1.]
    }

    pub fn veil_off(&mut self) {
        self.flags = 0.
    }

    fn px(&self, x: f32, y: f32, w: f32, h: f32) -> [f32; 4] {
        let z = self.zoom * self.scale;
        [
            (x * self.scale + self.off.0) * self.zoom,
            (y * self.scale + self.off.1) * self.zoom,
            w * z,
            h * z,
        ]
    }

    /// Draws what follows smaller and somewhere else, for the preview.
    pub fn place(&mut self, x: f32, y: f32, scale: f32) {
        self.off = (x, y);
        self.scale = scale
    }

    pub fn unplace(&mut self) {
        self.off = (0., 0.);
        self.scale = 1.
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgba) {
        let mut r = self.px(x, y, w, h);
        let (a, b) = (r[0].round(), r[1].round());
        r = [
            a,
            b,
            ((r[0] + r[2]).round() - a).max(1.),
            ((r[1] + r[3]).round() - b).max(1.),
        ];
        self.push(r, [0.; 4], c, [0.; 4])
    }

    pub fn round(&mut self, x: f32, y: f32, w: f32, h: f32, rad: f32, c: Rgba) {
        let r = self.px(x, y, w, h);
        let z = self.zoom * self.scale;
        self.push(r, [0.; 4], c, [0., rad * z, 0., 1.])
    }

    pub fn outline(&mut self, x: f32, y: f32, w: f32, h: f32, rad: f32, line: f32, c: Rgba) {
        let r = self.px(x, y, w, h);
        let z = self.zoom * self.scale;
        self.push(r, [0.; 4], c, [0., rad * z, line * z, 1.])
    }

    pub fn disc(&mut self, x: f32, y: f32, r: f32, c: Rgba) {
        self.round(x - r, y - r, r * 2., r * 2., r, c)
    }

    pub fn ring(&mut self, x: f32, y: f32, r: f32, line: f32, c: Rgba) {
        self.outline(x - r, y - r, r * 2., r * 2., r, line, c)
    }

    pub fn blur_rect(&mut self, x: f32, y: f32, w: f32, h: f32, soft: f32, c: Rgba) {
        let r = self.px(x, y, w, h);
        let z = self.zoom * self.scale;
        self.push(r, [0.; 4], c, [0., soft * z * 0.5, 0., soft * z])
    }

    pub fn text_width(&mut self, t: &str, size: f32, bold: bool) -> f32 {
        let z = self.zoom * self.scale;
        let p = (size * z).round().max(1.) as u16;
        t.chars().map(|c| self.letters.get(c, p, bold).advance).sum::<f32>() / z
    }

    /// `y` is the middle of the line.
    pub fn text(&mut self, t: &str, x: f32, y: f32, size: f32, bold: bool, c: Rgba, al: Align) {
        let z = self.zoom * self.scale;
        let p = (size * z).round().max(1.) as u16;
        let w = if al == Align::Left {
            0.
        } else {
            self.text_width(t, size, bold)
        };
        let o = self.px(
            x - match al {
                Align::Left => 0.,
                Align::Center => w / 2.,
                Align::Right => w,
            },
            y,
            0.,
            0.,
        );
        let (mut a, b) = (o[0].round(), (o[1] + p as f32 * 0.335).round());
        for ch in t.chars() {
            let g = self.letters.get(ch, p, bold);
            if g.w > 0. {
                self.push([a + g.dx, b + g.dy, g.w, g.h], g.uv, c, [1., 0., 0., 0.])
            }
            a += g.advance
        }
    }

    /// White text that stays readable on top of notes.
    pub fn loud(&mut self, t: &str, x: f32, y: f32, size: f32, c: Rgba, al: Align) {
        let from = self.quads.len();
        self.text(t, x, y, size, true, c, al);
        let n = self.quads.len() - from;
        if n == 0 {
            return;
        }
        let d = (size / 14.).max(1.4) * self.zoom * self.scale;
        let front: Vec<Quad> = self.quads.drain(from..).collect();
        let ink = [0., 0., 0., front[0].color[3]];
        self.quads.reserve(n * 9);
        for (a, b) in [
            (-1., 0.),
            (1., 0.),
            (0., -1.),
            (0., 1.),
            (-0.7, -0.7),
            (0.7, 0.7),
            (-0.7, 0.7),
            (0.7, -0.7),
        ] {
            let (a, b) = ((a * d).round(), (b * d).round());
            self.quads.extend(front.iter().map(|q| Quad {
                rect: [q.rect[0] + a, q.rect[1] + b, q.rect[2], q.rect[3]],
                color: ink,
                ..*q
            }))
        }
        self.quads.extend(front)
    }

    /// Breaks a text into lines that fit.
    pub fn wrap(&mut self, t: &str, room: f32, size: f32, bold: bool) -> Vec<String> {
        let mut o = vec![String::new()];
        for w in t.split(' ') {
            let l = o.last().unwrap();
            let q = if l.is_empty() {
                w.to_string()
            } else {
                format!("{l} {w}")
            };
            if !l.is_empty() && self.text_width(&q, size, bold) > room {
                o.push(w.into())
            } else {
                *o.last_mut().unwrap() = q
            }
        }
        o
    }

    /// Shortened with dots when it does not fit.
    pub fn text_in(&mut self, t: &str, x: f32, y: f32, room: f32, size: f32, bold: bool, c: Rgba) {
        if self.text_width(t, size, bold) <= room {
            return self.text(t, x, y, size, bold, c, Align::Left);
        }
        let mut s: Vec<char> = t.chars().collect();
        while !s.is_empty() {
            s.pop();
            let q: String = s.iter().collect::<String>().trim_end().to_string() + "...";
            if self.text_width(&q, size, bold) <= room {
                return self.text(&q, x, y, size, bold, c, Align::Left);
            }
        }
    }

    /// Nothing outside this box is drawn until `unclip`.
    pub fn clip(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let r = self.px(x, y, w, h);
        let o = *self.clips.last().unwrap();
        let (l, t) = (r[0].max(o.x as f32), r[1].max(o.y as f32));
        let (rr, b) = (
            (r[0] + r[2]).min((o.x + o.w) as f32),
            (r[1] + r[3]).min((o.y + o.h) as f32),
        );
        let c = Clip {
            x: l as u32,
            y: t as u32,
            w: (rr - l).max(0.) as u32,
            h: (b - t).max(0.) as u32,
        };
        self.clips.push(c);
        self.cut()
    }

    pub fn unclip(&mut self) {
        self.clips.pop();
        self.cut()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sync {
    Unlimited,
    VSync,
}

pub struct Gfx {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipe: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    atlas: wgpu::Texture,
    plate: wgpu::BindGroupLayout,
    plates: HashMap<u32, wgpu::BindGroup>,
    quads: wgpu::Buffer,
    room: usize,
    modes: Vec<wgpu::PresentMode>,
    pub pen: Pen,
    pub name: String,
    pub api: String,
    shot: Option<String>,
    can_shot: bool,
    /// Only while the performance log is on.
    pub watch: Option<Watch>,
    /// How long the last frame waited for the graphics card or the screen.
    pub waited: f64,
    /// How long the graphics card took, when a new answer came in.
    pub card: Option<f64>,
}

impl Gfx {
    /// DirectX 12 goes first: left to itself wgpu takes Vulkan, which can grab the whole screen and flash black in
    /// borderless and fullscreen.
    pub fn new(window: Arc<Window>, vulkan: bool) -> Result<Gfx, String> {
        use wgpu::Backends as B;
        let l = match B::from_env() {
            Some(b) => vec![b],
            None if vulkan => vec![B::VULKAN, B::DX12],
            None => vec![B::DX12, B::VULKAN],
        };
        let mut why = String::new();
        for b in l {
            match Self::open(window.clone(), b) {
                Ok(g) => return Ok(g),
                Err(e) => why = e,
            }
        }
        Err(why)
    }

    fn open(window: Arc<Window>, backends: wgpu::Backends) -> Result<Gfx, String> {
        let inst = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends,
            ..Default::default()
        });
        let size = window.inner_size();
        let surface = inst
            .create_surface(window)
            .map_err(|e| format!("No drawing surface: {e}"))?;
        let ad = pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .map_err(|e| format!("No graphics card found: {e}"))?;
        let (device, queue) = pollster::block_on(ad.request_device(&wgpu::DeviceDescriptor {
            memory_hints: wgpu::MemoryHints::Performance,
            // to measure how long it works, for the performance log
            required_features: ad.features() & wgpu::Features::TIMESTAMP_QUERY,
            ..Default::default()
        }))
        .map_err(|e| format!("Graphics card refused: {e}"))?;
        let caps = surface.get_capabilities(&ad);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
            .unwrap_or(caps.formats[0]);
        let can_shot = caps.usages.contains(wgpu::TextureUsages::COPY_SRC);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | if can_shot {
                    wgpu::TextureUsages::COPY_SRC
                } else {
                    wgpu::TextureUsages::empty()
                },
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoNoVsync,
            desired_maximum_frame_latency: 1,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
        };
        surface.configure(&device, &config);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&[size.width as f32, size.height as f32, 0., 0., 0., 1., 0., 0.]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let ext = wgpu::Extent3d {
            width: ATLAS as u32,
            height: ATLAS as u32,
            depth_or_array_layers: 1,
        };
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: ext,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let samp = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            anisotropy_clamp: 4,
            ..Default::default()
        });
        let tile = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            anisotropy_clamp: 4,
            ..Default::default()
        });
        let vis = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let ent = |b, ty| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: vis,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                ent(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                ent(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                ent(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                ent(3, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            ],
        });
        let plate = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[ent(
                0,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            )],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&samp),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&tile),
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout, &plate],
            push_constant_ranges: &[],
        });
        let pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor { label: None, layout: Some(&pl), vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<Quad>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4],
            }],
        },
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })] }), primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() }, depth_stencil: None, multisample: Default::default(), multiview: None, cache: None });
        let info = ad.get_info();
        let room = 4096;
        let quads = Self::buffer(&device, room);
        let pen = Pen {
            quads: Vec::with_capacity(room),
            cuts: vec![],
            clips: vec![],
            tex: 0,
            flags: 0.,
            veil: [0., 1., 0., 0.],
            turn: [0., 0., 0., 1.],
            fresh: std::collections::VecDeque::from([(
                0,
                Image {
                    width: 1,
                    height: 1,
                    levels: vec![vec![255; 4]],
                },
            )]),
            gone: vec![],
            count: 1,
            letters: Letters::new(),
            zoom: 1.,
            fade: 1.,
            screen: (config.width, config.height),
            off: (0., 0.),
            scale: 1.,
        };
        Ok(Gfx {
            surface,
            device,
            queue,
            config,
            pipe,
            bind,
            uniform,
            atlas,
            plate,
            plates: HashMap::new(),
            quads,
            room,
            modes: caps.present_modes,
            pen,
            name: info.name,
            api: format!("{:?}", info.backend),
            shot: None,
            can_shot,
            watch: None,
            waited: 0.,
            card: None,
        })
    }

    fn buffer(d: &wgpu::Device, n: usize) -> wgpu::Buffer {
        d.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (n * std::mem::size_of::<Quad>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        if w == 0 || h == 0 {
            return;
        }
        self.config.width = w;
        self.config.height = h;
        self.pen.screen = (w, h);
        self.surface.configure(&self.device, &self.config);
        self.queue
            .write_buffer(&self.uniform, 0, bytemuck::cast_slice(&[w as f32, h as f32, 0., 0.]))
    }

    fn upload(&mut self, id: u32, i: &Image) {
        let size = wgpu::Extent3d {
            width: i.width,
            height: i.height,
            depth_or_array_layers: 1,
        };
        let t = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: i.levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (l, d) in i.levels.iter().enumerate() {
            let (w, h) = ((i.width >> l).max(1), (i.height >> l).max(1));
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &t,
                    mip_level: l as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                d,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            )
        }
        let b = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.plate,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&t.create_view(&Default::default())),
            }],
        });
        self.plates.insert(id, b);
    }

    pub fn sync(&mut self, s: Sync) {
        use wgpu::PresentMode::*;
        let wait = if s == Sync::VSync { 1 } else { 2 };
        let m = if s == Sync::VSync {
            Fifo
        } else {
            [Immediate, Mailbox, FifoRelaxed]
                .into_iter()
                .find(|m| self.modes.contains(m))
                .unwrap_or(Fifo)
        };
        if m != self.config.present_mode || wait != self.config.desired_maximum_frame_latency {
            self.config.present_mode = m;
            self.config.desired_maximum_frame_latency = wait;
            self.surface.configure(&self.device, &self.config)
        }
    }

    pub fn mode(&self) -> String {
        format!("{:?}", self.config.present_mode)
    }

    pub fn save_shot(&mut self, path: String) {
        if self.can_shot {
            self.shot = Some(path)
        }
    }

    pub fn begin(&mut self) {
        let p = &mut self.pen;
        if p.letters.full {
            p.letters.full = false;
            p.letters.map.clear();
            p.letters.pen = (1, 1, 0);
            p.letters.pix.fill(0);
            p.letters.dirty = Some((0, ATLAS))
        }
        p.quads.clear();
        p.cuts.clear();
        p.clips.clear();
        p.fade = 1.;
        p.unplace();
        p.straight();
        p.tex = 0;
        p.flags = 0.;
        let f = p.full();
        p.clips.push(f);
        p.cut()
    }

    /// Starts or stops timing the graphics card.
    pub fn time(&mut self, on: bool) {
        if on != self.watch.is_some() {
            self.watch = on.then(|| Watch::new(&self.device, &self.queue)).flatten()
        }
    }

    pub fn end(&mut self) {
        self.waited = 0.;
        self.card = None;
        // a few pictures each frame, so a new skin doesn't hold up the screen
        let start = std::time::Instant::now();
        while let Some((id, i)) = self.pen.fresh.pop_front() {
            self.upload(id, &i);
            if start.elapsed().as_secs_f32() > 0.0015 {
                break;
            }
        }
        let v = self.pen.veil;
        self.queue.write_buffer(&self.uniform, 16, bytemuck::cast_slice(&v));
        if let Some((a, b)) = self.pen.letters.dirty.take() {
            let b = b.min(ATLAS);
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: a as u32,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &self.pen.letters.pix[a * ATLAS..b * ATLAS],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(ATLAS as u32),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: ATLAS as u32,
                    height: (b - a) as u32,
                    depth_or_array_layers: 1,
                },
            )
        }
        let asked = std::time::Instant::now();
        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Timeout) => return,
            Err(_) => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
        };
        self.waited = asked.elapsed().as_secs_f64();
        let n = self.pen.quads.len();
        if n > self.room {
            self.room = n.next_power_of_two();
            self.quads = Self::buffer(&self.device, self.room)
        }
        if n > 0 {
            self.queue
                .write_buffer(&self.quads, 0, bytemuck::cast_slice(&self.pen.quads))
        }
        let view = frame.texture.create_view(&Default::default());
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 13. / 255.,
                            g: 13. / 255.,
                            b: 13. / 255.,
                            a: 1.,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                timestamp_writes: self.watch.as_ref().map(|w| w.writes()),
                ..Default::default()
            });
            p.set_pipeline(&self.pipe);
            p.set_bind_group(0, &self.bind, &[]);
            p.set_vertex_buffer(0, self.quads.slice(..));
            let c = &self.pen.cuts;
            let mut tex = u32::MAX;
            for (i, Cut { from, clip, tex: t }) in c.iter().enumerate() {
                let to = c.get(i + 1).map_or(n as u32, |x| x.from);
                if to > *from && clip.w > 0 && clip.h > 0 {
                    p.set_scissor_rect(
                        clip.x.min(self.config.width),
                        clip.y.min(self.config.height),
                        clip.w.min(self.config.width - clip.x.min(self.config.width)),
                        clip.h.min(self.config.height - clip.y.min(self.config.height)),
                    );
                    if tex != *t {
                        // one that isn't on the graphics card yet is left out
                        let Some(b) = self.plates.get(t) else { continue };
                        p.set_bind_group(1, b, &[]);
                        tex = *t
                    }
                    p.draw(0..4, *from..to)
                }
            }
        }
        let shot = self.shot.take().map(|path| {
            let row = (self.config.width * 4).div_ceil(256) * 256;
            let b = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: (row * self.config.height) as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            enc.copy_texture_to_buffer(
                frame.texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &b,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row),
                        rows_per_image: None,
                    },
                },
                frame.texture.size(),
            );
            (path, b, row)
        });
        let timed = self.watch.as_ref().and_then(|w| w.ask(&mut enc));
        self.queue.submit([enc.finish()]);
        let asked = std::time::Instant::now();
        frame.present();
        self.waited += asked.elapsed().as_secs_f64();
        if let Some(w) = &self.watch {
            if let Some(i) = timed {
                w.sent(i)
            }
            let _ = self.device.poll(wgpu::PollType::Poll);
            self.card = w.answer()
        }
        for id in self.pen.gone.drain(..) {
            self.plates.remove(&id);
        }
        if let Some((path, b, row)) = shot {
            b.slice(..).map_async(wgpu::MapMode::Read, |_| {});
            let _ = self.device.poll(wgpu::PollType::Wait);
            let d = b.slice(..).get_mapped_range();
            let mut o = format!("P6\n{} {}\n255\n", self.config.width, self.config.height).into_bytes();
            let bgr = self.config.format == wgpu::TextureFormat::Bgra8Unorm;
            for y in 0..self.config.height {
                for x in 0..self.config.width {
                    let i = (y * row + x * 4) as usize;
                    o.extend(if bgr {
                        [d[i + 2], d[i + 1], d[i]]
                    } else {
                        [d[i], d[i + 1], d[i + 2]]
                    })
                }
            }
            let _ = std::fs::write(path, o);
        }
    }
}
