//! Turns an osu! skin into one for Etterna. Its lanes are 64 wide and everything sits on the middle of the receptor.
//! Its skins are small programs; this one only says which picture goes where.
use crate::{
    flat::{join, rows, sheet, Board, Files, Flat},
    skin::Skin,
};
use image::{imageops, RgbaImage};

/// How wide a lane is.
const LANE: f32 = 64.;
/// How many pixels a unit gets.
const SHARP: f32 = 4.;
/// How long a frame of osu! is shown.
const FRAME: f32 = 1. / 60.;

/// The lanes of Etterna's modes with 4, 6 and 7 keys: the key count they come from, the lane there, and their names.
const LANES: [(usize, usize, &str); 13] = [
    (4, 0, "Left"),
    (4, 1, "Down"),
    (4, 2, "Up"),
    (4, 3, "Right"),
    (6, 1, "UpLeft"),
    (6, 4, "UpRight"),
    (7, 0, "Key1"),
    (7, 1, "Key2"),
    (7, 2, "Key3"),
    (7, 3, "Key4"),
    (7, 4, "Key5"),
    (7, 5, "Key6"),
    (7, 6, "Key7"),
];

/// Which frames of an animation to use, and how long all of it takes. It is at most 8 long, so the sheet stays small.
struct Frames {
    count: usize,
    seconds: f32,
}

impl Frames {
    fn of(length: usize) -> Frames {
        Frames {
            count: length.clamp(1, 8),
            seconds: length.max(1) as f32 * FRAME,
        }
    }
}

/// The name of a skin's folder. Etterna can't use one with a space in it.
pub fn folder(name: &str) -> String {
    crate::export::file_safe(name)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("_")
}

/// `colors` is the skin once more for each beat color after the first, or nothing if it has none.
/// With `even`, what you see of a hold's end reaches the middle of the receptor at the moment to let go.
pub fn skin(skin: &Skin, colors: &[Skin], even: bool) -> Result<Files, String> {
    let mut files = Files::default();
    let name = folder(&skin.name);
    let top = format!("NoteSkins/dance/{name}");
    let sets = |s| [Flat::new(s, 4), Flat::new(s, 6), Flat::new(s, 7)];
    // the skin itself is the color for notes on the beat
    let all: Vec<[Flat; 3]> = std::iter::once(skin).chain(colors).map(sets).collect();
    let four = &all[0][0];
    let mut seconds = [FRAME; 2];
    let mut ends = vec![];
    for (keys, lane, dir) in LANES {
        let set = [4, 6, 7].iter().position(|k| *k == keys).unwrap_or(0);
        let flat = &all[0][set];
        let scale = LANE / flat.whole;
        for (i, (slot, part)) in [("note", "Tap Note"), ("head", "Hold Head")].iter().enumerate() {
            let flats: Vec<&Flat> = all.iter().map(|x| &x[set]).collect();
            let time = notes(
                &flats,
                &format!("{slot}{lane}"),
                &format!("{top}/_{dir} {part}"),
                &mut files,
            )?;
            files.text(
                format!("{top}/{dir} {part}.lua"),
                &animation(&format!("_{dir}"), part, &time),
            );
            seconds[i] = seconds[i].max(time.seconds)
        }
        ends.push((format!("{top}/{dir}"), Hold::new(flat, lane, scale, even)));
        receptors(flat, lane, scale, &format!("{top}/_{dir}"), &mut files)?;
        files.text(format!("{top}/{dir} Receptor.lua"), &RECEPTOR.replace("DIR", dir))
    }
    let shape = if even {
        Shape::Even
    } else if ends.iter().any(|(_, hold)| hold.deep()) {
        Shape::Deep
    } else {
        Shape::Plain
    };
    for (path, hold) in &ends {
        hold.save(path, shape, &mut files)?
    }
    let flash = explosion(four, "flashn", &format!("{top}/Down Tap Explosion Bright"), &mut files)?;
    let holding = explosion(four, "flashl", &format!("{top}/Down Hold Explosion"), &mut files)?;
    files.text(
        format!("{top}/NoteSkin.lua"),
        &SKIN
            .replace("FLASH", if flash { "false" } else { "true" })
            .replace("HOLDING", if holding { "false" } else { "true" }),
    );
    files.text(format!("{top}/metrics.ini"), &metrics(seconds, colors.len() + 1, shape));
    // Etterna looks for skins with 7 keys in another folder
    let seven: Vec<_> = files
        .0
        .iter()
        .map(|(path, bytes)| (path.replacen("/dance/", "/kb7/", 1), bytes.clone()))
        .collect();
    files.0.extend(seven);
    hit_names(four, &name, &mut files)?;
    Ok(files)
}

/// The size of a picture goes into its name: how many frames beside and under each other, and how big it all is.
fn named(path: &str, across: usize, down: usize, w: f32, h: f32) -> String {
    format!(
        "{path} {across}x{down} (res {:.0}x{:.0}).png",
        w * across as f32,
        h * down as f32
    )
}

/// A note in all its colors, one under the other, with the frames of its animation beside each other.
fn notes(flats: &[&Flat], slot: &str, path: &str, files: &mut Files) -> Result<Frames, String> {
    let cuts: Vec<_> = flats.iter().map(|flat| flat.all(slot)).collect();
    let time = Frames::of(cuts.iter().map(|x| x.len()).max().unwrap_or(1));
    let scale = |flat: &Flat| LANE / flat.whole;
    let highest = flats
        .iter()
        .zip(&cuts)
        .flat_map(|(flat, frames)| frames.iter().map(|cut| flat.high(cut) * scale(flat)))
        .fold(1f32, f32::max);
    // colors are picked by moving the picture, which only fits if its height is a power of two; one unit of air keeps
    // a color from leaking into the next one
    let (high, sharp) = if flats.len() > 1 {
        let high = ((highest + 1.).ceil().max(LANE) as u32).next_power_of_two() as f32;
        (high, (512. / high).min(if time.count > 1 { 2. } else { SHARP }))
    } else {
        (
            (highest.max(LANE) / 2.).ceil() * 2.,
            if time.count > 1 { 2. } else { SHARP },
        )
    };
    let cells: Vec<Vec<RgbaImage>> = flats
        .iter()
        .zip(&cuts)
        .map(|(flat, frames)| {
            let wide = flat.column * scale(flat);
            (0..time.count)
                .map(|i| {
                    let board = Board::new(LANE, high, sharp);
                    match frames.get(i * frames.len() / time.count) {
                        Some(cut) => {
                            let h = flat.high(cut) * scale(flat);
                            board.put(&cut.0, (LANE - wide) / 2., (high - h) / 2., wide, h).picture
                        }
                        None => board.picture,
                    }
                })
                .collect()
        })
        .collect();
    files.picture(named(path, time.count, flats.len(), LANE, high), &sheet(&cells))?;
    Ok(time)
}

/// Says which frames to show, or a sheet of colors would run through all of them.
fn animation(button: &str, element: &str, time: &Frames) -> String {
    let mut lua = format!("return Def.Sprite {{\n\tTexture = NOTESKIN:GetPath(\"{button}\", \"{element}\"),\n");
    for i in 0..time.count {
        lua += &format!(
            "\tFrame{i:04} = {i},\n\tDelay{i:04} = {:.4},\n",
            time.seconds / time.count as f32
        )
    }
    lua + "}\n"
}

/// The body of a hold and its end, both a lane high. The end points up here, with the end of the hold in its middle.
struct Hold {
    body: RgbaImage,
    end: RgbaImage,
}

/// Where the picture for the ends of holds starts, all of them the same: where the hold ends, half a lane before that
/// because ends reach into the body, or a whole lane before it and nothing after it.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Plain,
    Deep,
    Even,
}

impl Hold {
    fn new(flat: &Flat, lane: usize, scale: f32, even: bool) -> Hold {
        let wide = flat.column * scale;
        let x = (LANE - wide) / 2.;
        let empty = || Board::new(LANE, LANE, SHARP);
        let mut body = match flat.bodies(lane).first() {
            Some(body) => empty().put(body, x, 0., wide, LANE).picture,
            None => empty().picture,
        };
        let mut end = match flat.end(lane) {
            Some((picture, high)) => {
                let mut high = high * scale;
                let mut below = flat.note_height * scale / 2.;
                // there is half a lane for what is above the middle of the note. A longer end is made shorter, or
                // starts further back when all of it is before the receptor anyway
                let above = high * (1. - rows(&picture).map_or(0., |x| x.0)) - below;
                if above > LANE / 2. {
                    if even {
                        below += above - LANE / 2.
                    } else {
                        high *= LANE / 2. / above;
                        below *= LANE / 2. / above
                    }
                }
                let low = LANE / 2. + below;
                empty().put(&picture, x, low - high, wide, high).picture
            }
            None => empty().picture,
        };
        let middle = body.height() / 2;
        join(&mut body, &mut end, middle);
        Hold { body, end }
    }

    /// Some ends reach into the body, like a full circle.
    fn deep(&self) -> bool {
        self.end
            .rows()
            .skip(self.end.height() as usize / 2)
            .flatten()
            .any(|p| p[3] > 8)
    }

    /// Etterna's holds run down. The picture for the end starts where the hold ends, or half a lane before that if
    /// ends are deep, with the body behind them.
    fn save(&self, path: &str, shape: Shape, files: &mut Files) -> Result<(), String> {
        let (w, h) = self.body.dimensions();
        let mut end = self.end.clone();
        imageops::flip_vertical_in_place(&mut end);
        let mut cap = if shape == Shape::Even {
            // how much of it is past the middle of the note, which moves back to before it
            let above = rows(&self.end).map_or(0, |x| (h / 2).saturating_sub((x.0 * h as f32).round() as u32));
            let mut cap = RgbaImage::new(w, h);
            // under the start of the end too, or a line of the lane shows in between
            let low = rows(&self.end).map_or(h / 2, |x| (x.1 * h as f32).round() as u32);
            let gap = (h / 2).saturating_sub(low);
            let solid = (0..w).any(|x| self.end.get_pixel(x, (h / 2 - gap).saturating_sub(4))[3] > 235);
            let long = (h - above + gap + if solid && above > 0 { 3 } else { 0 }).min(h);
            let body = imageops::crop_imm(&self.body, 0, 0, w, long).to_image();
            imageops::replace(&mut cap, &body, 0, 0);
            imageops::overlay(&mut cap, &end, 0, h as i64 / 2 - above as i64);
            cap
        } else if shape == Shape::Deep {
            let mut cap = RgbaImage::new(w, h);
            imageops::replace(
                &mut cap,
                &imageops::crop_imm(&self.body, 0, 0, w, h / 2).to_image(),
                0,
                0,
            );
            imageops::overlay(&mut cap, &end, 0, 0);
            cap
        } else {
            imageops::crop_imm(&end, 0, h / 2, w, h / 2).to_image()
        };
        // with downscroll Etterna draws the end a unit into the body, which shows as a line if you can see through them
        if self.body.get_pixel(w / 2, h / 2)[3] < 250 {
            for y in 0..SHARP as u32 {
                (0..w).for_each(|x| cap.put_pixel(x, y, image::Rgba([0; 4])))
            }
        }
        let high = if shape == Shape::Plain { LANE / 2. } else { LANE };
        files.picture(named(&format!("{path} Hold Body Active"), 1, 1, LANE, LANE), &self.body)?;
        files.picture(named(&format!("{path} Hold BottomCap Active"), 1, 1, LANE, high), &cap)
    }
}

fn receptors(flat: &Flat, lane: usize, scale: f32, path: &str, files: &mut Files) -> Result<(), String> {
    let wide = flat.column * scale;
    let middle = flat.hit_line - flat.note_height / 2.;
    let reach = flat
        .receptors()
        .map_or(32., |(top, bottom)| (middle - top).max(bottom - middle) * scale);
    let high = reach.clamp(32., 256.).ceil() * 2.;
    for (slot, name) in [("key", "Go Receptor"), ("keyd", "Press Receptor")] {
        let board = Board::new(LANE, high, SHARP);
        let board = match flat.receptor(&format!("{slot}{lane}")) {
            Some((picture, top, h)) => {
                let y = high / 2. + (top - middle) * scale;
                board.put(&picture, (LANE - wide) / 2., y, wide, h * scale)
            }
            None => board,
        };
        files.picture(named(&format!("{path} {name}"), 1, 1, LANE, high), &board.picture)?
    }
    Ok(())
}

/// The brightest frame of a flash. Etterna fades it out by itself.
fn explosion(flat: &Flat, slot: &str, path: &str, files: &mut Files) -> Result<bool, String> {
    let frames = flat.all(slot);
    let bright = |picture: &RgbaImage| {
        picture
            .pixels()
            .map(|p| p[3] as u64 * (p[0] as u64 + p[1] as u64 + p[2] as u64))
            .sum::<u64>()
    };
    let brightest = frames
        .iter()
        .filter(|cut| rows(&cut.0).is_some())
        .max_by_key(|cut| bright(&cut.0));
    let Some((picture, w, h)) = brightest else {
        return Ok(false);
    };
    let scale = LANE / flat.whole;
    let big = flat.flash_scale() * scale;
    let (w, h) = ((w * big).ceil().clamp(2., 512.), (h * big).ceil().clamp(2., 512.));
    // osu! has its middle on the hit line, half a note further down
    let low = (flat.note_height * scale).round();
    let board = Board::new(w, h + low, 2.).put(picture, 0., low, w, h);
    files.picture(named(path, 1, 1, w, h + low), &board.picture)?;
    Ok(true)
}

/// The words for each hit are no part of a noteskin; you pick them on their own.
fn hit_names(flat: &Flat, name: &str, files: &mut Files) -> Result<(), String> {
    // the frame that shows the most, since a first one is often still growing
    let hits: Vec<_> = ["300g", "300", "200", "100", "50", "0"]
        .iter()
        .map(|hit| {
            let seen = |picture: &RgbaImage| picture.pixels().map(|p| p[3] as u64).sum::<u64>();
            flat.all(&format!("hit{hit}"))
                .into_iter()
                .filter(|cut| rows(&cut.0).is_some())
                .max_by_key(|cut| seen(&cut.0))
        })
        .collect();
    if hits.iter().flatten().count() == 0 {
        return Ok(());
    }
    // "Doubleres" is two pixels for each unit of a screen 480 high
    let scale = 0.625 * 2.;
    let size = |pick: fn(&(RgbaImage, f32, f32)) -> f32| hits.iter().flatten().map(pick).fold(1f32, f32::max);
    let even = |v: f32| (v * scale / 2.).ceil() * 2.;
    let (w, h) = (even(size(|x| x.1)).min(1024.), even(size(|x| x.2)).min(512.));
    let cells: Vec<Vec<RgbaImage>> = hits
        .iter()
        .map(|hit| {
            let board = Board::new(w, h, 1.);
            vec![match hit {
                Some((picture, pw, ph)) => {
                    let (pw, ph) = (pw * scale, ph * scale);
                    board.put(picture, (w - pw) / 2., (h - ph) / 2., pw, ph).picture
                }
                None => board.picture,
            }]
        })
        .collect();
    files.picture(format!("Assets/Judgments/{name} 1x6 (Doubleres).png"), &sheet(&cells))
}

const RECEPTOR: &str = r#"return Def.ActorFrame {
	Def.Sprite {
		Texture = NOTESKIN:GetPath("_DIR", "Go Receptor"),
		InitCommand = function(self) self:visible(true) end,
		PressCommand = function(self) self:visible(false) end,
		LiftCommand = function(self) self:visible(true) end
	},
	Def.Sprite {
		Texture = NOTESKIN:GetPath("_DIR", "Press Receptor"),
		InitCommand = function(self) self:visible(false) end,
		PressCommand = function(self) self:visible(true) end,
		LiftCommand = function(self) self:visible(false) end
	}
}
"#;

const SKIN: &str = r#"-- Made in Featherkey. Every lane has its own pictures, so nothing is turned or shared.
local skin = {}

skin.ButtonRedir = {
	Center = "Down"
}

skin.ElementRedir = {
	["Tap Fake"] = "Tap Note",
	["Tap Explosion Dim"] = "Tap Explosion Bright",
	["Roll Explosion"] = "Hold Explosion",
	["Hold Body Inactive"] = "Hold Body Active",
	["Hold Bottomcap Inactive"] = "Hold Bottomcap Active",
	["Roll Body Active"] = "Hold Body Active",
	["Roll Body Inactive"] = "Hold Body Active",
	["Roll Bottomcap Active"] = "Hold Bottomcap Active",
	["Roll Bottomcap Inactive"] = "Hold Bottomcap Active"
}

skin.Blank = {
	["Tap Explosion Bright"] = FLASH,
	["Tap Explosion Dim"] = FLASH,
	["Hold Explosion"] = HOLDING,
	["Roll Explosion"] = HOLDING,
	["Hold Topcap Active"] = true,
	["Hold Topcap Inactive"] = true,
	["Roll Topcap Active"] = true,
	["Roll Topcap Inactive"] = true,
	["Hold Tail Active"] = true,
	["Hold Tail Inactive"] = true,
	["Roll Tail Active"] = true,
	["Roll Tail Inactive"] = true
}

function skin.Load()
	local sButton = Var "Button"
	local sElement = Var "Element"

	if skin.Blank[sElement] then
		if Var "SpriteOnly" then
			return LoadActor(NOTESKIN:GetPath("", "_blank"))
		end
		return Def.Actor {}
	end

	local Button = skin.ButtonRedir[sButton] or sButton
	local Element = skin.ElementRedir[sElement] or sElement
	if string.find(sElement, "Head") then
		Element = "Hold Head"
	end
	if string.find(sElement, "Explosion") and sElement ~= "Explosion" then
		Button = "Down"
	end

	return LoadActor(NOTESKIN:GetPath(Button, Element))
end

return skin
"#;

/// `seconds` is how long the animation of a note and of the head of a hold takes. A hold's body stops half a lane
/// before its end, where the end picture starts.
fn metrics(seconds: [f32; 2], colors: usize, shape: Shape) -> String {
    let mut ini: Vec<String> = [
        "[Global]",
        "FallbackNoteSkin=common",
        "",
        "[NoteDisplay]",
        "AnimationIsBeatBased=0",
    ]
    .map(String::from)
    .to_vec();
    for part in [
        "TapNote",
        "HoldHead",
        "HoldTopCap",
        "HoldBody",
        "HoldBottomCap",
        "HoldTail",
        "RollHead",
        "RollTopCap",
        "RollBody",
        "RollBottomCap",
        "RollTail",
        "TapFake",
    ] {
        let head = part.ends_with("Head");
        let note = head || matches!(part, "TapNote" | "TapFake");
        let length = if note { seconds[head as usize] } else { 1. };
        let next_color = if note && colors > 1 { 1. / colors as f32 } else { 0. };
        ini.push(format!("{part}AnimationLength={length:.4}"));
        ini.push(format!("{part}AnimationIsVivid=0"));
        ini.push(format!("{part}AdditionTextureCoordOffsetX=0"));
        ini.push(format!("{part}AdditionTextureCoordOffsetY=0"));
        ini.push(format!("{part}NoteColorTextureCoordSpacingX=0"));
        ini.push(format!("{part}NoteColorTextureCoordSpacingY={next_color}"));
        ini.push(format!("{part}NoteColorCount={colors}"));
        ini.push(format!("{part}NoteColorType=Denominator"))
    }
    ini.extend(
        [
            "DrawHoldHeadForTapsOnSameRow=1",
            "DrawRollHeadForTapsOnSameRow=1",
            "TapHoldRollOnRowMeansHold=1",
            "StartDrawingHoldBodyOffsetFromHead=0",
            match shape {
                Shape::Plain => "StopDrawingHoldBodyOffsetFromTail=0",
                Shape::Deep => "StopDrawingHoldBodyOffsetFromTail=-32",
                Shape::Even => "StopDrawingHoldBodyOffsetFromTail=-64",
            },
            "HoldLetGoGrayPercent=0.25",
            "UseLighting=0",
            "HoldHeadIsAboveWavyParts=1",
            "HoldTailIsAboveWavyParts=1",
            "HoldActiveIsAddLayer=0",
            "FlipHoldBodyWhenReverse=1",
            // without this, downscroll puts the head where the hold ends
            "FlipHeadAndTailWhenReverse=1",
            "TopHoldAnchorWhenReverse=1",
            "",
        ]
        .map(String::from),
    );
    for section in ["GhostArrowDim", "GhostArrowBright"] {
        ini.push(format!("[{section}]"));
        for name in ["None", "HitMine", "AvoidMine", "Miss", "LetGo"] {
            ini.push(format!("{name}Command="))
        }
        for name in ["W5", "W4", "W3", "W2", "W1", "Held"] {
            ini.push(format!(
                "{name}Command=stoptweening;blend,'BlendMode_Add';diffuse,1,1,1,1;zoom,1;linear,0.2;diffusealpha,0"
            ))
        }
        ini.push(String::new())
    }
    ini.push("[ReceptorArrow]".into());
    for name in ["None", "Press", "Lift", "W5", "W4", "W3", "W2", "W1"] {
        ini.push(format!("{name}Command="))
    }
    ini.extend(
        [
            "",
            "[HoldGhostArrow]",
            "HoldingOnCommand=visible,true",
            "HoldingOffCommand=visible,false",
            "RollOnCommand=visible,true",
            "RollOffCommand=visible,false",
            "",
        ]
        .map(String::from),
    );
    ini.join("\n")
}
