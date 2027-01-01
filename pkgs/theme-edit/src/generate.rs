//! Colours from a picture. Accents are picked the way Material You picks
//! them from a wallpaper (material-color-utilities' Score), in Oklab; each
//! becomes a whole palette shaped like a template one (the default preset):
//! same lightness and colourfulness, the picture's hue.

use crate::theme::{Derived, Rgb, contrast, mix};

/// a colour in OkLCh: lightness 0..1, chroma 0..~0.37, hue in degrees
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

fn to_linear(v: u8) -> f64 {
    let v = v as f64 / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(v: f64) -> f64 {
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

pub fn oklab(c: Rgb) -> [f64; 3] {
    let (r, g, b) = (to_linear(c[0]), to_linear(c[1]), to_linear(c[2]));
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

/// linear sRGB, unclamped (outside 0..1 when out of gamut)
fn lab_to_linear([l, a, b]: [f64; 3]) -> [f64; 3] {
    let l_ = (l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let m_ = (l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let s_ = (l - 0.0894841775 * a - 1.2914855480 * b).powi(3);
    [
        4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_,
        -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_,
        -0.0041960863 * l_ - 0.7034186147 * m_ + 1.7076147010 * s_,
    ]
}

pub fn lch(c: Rgb) -> Lch {
    let [l, a, b] = oklab(c);
    Lch {
        l,
        c: a.hypot(b),
        h: b.atan2(a).to_degrees().rem_euclid(360.0),
    }
}

fn lch_lab(x: Lch) -> [f64; 3] {
    let h = x.h.to_radians();
    [x.l, x.c * h.cos(), x.c * h.sin()]
}

fn in_gamut(x: Lch) -> bool {
    lab_to_linear(lch_lab(x))
        .iter()
        .all(|v| (-1e-4..=1.0 + 1e-4).contains(v))
}

/// to sRGB; out of gamut, the chroma is lowered until it fits (keeps
/// lightness and hue)
pub fn rgb(x: Lch) -> Rgb {
    let mut x = Lch {
        l: x.l.clamp(0.0, 1.0),
        c: x.c.max(0.0),
        h: x.h,
    };
    if !in_gamut(x) {
        let (mut lo, mut hi) = (0.0, x.c);
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if in_gamut(Lch { c: mid, ..x }) {
                lo = mid
            } else {
                hi = mid
            }
        }
        x.c = lo;
    }
    let v = lab_to_linear(lch_lab(x));
    let ch = |v: f64| (from_linear(v.clamp(0.0, 1.0)) * 255.0).round() as u8;
    [ch(v[0]), ch(v[1]), ch(v[2])]
}

/// shortest way round from a to b, -180..180
fn hue_diff(a: f64, b: f64) -> f64 {
    (b - a + 540.0).rem_euclid(360.0) - 180.0
}

/// Material's harmonize: turn hue h towards `to` by half the difference,
/// at most 15 degrees
pub fn harmonize(h: f64, to: f64) -> f64 {
    let d = hue_diff(h, to);
    (h + d.signum() * (d.abs() / 2.0).min(15.0)).rem_euclid(360.0)
}

/// a colour cluster from the picture: its colour and share of the pixels
#[derive(Clone, Copy, Debug)]
pub struct Cluster {
    pub lab: [f64; 3],
    pub share: f64,
}

/// k-means in Oklab, seeded k-means++ style (fixed, so the same picture
/// gives the same colours)
pub fn clusters(pixels: &[Rgb], k: usize) -> Vec<Cluster> {
    let labs: Vec<[f64; 3]> = pixels.iter().map(|&p| oklab(p)).collect();
    if labs.is_empty() {
        return Vec::new();
    }
    let d2 = |a: &[f64; 3], b: &[f64; 3]| {
        (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
    };
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut centres = vec![labs[labs.len() / 2]];
    let mut nearest: Vec<f64> = labs.iter().map(|p| d2(p, &centres[0])).collect();
    while centres.len() < k {
        let total: f64 = nearest.iter().sum();
        if total <= 0.0 {
            break;
        }
        let mut target = next() * total;
        let mut pick = labs.len() - 1;
        for (i, d) in nearest.iter().enumerate() {
            target -= d;
            if target <= 0.0 {
                pick = i;
                break;
            }
        }
        let c = labs[pick];
        for (n, p) in nearest.iter_mut().zip(&labs) {
            *n = n.min(d2(p, &c));
        }
        centres.push(c);
    }
    let mut owner = vec![0usize; labs.len()];
    for _ in 0..16 {
        let mut moved = false;
        for (i, p) in labs.iter().enumerate() {
            let best = (0..centres.len())
                .min_by(|&a, &b| d2(p, &centres[a]).total_cmp(&d2(p, &centres[b])))
                .unwrap_or(0);
            if owner[i] != best {
                owner[i] = best;
                moved = true;
            }
        }
        let mut sum = vec![[0.0; 3]; centres.len()];
        let mut count = vec![0usize; centres.len()];
        for (p, &o) in labs.iter().zip(&owner) {
            for j in 0..3 {
                sum[o][j] += p[j];
            }
            count[o] += 1;
        }
        for (c, (s, &n)) in centres.iter_mut().zip(sum.iter().zip(&count)) {
            if n > 0 {
                *c = [s[0] / n as f64, s[1] / n as f64, s[2] / n as f64];
            }
        }
        if !moved {
            break;
        }
    }
    let mut count = vec![0usize; centres.len()];
    for &o in &owner {
        count[o] += 1;
    }
    centres
        .into_iter()
        .zip(count)
        .filter(|(_, n)| *n > 0)
        .map(|(lab, n)| Cluster {
            lab,
            share: n as f64 / labs.len() as f64,
        })
        .collect()
}

// Score's numbers are in HCT chroma; OkLCh chroma times this is close
const HCT_PER_OK: f64 = 300.0;

/// up to `desired` accents, best first, with hues kept apart: Score's
/// filter (chroma under 5, or hues covering 1% or less, dropped), its
/// ranking (70% how much of the picture, 30% how colourful), and its
/// spacing (90 degrees apart if it can, down to 15). Near-black colours are
/// dropped too: their hue is mostly noise.
pub fn accents(clusters: &[Cluster], desired: usize) -> Vec<Lch> {
    let lchs: Vec<(Lch, f64)> = clusters
        .iter()
        .map(|c| {
            let [l, a, b] = c.lab;
            let x = Lch {
                l,
                c: a.hypot(b),
                h: b.atan2(a).to_degrees().rem_euclid(360.0),
            };
            (x, c.share)
        })
        .collect();
    let mut hue_share = [0.0f64; 360];
    for (x, share) in &lchs {
        hue_share[(x.h as usize) % 360] += share;
    }
    // each hue counts the hues within -14..+15 of it
    let mut excited = [0.0f64; 360];
    for (hue, &share) in hue_share.iter().enumerate() {
        for i in -14i32..16 {
            excited[(hue as i32 + i).rem_euclid(360) as usize] += share;
        }
    }
    let mut scored: Vec<(Lch, f64)> = lchs
        .iter()
        .filter_map(|&(x, _)| {
            let chroma = x.c * HCT_PER_OK;
            let share = excited[(x.h.round() as usize) % 360];
            if chroma < 5.0 || share <= 0.01 || x.l < 0.2 {
                return None;
            }
            let weight = if chroma < 48.0 { 0.1 } else { 0.3 };
            Some((x, share * 100.0 * 0.7 + (chroma - 48.0) * weight))
        })
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    for apart in (15..=90).rev() {
        let mut chosen: Vec<Lch> = Vec::new();
        for (x, _) in &scored {
            if chosen
                .iter()
                .all(|c| hue_diff(c.h, x.h).abs() >= apart as f64)
            {
                chosen.push(*x);
            }
            if chosen.len() >= desired {
                return chosen;
            }
        }
        if apart == 15 {
            return chosen;
        }
    }
    Vec::new()
}

/// the picture's pixels, scaled to fit 128x128 (plenty for its colours)
pub fn sample(img: &image::DynamicImage) -> Vec<Rgb> {
    img.thumbnail(128, 128)
        .to_rgb8()
        .pixels()
        .map(|p| p.0)
        .collect()
}

/// which way a colour of the template follows the picture
enum Kind {
    /// takes the accent's hue, keeps its lightness and chroma
    Tint,
    /// the accent itself
    Accent,
    /// keeps its meaning (red stays red): the picture's own version, or
    /// turned a little towards the accent
    Semantic,
}

fn kind(name: &str) -> Option<Kind> {
    match name {
        "bgDark" | "bg" | "bgAlt" | "surface" | "fg" | "fgBright" | "muted" | "onAccent"
        | "selectionFg" => Some(Kind::Tint),
        "accent" => Some(Kind::Accent),
        "red" | "orange" | "yellow" | "green" | "blue" | "magenta" => Some(Kind::Semantic),
        _ => None,
    }
}

/// how much contrast a made palette has
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Contrast {
    /// what the template has (4.5 at most is asked for)
    Theme,
    /// Material's "medium" level: text 11, dim text 4.5, accent 7; ours also
    /// has darker backgrounds (lighter in light), short of black and white
    High,
}

/// the pairs that are checked for contrast, foreground first (the one
/// moved if it falls short), and what High asks for
pub const CHECKED: &[(&str, &str, f32)] = &[
    ("accent", "bg", 7.0),
    ("fg", "bg", 11.0),
    ("fgBright", "bg", 11.0),
    ("muted", "bg", 4.5),
    ("fg", "bgAlt", 11.0),
    ("fgBright", "surface", 7.0),
    ("onAccent", "accent", 7.0),
    ("onAccent", "red", 4.5),
    ("selectionFg", "selectionBg", 7.0),
    ("red", "bg", 7.0),
    ("orange", "bg", 7.0),
    ("yellow", "bg", 7.0),
    ("green", "bg", 7.0),
    ("blue", "bg", 7.0),
    ("magenta", "bg", 7.0),
];

fn is_background(name: &str) -> bool {
    matches!(name, "bgDark" | "bg" | "bgAlt" | "surface")
}

pub fn get(p: &[(String, Rgb)], derived: &[Derived], name: &str) -> Option<Rgb> {
    if let Some((_, c)) = p.iter().find(|(n, _)| n == name) {
        return Some(*c);
    }
    let d = derived.iter().find(|d| d.name == name)?;
    Some(mix(get(p, derived, &d.a)?, get(p, derived, &d.b)?, d.t))
}

/// Every checked pair in `out` gets at least the contrast `level` asks for
/// (compared with `template`), moving the foreground's lightness away from
/// its background.
pub fn enforce(
    out: &mut [(String, Rgb)],
    template: &[(String, Rgb)],
    derived: &[Derived],
    contrast_level: Contrast,
) {
    for &(fg, bg, high) in CHECKED {
        let (Some(tf), Some(tb)) = (get(template, derived, fg), get(template, derived, bg)) else {
            continue;
        };
        let want = match contrast_level {
            Contrast::Theme => contrast(tf, tb).min(4.5),
            Contrast::High => contrast(tf, tb).min(4.5).max(high),
        };
        let (Some(f), Some(b)) = (get(out, derived, fg), get(out, derived, bg)) else {
            continue;
        };
        if contrast(f, b) >= want {
            continue;
        }
        // lighter on a dark background, darker on a light one
        let x = lch(f);
        let up = x.l >= lch(b).l;
        let (mut lo, mut hi) = if up { (x.l, 1.0) } else { (0.0, x.l) };
        for _ in 0..30 {
            let mid = (lo + hi) / 2.0;
            let ok = contrast(rgb(Lch { l: mid, ..x }), b) >= want;
            // keep the lightness nearest the original that passes
            match (up, ok) {
                (true, true) | (false, false) => hi = mid,
                _ => lo = mid,
            }
        }
        let l = if up { hi } else { lo };
        if let Some(e) = out.iter_mut().find(|(n, _)| n == fg) {
            e.1 = rgb(Lch { l, ..x });
        }
    }
}

/// how far apart two colours look (Oklab distance)
pub fn apart(x: Rgb, y: Rgb) -> f64 {
    let (x, y) = (oklab(x), oklab(y));
    ((x[0] - y[0]).powi(2) + (x[1] - y[1]).powi(2) + (x[2] - y[2]).powi(2)).sqrt()
}

/// Material's disliked colours: dark yellow-greens (olive, khaki)
pub fn muddy(x: Lch) -> bool {
    (95.0..=125.0).contains(&x.h) && x.c > 0.05 && x.l < 0.7
}

pub const SEMANTIC: [&str; 6] = ["red", "orange", "yellow", "green", "blue", "magenta"];

/// The picture's own version of a semantic colour, if it has one: clusters
/// with a hue inside the colour's band, covering at least 2.5% of the
/// picture. The band reaches halfway to the neighbouring colours, at most 20°
/// for red, orange and green (errors, warnings, success) and 30° for the rest.
fn from_picture(name: &str, template: &[(String, Rgb)], picture: &[Cluster]) -> Option<(f64, f64)> {
    let hue_of = |n: &str| {
        template
            .iter()
            .find(|(k, _)| k == n)
            .map(|(_, c)| lch(*c).h)
    };
    let h = hue_of(name)?;
    let cap: f64 = if matches!(name, "red" | "orange" | "green") {
        20.0
    } else {
        30.0
    };
    let (mut below, mut above) = (cap, cap);
    for other in SEMANTIC.iter().filter(|&&o| o != name) {
        let Some(o) = hue_of(other) else { continue };
        let d = hue_diff(h, o);
        if d > 0.0 {
            above = above.min(d / 2.0);
        } else {
            below = below.min(-d / 2.0);
        }
    }
    let (mut share, mut sin, mut cos, mut c) = (0.0, 0.0, 0.0, 0.0);
    for x in picture {
        let [l, a, b] = x.lab;
        let xc = a.hypot(b);
        if xc < 0.04 || l < 0.15 {
            continue;
        }
        let xh = b.atan2(a).to_degrees().rem_euclid(360.0);
        let d = hue_diff(h, xh);
        if d > above || -d > below {
            continue;
        }
        share += x.share;
        sin += xh.to_radians().sin() * x.share;
        cos += xh.to_radians().cos() * x.share;
        c += xc * x.share;
    }
    (share >= 0.025).then(|| (sin.atan2(cos).to_degrees().rem_euclid(360.0), c / share))
}

/// a palette like `template` (one variant) around `accent`; with `lift`,
/// a muddy accent is made lighter (Material's fix for disliked colours).
/// Every checked pair gets at least the contrast `contrast` asks for,
/// moving the foreground's lightness away from its background. Red, orange...
/// take the picture's own version when it has one (`from_picture`).
pub fn palette(
    template: &[(String, Rgb)],
    derived: &[Derived],
    accent: Lch,
    picture: &[Cluster],
    lift: bool,
    contrast_level: Contrast,
) -> Vec<(String, Rgb)> {
    let make = |skip: &[&str]| {
        build(
            template,
            derived,
            accent,
            picture,
            lift,
            contrast_level,
            skip,
        )
    };
    let without = make(&SEMANTIC);
    let dist = |p: &[(String, Rgb)], a: &str, b: &str| match (get(p, &[], a), get(p, &[], b)) {
        (Some(x), Some(y)) => apart(x, y),
        _ => f64::INFINITY,
    };
    // a picture's colour that leaves two of them hard to tell apart is not used
    let mut skip: Vec<&str> = Vec::new();
    loop {
        let p = make(&skip);
        let mut close = Vec::new();
        for (i, a) in SEMANTIC.iter().enumerate() {
            for b in &SEMANTIC[i + 1..] {
                if dist(&p, a, b) < dist(&without, a, b).min(0.04) {
                    close.extend([*a, *b].into_iter().filter(|n| !skip.contains(n)));
                }
            }
        }
        if close.is_empty() {
            return p;
        }
        skip.extend(close);
    }
}

fn build(
    template: &[(String, Rgb)],
    derived: &[Derived],
    accent: Lch,
    picture: &[Cluster],
    lift: bool,
    contrast_level: Contrast,
    skip: &[&str],
) -> Vec<(String, Rgb)> {
    let dark = get(template, derived, "bg").is_some_and(|b| lch(b).l < 0.5);
    let mut out: Vec<(String, Rgb)> = template
        .iter()
        .map(|(name, c)| {
            let t = lch(*c);
            let new = match kind(name) {
                Some(Kind::Tint) if contrast_level == Contrast::High && is_background(name) => {
                    let l = if dark {
                        t.l * 0.75
                    } else {
                        1.0 - (1.0 - t.l) * 0.6
                    };
                    Lch {
                        l,
                        h: accent.h,
                        ..t
                    }
                }
                Some(Kind::Tint) => Lch { h: accent.h, ..t },
                Some(Kind::Accent) => {
                    let x = Lch {
                        l: t.l,
                        c: accent.c.clamp(0.1, t.c.max(0.16)),
                        h: accent.h,
                    };
                    if lift && muddy(x) {
                        Lch { l: 0.7, ..x }
                    } else {
                        x
                    }
                }
                Some(Kind::Semantic) => match from_picture(name, template, picture)
                    .filter(|_| !skip.contains(&name.as_str()))
                {
                    Some((h, c)) => Lch {
                        l: t.l,
                        // dull picture colours still read as red, green...
                        c: c.clamp(t.c * 0.75, t.c.max(0.16)),
                        h,
                    },
                    None => Lch {
                        h: harmonize(t.h, accent.h),
                        ..t
                    },
                },
                None => return (name.clone(), *c),
            };
            (name.clone(), rgb(new))
        })
        .collect();

    enforce(&mut out, template, derived, contrast_level);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        for c in [
            [0, 0, 0],
            [255, 255, 255],
            [200, 111, 66],
            [43, 32, 26],
            [12, 200, 90],
        ] {
            let back = rgb(lch(c));
            for i in 0..3 {
                assert!(
                    (back[i] as i32 - c[i] as i32).abs() <= 1,
                    "{c:?} -> {back:?}"
                );
            }
        }
    }

    #[test]
    fn harmonize_like_material() {
        // 40 degrees apart: turned 15 (the most)
        assert!((harmonize(20.0, 60.0) - 35.0).abs() < 1e-9);
        // 10 apart: half way
        assert!((harmonize(20.0, 30.0) - 25.0).abs() < 1e-9);
        // round the wrap, the short way
        assert!((harmonize(350.0, 10.0) - 0.0).abs() < 1e-9);
    }

    #[test]
    fn lift_only_muddy() {
        let t = vec![
            ("bg".to_string(), [43, 32, 26]),
            ("accent".to_string(), [200, 111, 66]),
        ];
        let olive = Lch {
            l: 0.5,
            c: 0.12,
            h: 110.0,
        };
        let kept = palette(&t, &[], olive, &[], false, Contrast::Theme);
        let lifted = palette(&t, &[], olive, &[], true, Contrast::Theme);
        assert!(lch(lifted[1].1).l > lch(kept[1].1).l + 0.05);
        let blue = Lch {
            l: 0.5,
            c: 0.12,
            h: 250.0,
        };
        assert_eq!(
            palette(&t, &[], blue, &[], false, Contrast::Theme),
            palette(&t, &[], blue, &[], true, Contrast::Theme)
        );
    }

    #[test]
    fn grey_gives_no_accent() {
        let px: Vec<Rgb> = (0..4096).map(|i| [(i % 256) as u8; 3]).collect();
        assert!(accents(&clusters(&px, 32), 4).is_empty());
    }

    #[test]
    fn two_colours_two_accents_far_apart() {
        let mut px = vec![[30, 60, 200]; 3000];
        px.extend(vec![[220, 120, 20]; 1000]);
        px.extend(vec![[20, 20, 20]; 4000]);
        let a = accents(&clusters(&px, 32), 4);
        assert_eq!(a.len(), 2, "{a:?}");
        // the blue covers more, so it comes first
        assert!(hue_diff(a[0].h, lch([30, 60, 200]).h).abs() < 3.0);
        assert!(hue_diff(a[1].h, lch([220, 120, 20]).h).abs() < 3.0);
    }

    #[test]
    fn a_speck_is_not_an_accent() {
        // 0.5% of the picture: Score drops hues covering 1% or less
        let mut px = vec![[40, 40, 44]; 9950];
        px.extend(vec![[250, 20, 20]; 50]);
        assert!(accents(&clusters(&px, 32), 4).is_empty());
    }

    fn cluster(l: f64, c: f64, h: f64, share: f64) -> Cluster {
        let h = h.to_radians();
        Cluster {
            lab: [l, c * h.cos(), c * h.sin()],
            share,
        }
    }

    #[test]
    fn colours_from_the_picture() {
        let t: Vec<(String, Rgb)> = [
            ("red", [229, 107, 85]),
            ("orange", [225, 130, 69]),
            ("yellow", [191, 171, 54]),
            ("green", [153, 176, 95]),
            ("blue", [148, 159, 180]),
            ("magenta", [210, 97, 165]),
        ]
        .iter()
        .map(|&(n, c)| (n.to_string(), c))
        .collect();
        let hue = |n: &str, pic: &[Cluster]| from_picture(n, &t, pic).map(|(h, _)| h);
        // a teal-blue sky 20° from the default blue is used for blue
        let sky = [cluster(0.6, 0.1, 243.0, 0.3)];
        assert!((hue("blue", &sky).unwrap() - 243.0).abs() < 0.01);
        // too small a part of the picture
        assert_eq!(hue("blue", &[cluster(0.6, 0.1, 243.0, 0.02)]), None);
        // too grey
        assert_eq!(hue("blue", &[cluster(0.6, 0.03, 243.0, 0.5)]), None);
        // an orange picture can't turn red into orange
        let warm = [cluster(0.7, 0.15, 48.0, 0.5)];
        assert_eq!(hue("red", &warm), None);
        assert!(hue("orange", &warm).is_some());
        // nothing near: the 15° turn towards the accent is used instead
        let p = palette(
            &t,
            &[],
            Lch {
                l: 0.6,
                c: 0.1,
                h: 200.0,
            },
            &sky,
            false,
            Contrast::Theme,
        );
        let red = lch(get(&p, &[], "red").unwrap());
        assert!((red.h - 46.9).abs() < 1.0, "{}", red.h);
        let blue = lch(get(&p, &[], "blue").unwrap());
        assert!((blue.h - 243.0).abs() < 1.0 && blue.c > 0.09, "{blue:?}");
    }

    #[test]
    fn never_harder_to_tell_apart() {
        let t: Vec<(String, Rgb)> = [
            ("bg", [36, 34, 28]),
            ("red", [172, 58, 38]),
            ("orange", [163, 79, 20]),
            ("yellow", [122, 108, 12]),
            ("green", [79, 110, 28]),
            ("blue", [69, 90, 128]),
            ("magenta", [152, 56, 116]),
        ]
        .iter()
        .map(|&(n, c)| (n.to_string(), c))
        .collect();
        let d = |p: &[(String, Rgb)], a: &str, b: &str| {
            let (x, y) = (
                oklab(get(p, &[], a).unwrap()),
                oklab(get(p, &[], b).unwrap()),
            );
            ((x[0] - y[0]).powi(2) + (x[1] - y[1]).powi(2) + (x[2] - y[2]).powi(2)).sqrt()
        };
        let a = Lch {
            l: 0.6,
            c: 0.1,
            h: 100.0,
        };
        // pictures with colours on the edges between neighbours
        for h in (0..360).step_by(5) {
            let pic = [
                cluster(0.6, 0.12, h as f64, 0.2),
                cluster(0.6, 0.12, h as f64 + 7.0, 0.2),
            ];
            for level in [Contrast::Theme, Contrast::High] {
                let before = palette(&t, &[], a, &[], false, level);
                let p = palette(&t, &[], a, &pic, false, level);
                for (i, x) in SEMANTIC.iter().enumerate() {
                    for y in &SEMANTIC[i + 1..] {
                        let want = d(&before, x, y).min(0.04);
                        assert!(d(&p, x, y) >= want - 1e-9, "{h} {level:?} {x} {y}");
                    }
                }
            }
        }
    }

    #[test]
    fn contrast_kept() {
        let t = |n: &str, c: Rgb| (n.to_string(), c);
        let template = vec![
            t("bg", [43, 32, 26]),
            t("bgAlt", [53, 36, 28]),
            t("surface", [71, 60, 49]),
            t("fg", [212, 169, 123]),
            t("fgBright", [237, 224, 200]),
            t("muted", [141, 116, 74]),
            t("accent", [200, 111, 66]),
            t("onAccent", [36, 34, 28]),
            t("red", [229, 107, 85]),
            t("blue", [148, 159, 180]),
        ];
        let light = vec![
            t("bg", [244, 238, 224]),
            t("bgAlt", [251, 248, 240]),
            t("surface", [221, 208, 181]),
            t("fg", [74, 59, 40]),
            t("fgBright", [42, 32, 23]),
            t("muted", [118, 99, 74]),
            t("accent", [156, 90, 8]),
            t("onAccent", [251, 248, 240]),
            t("red", [172, 58, 38]),
            t("blue", [69, 90, 128]),
        ];
        for template in [&template, &light] {
            for level in [Contrast::Theme, Contrast::High] {
                for h in (0..360).step_by(15) {
                    let a = Lch {
                        l: 0.5,
                        c: 0.2,
                        h: h as f64,
                    };
                    let p = palette(template, &[], a, &[], h % 2 == 0, level);
                    for &(fg, bg, high) in CHECKED {
                        let (Some(tf), Some(tb)) = (get(template, &[], fg), get(template, &[], bg))
                        else {
                            continue;
                        };
                        let mut want = contrast(tf, tb).min(4.5);
                        if level == Contrast::High {
                            want = want.max(high);
                        }
                        let got = contrast(get(&p, &[], fg).unwrap(), get(&p, &[], bg).unwrap());
                        assert!(
                            got >= want - 0.01,
                            "{level:?} hue {h}: {fg} on {bg} {got} < {want}"
                        );
                    }
                }
            }
        }
    }
}
