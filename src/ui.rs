//! Buttons, sliders and switches. Drawn and checked in the same call, nothing is remembered between frames except
//! what is being dragged.
use crate::gfx::*;
pub const MID: Rgba = grey(38);
pub const PANEL: Rgba = grey(26);
pub const SOFT: Rgba = grey(156);
pub const LINE: Rgba = grey(58);

#[derive(Default)]
pub struct Ui {
    pub x: f32,
    pub y: f32,
    pub held: bool,
    pub pressed: bool,
    pub released: bool,
    pub wheel: f32,
    pub drag: Option<u64>,
    pub off: bool,
    pub right: bool,
    pub rclick: bool,
    pub rheld: bool,
    press_at: (f32, f32),
    pub hand: bool,
}

impl Ui {
    pub fn press(&mut self) {
        self.held = true;
        self.pressed = true;
        self.press_at = (self.x, self.y)
    }

    pub fn release(&mut self) {
        self.held = false;
        self.released = true
    }

    pub fn over(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        !self.off && self.x >= x && self.x < x + w && self.y >= y && self.y < y + h
    }

    pub fn click(&mut self, x: f32, y: f32, w: f32, h: f32) -> bool {
        let o = self.over(x, y, w, h);
        if o {
            self.hand = true
        }
        let (a, b) = self.press_at;
        o && self.released && a >= x && a < x + w && b >= y && b < y + h
    }

    pub fn next(&mut self) {
        self.pressed = false;
        self.released = false;
        self.rclick = false;
        self.wheel = 0.;
        if !self.held {
            self.drag = None
        }
        self.hand = false
    }

    pub fn button(&mut self, p: &mut Pen, x: f32, y: f32, w: f32, h: f32, t: &str, on: bool) -> bool {
        let o = self.over(x, y, w, h);
        let hit = self.click(x, y, w, h);
        p.round(
            x,
            y,
            w,
            h,
            6.,
            if on {
                if o {
                    grey(212)
                } else {
                    WHITE
                }
            } else if o {
                LINE
            } else {
                MID
            },
        );
        let c = if on { BLACK } else { WHITE };
        if p.text_width(t, 16., on) > w - 12. {
            p.text_in(t, x + 8., y + h / 2., w - 16., 16., on, c)
        } else {
            p.text(t, x + w / 2., y + h / 2., 16., on, c, Align::Center)
        }
        hit
    }

    /// A button as wide as its label. Returns the width too.
    pub fn chip(&mut self, p: &mut Pen, x: f32, y: f32, h: f32, t: &str, on: bool) -> (bool, f32) {
        let w = p.text_width(t, 16., on) + 32.;
        (self.button(p, x, y, w, h, t, on), w)
    }

    pub fn toggle(&mut self, p: &mut Pen, x: f32, y: f32, w: f32, name: &str, hint: &str, v: bool) -> bool {
        let hit = self.click(x, y, w, 46.);
        p.text_in(
            name,
            x,
            y + if hint.is_empty() { 23. } else { 13. },
            w - 44.,
            16.,
            false,
            WHITE,
        );
        if !hint.is_empty() {
            p.text_in(hint, x, y + 33., w - 44., 13.5, false, SOFT)
        }
        let bx = x + w - 26.;
        if v {
            p.round(bx, y + 10., 26., 26., 5., WHITE);
            for i in 0..14 {
                let t = i as f32 / 13.;
                let (a, b) = if t < 0.35 {
                    let q = t / 0.35;
                    (6. + 5. * q, 13. + 5. * q)
                } else {
                    let q = (t - 0.35) / 0.65;
                    (11. + 9. * q, 18. - 10. * q)
                };
                p.disc(bx + a, y + 10. + b, 1.7, BLACK)
            }
        } else {
            p.round(bx, y + 10., 26., 26., 5., LINE);
            p.outline(bx, y + 10., 26., 26., 5., 1., grey(110))
        }
        hit
    }

    pub fn slider(
        &mut self,
        p: &mut Pen,
        id: u64,
        x: f32,
        y: f32,
        w: f32,
        name: &str,
        show: &str,
        v: f64,
        r: (f64, f64, f64),
    ) -> Option<f64> {
        p.text(name, x, y + 11., 16., false, WHITE, Align::Left);
        p.text(show, x + w, y + 11., 16., false, SOFT, Align::Right);
        let (ty, t) = (y + 33., ((v - r.0) / (r.1 - r.0)).clamp(0., 1.) as f32);
        if self.over(x - 8., ty - 12., w + 16., 24.) {
            self.hand = true;
            if self.pressed {
                self.drag = Some(id)
            }
        }
        p.round(x, ty - 3., w, 6., 3., LINE);
        p.round(x, ty - 3., (w * t).max(6.), 6., 3., WHITE);
        p.disc(x + 8. + (w - 16.) * t, ty, 8., WHITE);
        if self.drag == Some(id) && self.held {
            let q = ((self.x - x - 8.) / (w - 16.)).clamp(0., 1.) as f64;
            // there can be more values than pixels, but 0 is always easy to hit
            let zero = -r.0 / (r.1 - r.0);
            let near = zero > 0. && zero < 1. && ((q - zero) * (w - 16.) as f64).abs() < 5.;
            let q = if near { zero } else { q };
            let n = ((q * (r.1 - r.0)) / r.2).round() * r.2 + r.0;
            let n = (n * 1000.).round() / 1000.;
            if (n - v).abs() > 1e-9 {
                return Some(n);
            }
        }
        None
    }

    /// A row of buttons where one is picked.
    pub fn pick(&mut self, p: &mut Pen, x: f32, y: f32, w: f32, l: &[&str], at: usize) -> Option<usize> {
        let g = 6.;
        let bw = (w - g * (l.len() - 1) as f32) / l.len() as f32;
        let mut o = None;
        for (i, t) in l.iter().enumerate() {
            if self.button(p, x + i as f32 * (bw + g), y, bw, 40., t, i == at) {
                o = Some(i)
            }
        }
        o
    }
}
