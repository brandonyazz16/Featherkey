//! Who sings. Only the poses the game uses are kept, small and in one picture.
use featherkey::{
    cast::{list, num, plain, word, POSES},
    import::{ext, stem, text, Item},
};
use serde_json::{json, Value};
use std::{collections::HashMap, io::Cursor, sync::Arc};

/// No pose needs more pictures than this.
const MOST: usize = 10;
/// How tall someone is on the picture we keep.
const TALL: f64 = 560.;

type Pic = image::RgbaImage;

/// One picture on a sheet, and where it goes in the frame it stands in.
#[derive(Clone)]
pub(crate) struct Cut {
    pub name: String,
    pub at: [f64; 4],
    /// From the corner of the frame, and how big the frame is.
    pub inside: [f64; 4],
}

pub(crate) fn cuts(xml: &str) -> Vec<Cut> {
    let mut o = vec![];
    for t in xml.split("<SubTexture").skip(1) {
        let t = t.split('>').next().unwrap_or("");
        let get = |k: &str| {
            let i = t.find(&format!(" {k}=\""))? + k.len() + 3;
            t[i..].split('"').next()
        };
        let n = |k: &str| get(k).and_then(|x| x.parse::<f64>().ok());
        if get("rotated") == Some("true") {
            continue;
        }
        let (Some(name), Some(x), Some(y), Some(w), Some(h)) = (get("name"), n("x"), n("y"), n("width"), n("height"))
        else {
            continue;
        };
        o.push(Cut {
            name: name.replace("&amp;", "&"),
            at: [x, y, w, h],
            inside: [
                -n("frameX").unwrap_or(0.),
                -n("frameY").unwrap_or(0.),
                n("frameWidth").unwrap_or(w),
                n("frameHeight").unwrap_or(h),
            ],
        })
    }
    // "left0002" comes before "left0010"
    o.sort_by_cached_key(|c| {
        let s = c.name.trim_end_matches(|x: char| x.is_ascii_digit());
        (s.to_string(), c.name[s.len()..].parse::<u64>().unwrap_or(0))
    });
    o
}

/// One pose the way a mod describes it.
struct Move {
    pose: usize,
    starts: String,
    only: Vec<usize>,
    fps: f64,
    off: [f64; 2],
}

/// Everything a mod says about someone.
struct Plan {
    sheets: Vec<String>,
    moves: Vec<Move>,
    flip: bool,
    scale: f64,
    /// Made for the side of the player.
    yours: bool,
}

fn pose_of(name: &str) -> Option<usize> {
    match name {
        // some sway to one side and then to the other
        "danceLeft" => Some(0),
        _ => POSES.iter().position(|p| *p == name),
    }
}

fn numbers(v: &Value) -> Vec<usize> {
    list(v).iter().map(|x| num(x) as usize).collect()
}

/// Psych's file, and those of the base game and Kade, which are close enough to it.
fn from_json(v: &Value) -> Option<Plan> {
    let image = [&v["image"], &v["assetPath"], &v["asset"]]
        .into_iter()
        .map(word)
        .find(|x| !x.is_empty())?;
    let mut moves = vec![];
    for a in list(&v["animations"]) {
        let psych = !a["anim"].is_null();
        let (name, starts) = if psych {
            (word(&a["anim"]), word(&a["name"]))
        } else {
            (word(&a["name"]), word(&a["prefix"]))
        };
        let Some(pose) = pose_of(name) else { continue };
        let i = if a["indices"].is_array() {
            &a["indices"]
        } else {
            &a["frameIndices"]
        };
        moves.push(Move {
            pose,
            starts: starts.into(),
            only: numbers(i),
            fps: Some(num(&a["fps"])).filter(|x| *x > 0.).unwrap_or(24.),
            off: [num(&a["offsets"][0]), num(&a["offsets"][1])],
        })
    }
    let flip = v["flip_x"] == true || v["flipX"] == true;
    Some(Plan {
        sheets: image
            .split(',')
            .map(|s| s.trim().rsplit(':').next().unwrap_or("").to_string())
            .collect(),
        moves,
        flip,
        scale: Some(num(&v["scale"])).filter(|x| *x > 0.).unwrap_or(1.),
        yours: false,
    })
}

/// Codename's file.
fn from_xml(t: &str, name: &str) -> Option<Plan> {
    let i = t.find("<character")?;
    let get = |t: &str, k: &str| -> Option<String> {
        let i = t.find(&format!(" {k}=\""))? + k.len() + 3;
        Some(t[i..].split('"').next()?.replace("&amp;", "&"))
    };
    let head = t[i..].split('>').next()?;
    let mut moves = vec![];
    for a in t[i..].split("<anim").skip(1) {
        let a = a.split('>').next().unwrap_or("");
        let Some(pose) = get(a, "name").and_then(|n| pose_of(&n)) else {
            continue;
        };
        let n = |k: &str| get(a, k).and_then(|x| x.parse::<f64>().ok());
        // "0,1,2" or "0..5"
        let mut only = vec![];
        for x in get(a, "indices").unwrap_or_default().split(',') {
            match x.split_once("..") {
                Some((a, b)) => {
                    if let (Ok(a), Ok(b)) = (a.trim().parse::<usize>(), b.trim().parse::<usize>()) {
                        only.extend((a..=b).take(200))
                    }
                }
                None => only.extend(x.trim().parse::<usize>()),
            }
        }
        moves.push(Move {
            pose,
            starts: get(a, "anim").unwrap_or_default(),
            only,
            fps: n("fps").filter(|x| *x > 0.).unwrap_or(24.),
            off: [n("x").unwrap_or(0.), n("y").unwrap_or(0.)],
        })
    }
    Some(Plan {
        sheets: vec![format!("characters/{}", get(head, "sprite").unwrap_or(name.into()))],
        moves,
        flip: get(head, "flipX").as_deref() == Some("true"),
        scale: get(head, "scale").and_then(|x| x.parse().ok()).unwrap_or(1.),
        yours: get(head, "isPlayer").as_deref() == Some("true"),
    })
}

/// Older mods have all of this inside their .exe. The names on the sheet say enough most of the time.
fn guess(l: &[Cut]) -> Vec<Move> {
    let mut names: Vec<&str> = l
        .iter()
        .map(|c| c.name.trim_end_matches(|x: char| x.is_ascii_digit()))
        .collect();
    names.dedup();
    let find = |words: &[&str], miss: bool| {
        names
            .iter()
            .filter(|n| {
                let n = n.to_lowercase();
                words.iter().any(|w| n.contains(w))
                    && n.contains("miss") == miss
                    && !["shak", "dead", "dies", "retry", "alt", "hey", "scared", "hold"]
                        .iter()
                        .any(|w| n.contains(w))
            })
            // the plainest name
            .min_by_key(|n| n.len())
            .map(|n| n.to_string())
    };
    let mut o = vec![];
    let mut add = |pose: usize, starts: Option<String>| {
        if let Some(starts) = starts {
            o.push(Move {
                pose,
                starts,
                only: vec![],
                fps: 24.,
                off: [0.; 2],
            })
        }
    };
    add(0, find(&["idle", "dance", "dancing"], false));
    for (i, w) in ["left", "down", "up", "right"].into_iter().enumerate() {
        add(i + 1, find(&[w], false));
        add(i + 5, find(&[w], true))
    }
    o
}

/// The files of a mod, for looking someone up.
pub struct Wings<'a> {
    list: &'a [Item],
    /// Files that say how someone moves, and sheets with someone on them, both by name.
    plans: HashMap<String, Vec<usize>>,
    sheets: HashMap<String, Vec<usize>>,
    done: HashMap<(usize, bool), Option<Arc<Item>>>,
}

/// Whether a file can be about someone who sings.
pub fn is_part(p: &str) -> bool {
    let l = p.to_lowercase();
    // older mods put them anywhere between their pictures
    let there = l.contains("images/")
        && matches!(ext(p).as_str(), "png" | "xml")
        && !["note", "menu", "icon", "splash", "alphabet", "logo", "combo", "ui/"]
            .iter()
            .any(|x| l.contains(x));
    let named = matches!(ext(p).as_str(), "png" | "xml" | "json")
        && l.contains("characters/")
        && !["menucharacters", "dialogue", "/weeks/", "/icons/"]
            .iter()
            .any(|x| l.contains(x));
    there || named
}

impl<'a> Wings<'a> {
    pub fn new(list: &'a [Item]) -> Self {
        let (mut plans, mut sheets) = (HashMap::<_, Vec<_>>::new(), HashMap::<_, Vec<_>>::new());
        for (i, f) in list.iter().enumerate().filter(|f| is_part(&f.1.path)) {
            let p = f.path.to_lowercase();
            let name = stem(&p);
            if p.contains("images/") {
                if ext(&p) == "xml" {
                    sheets.entry(name).or_default().push(i)
                }
            } else if ext(&p) != "png" {
                plans.entry(name).or_default().push(i)
            }
        }
        Wings {
            list,
            plans,
            sheets,
            done: HashMap::new(),
        }
    }

    /// The one closest to a file, when a few have the same name.
    fn near(&self, l: Option<&Vec<usize>>, to: &str) -> Option<usize> {
        l?.iter().copied().max_by_key(|&i| {
            let same = self.list[i].path.split('/').zip(to.split('/'));
            same.take_while(|x| x.0 == x.1).count()
        })
    }

    fn sheet(&self, name: &str, to: &str) -> Option<usize> {
        let name = name.rsplit('/').next()?.to_lowercase();
        self.near(self.sheets.get(&name), to)
    }

    /// Sheets with a name like that, the plainest first.
    fn like(&self, who: &str, to: &str) -> Vec<usize> {
        let first = plain(who.split('-').next().unwrap_or(""));
        let first = if first == "bf" { "boyfriend".into() } else { first };
        if first.len() < 3 {
            return vec![];
        }
        let mut l: Vec<&String> = self.sheets.keys().filter(|k| plain(k).contains(&first)).collect();
        l.sort_by_key(|k| (k.len(), k.to_string()));
        l.into_iter()
            .take(4)
            .filter_map(|k| self.near(self.sheets.get(k), to))
            .collect()
    }

    fn open(&self, xml: usize) -> Option<(Vec<Cut>, Pic)> {
        let f = &self.list[xml];
        let l = cuts(&text(&f.bytes().ok()?));
        if l.is_empty() {
            return None;
        }
        let png = format!("{}png", &f.path[..f.path.len() - 3]);
        let p = self.list.iter().find(|x| x.path.eq_ignore_ascii_case(&png))?;
        Some((l, image::load_from_memory(&p.bytes().ok()?).ok()?.into_rgba8()))
    }

    /// Someone, ready to be kept. If the mod doesn't have them it is only the name, and another mod may.
    pub fn who(&mut self, name: &str, yours: bool, chart: &str) -> Option<Arc<Item>> {
        if name.is_empty() {
            return None;
        }
        let plan = self.near(self.plans.get(&name.to_lowercase()), chart);
        let like = self.like(name, chart);
        let at = plan.or(like.first().copied());
        let only_name = || {
            Arc::new(Item::new(
                String::new(),
                json!({ "name": name }).to_string().into_bytes(),
            ))
        };
        let Some(at) = at else { return Some(only_name()) };
        if let Some(x) = self.done.get(&(at, yours)) {
            return x.clone();
        }
        let made = plan
            .and_then(|i| self.planned(i, name, yours, chart))
            .or_else(|| {
                like.iter().find_map(|i| {
                    let (l, pic) = self.open(*i)?;
                    let plan = Plan {
                        sheets: vec![],
                        moves: guess(&l),
                        flip: false,
                        scale: 1.,
                        yours,
                    };
                    // most look right on their sheets, these look left
                    let left = ["bf", "pico", "tankman"].iter().any(|x| plain(name).starts_with(x));
                    let flip = yours != left;
                    keep(name, &plan, &[(l, pic)], flip, flip, false)
                })
            })
            .map(|b| Arc::new(Item::new(String::new(), b)))
            .unwrap_or_else(only_name);
        self.done.insert((at, yours), Some(made.clone()));
        Some(made)
    }

    fn planned(&self, i: usize, name: &str, yours: bool, chart: &str) -> Option<Vec<u8>> {
        let f = &self.list[i];
        let t = text(&f.bytes().ok()?);
        let xml = ext(&f.path) == "xml";
        let plan = if xml {
            from_xml(&t, name)?
        } else {
            from_json(&serde_json::from_str(&t).ok()?)?
        };
        let sheets: Vec<_> = plan
            .sheets
            .iter()
            .filter_map(|s| self.open(self.sheet(s, chart)?))
            .collect();
        let swap = xml && yours != plan.yours;
        keep(name, &plan, &sheets, plan.flip != yours, swap, true)
    }
}

/// Puts the poses that are used here on one small picture. `flip` is how they are drawn, `swap` trades left for right.
fn keep(name: &str, plan: &Plan, sheets: &[(Vec<Cut>, Pic)], flip: bool, swap: bool, exact: bool) -> Option<Vec<u8>> {
    /// A frame of a pose: which cut of which sheet, and where it goes.
    struct Frame {
        cut: usize,
        at: [f64; 4],
    }
    let mut used: Vec<(usize, [u32; 4])> = vec![];
    let mut poses: Vec<(usize, f64, Vec<Frame>)> = vec![];
    for m in &plan.moves {
        if m.starts.is_empty() || poses.iter().any(|p| p.0 == m.pose) {
            continue;
        }
        let Some((s, l)) = sheets.iter().enumerate().find_map(|(s, (l, _))| {
            let is = |c: &&Cut| {
                // "left" is not "left miss" when all we have is names
                c.name.starts_with(&m.starts) && (exact || c.name[m.starts.len()..].bytes().all(|b| b.is_ascii_digit()))
            };
            let l: Vec<&Cut> = l.iter().filter(is).collect();
            (!l.is_empty()).then_some((s, l))
        }) else {
            continue;
        };
        let mut l: Vec<&Cut> = if m.only.is_empty() {
            l
        } else {
            m.only.iter().filter_map(|i| l.get(*i).copied()).collect()
        };
        let mut fps = m.fps;
        if l.len() > MOST {
            let n = l.len();
            l = (0..MOST).map(|i| l[i * n / MOST]).collect();
            fps *= MOST as f64 / n as f64
        }
        let (pic_w, pic_h) = (sheets[s].1.width() as f64, sheets[s].1.height() as f64);
        let mut frames = vec![];
        for c in l {
            let [x, y, w, h] = c.at;
            if x < 0. || y < 0. || w < 1. || h < 1. || x + w > pic_w || y + h > pic_h {
                continue;
            }
            let key = (s, [x as u32, y as u32, w as u32, h as u32]);
            let cut = used.iter().position(|u| *u == key).unwrap_or_else(|| {
                used.push(key);
                used.len() - 1
            });
            let [ix, iy, fw, fh] = c.inside;
            let ix = if flip { fw - ix - w } else { ix };
            let at = if exact {
                [ix * plan.scale - m.off[0], iy * plan.scale - m.off[1]]
            } else {
                // nothing says where a pose goes, so everyone keeps their feet in one place
                [ix - fw / 2., iy - fh]
            };
            frames.push(Frame {
                cut,
                at: [at[0], at[1], w * plan.scale, h * plan.scale],
            })
        }
        if !frames.is_empty() {
            poses.push((m.pose, fps, frames))
        }
    }
    let idle = &poses.iter().find(|p| p.0 == 0)?.2;
    if poses.len() < 3 {
        return None;
    }
    let low = |i: usize| idle.iter().map(|f| f.at[i]).fold(f64::MAX, f64::min);
    let high = |i: usize| idle.iter().map(|f| f.at[i] + f.at[i + 2]).fold(f64::MIN, f64::max);
    let body = [low(0), low(1), high(0) - low(0), high(1) - low(1)];
    // smaller, side by side in rows, the tallest first
    let z = (TALL / (body[3] / plan.scale).max(1.)).min(1.);
    let small: Vec<Pic> = used.iter().map(|(s, r)| shrink(&sheets[*s].1, *r, z)).collect();
    let mut order: Vec<usize> = (0..small.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(small[i].height()));
    let wide = small.iter().map(|p| p.width() + 2).max()?.max(2048);
    let (mut x, mut y, mut row) = (0, 0, 0);
    let mut spots = vec![(0, 0); small.len()];
    for i in order {
        let (w, h) = small[i].dimensions();
        if x + w + 2 > wide {
            (x, y, row) = (0, y + row, 0)
        }
        spots[i] = (x, y);
        x += w + 2;
        row = row.max(h + 2)
    }
    let tall = y + row;
    if tall > 8192 || wide > 8192 {
        return None;
    }
    let mut sheet = Pic::new(wide, tall);
    for (p, (x, y)) in small.iter().zip(&spots) {
        image::imageops::replace(&mut sheet, p, *x as i64, *y as i64)
    }
    let mut all = serde_json::Map::new();
    for (pose, fps, frames) in poses {
        // whoever stands on the other side than they were made for points the other way
        let pose = match pose {
            1 | 5 if swap => pose + 3,
            4 | 8 if swap => pose - 3,
            x => x,
        };
        let l: Vec<Value> = frames
            .iter()
            .map(|f| {
                let ((x, y), (w, h)) = (spots[f.cut], small[f.cut].dimensions());
                json!([x, y, w, h, f.at[0], f.at[1], f.at[2], f.at[3]])
            })
            .collect();
        all.insert(pose.to_string(), json!({ "fps": fps, "frames": l }));
    }
    let head = json!({ "name": name, "flip": flip, "body": body, "poses": all });
    let mut o = head.to_string().into_bytes();
    o.push(b'\n');
    let mut png = Cursor::new(vec![]);
    sheet.write_to(&mut png, image::ImageFormat::Png).ok()?;
    o.extend(png.into_inner());
    Some(o)
}

/// Cuts a part out and makes it smaller. See-through parts don't darken the edges.
fn shrink(p: &Pic, [x, y, w, h]: [u32; 4], z: f64) -> Pic {
    let mut c = image::imageops::crop_imm(p, x, y, w, h).to_image();
    if z >= 1. {
        return c;
    }
    for q in c.pixels_mut() {
        for i in 0..3 {
            q[i] = (q[i] as u32 * q[3] as u32 / 255) as u8
        }
    }
    let to = |n: u32| ((n as f64 * z).round() as u32).max(1);
    let mut c = image::imageops::resize(&c, to(w), to(h), image::imageops::FilterType::Triangle);
    for q in c.pixels_mut().filter(|q| q[3] > 0) {
        for i in 0..3 {
            q[i] = (q[i] as u32 * 255 / q[3] as u32).min(255) as u8
        }
    }
    c
}
