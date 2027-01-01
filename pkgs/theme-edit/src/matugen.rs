//! Palettes the way matugen makes them (Material You, tonal spot), with the
//! same library: the same picture gives the same colours as `matugen image`.

use crate::generate::{self, Contrast, SEMANTIC};
use crate::theme::{Derived, Rgb};
use material_colors::{
    blend::harmonize,
    color::Argb,
    dynamic_color::{DynamicScheme, MaterialDynamicColors as M, Variant},
    hct::Cam16,
    quantize::{Quantizer, QuantizerCelebi},
    score::Score,
};

fn argb(c: Rgb) -> Argb {
    Argb::new(255, c[0], c[1], c[2])
}

pub fn rgb(a: Argb) -> Rgb {
    [a.red, a.green, a.blue]
}

/// up to four source colours, ranked as `matugen image` ranks them
pub fn seeds(img: &image::DynamicImage) -> Vec<Argb> {
    // shrunk before converting: no full-size copy of the picture
    let small = img
        .resize_exact(112, 112, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let pixels: Vec<Argb> = small
        .pixels()
        .filter(|p| p.0[3] == 255)
        .map(|p| argb([p.0[0], p.0[1], p.0[2]]))
        .collect();
    let mut q = QuantizerCelebi::quantize(&pixels, 128);
    q.color_to_count
        .retain(|&a, _| Cam16::from(a).chroma >= 5.0);
    if q.color_to_count.is_empty() {
        return Vec::new();
    }
    Score::score(&q.color_to_count, None, None, None)
}

fn level(c: Contrast) -> Option<f64> {
    match c {
        Contrast::Theme => None,
        // Material's medium contrast (matugen --contrast 0.5)
        Contrast::High => Some(0.5),
    }
}

/// a palette like `template` (one variant) from `seed`. Red is Material's
/// error colour; orange to magenta are matugen's custom colours (your
/// template's, blended towards the seed), unblended where blending makes two
/// of them hard to tell apart.
pub fn palette(
    template: &[(String, Rgb)],
    derived: &[Derived],
    seed: Argb,
    contrast_level: Contrast,
) -> Vec<(String, Rgb)> {
    let dark = generate::get(template, derived, "bg").is_some_and(|b| generate::lch(b).l < 0.5);
    let scheme =
        |c: Argb| DynamicScheme::by_variant(c, &Variant::TonalSpot, dark, level(contrast_level));
    let s = scheme(seed);
    let custom = |c: Rgb, blend: bool| {
        let c = if blend {
            harmonize(argb(c), seed)
        } else {
            argb(c)
        };
        rgb(M::primary().get_argb(&scheme(c)))
    };
    let semantic = |skip: &[&str]| -> Vec<(&str, Rgb)> {
        SEMANTIC
            .iter()
            .filter_map(|&n| {
                let t = generate::get(template, &[], n)?;
                let c = if n == "red" {
                    rgb(M::error().get_argb(&s))
                } else {
                    custom(t, !skip.contains(&n))
                };
                Some((n, c))
            })
            .collect()
    };
    let unblended = semantic(&SEMANTIC);
    let near = |p: &[(&str, Rgb)], a: &str, b: &str| {
        let f = |n| p.iter().find(|(k, _)| *k == n).map(|(_, c)| *c);
        match (f(a), f(b)) {
            (Some(x), Some(y)) => generate::apart(x, y),
            _ => f64::INFINITY,
        }
    };
    let mut skip: Vec<&str> = Vec::new();
    let sem = loop {
        let p = semantic(&skip);
        let mut close = Vec::new();
        for (i, a) in SEMANTIC.iter().enumerate() {
            for b in &SEMANTIC[i + 1..] {
                if near(&p, a, b) < near(&unblended, a, b).min(0.04) {
                    close.extend(
                        [*a, *b]
                            .into_iter()
                            .filter(|n| *n != "red" && !skip.contains(n)),
                    );
                }
            }
        }
        if close.is_empty() {
            break p;
        }
        skip.extend(close);
    };

    let role = |name: &str| -> Option<Rgb> {
        let mut a = match name {
            "bgDark" => M::surface_container_lowest(),
            "bg" => M::surface(),
            "bgAlt" => M::surface_container(),
            "surface" => M::surface_container_highest(),
            "fg" | "fgBright" => M::on_surface(),
            "muted" => M::outline(),
            "accent" => M::primary(),
            "onAccent" => M::on_primary(),
            _ => return sem.iter().find(|(k, _)| *k == name).map(|(_, c)| *c),
        };
        Some(rgb(a.get_argb(&s)))
    };
    let mut out: Vec<(String, Rgb)> = template
        .iter()
        .map(|(n, c)| (n.clone(), role(n).unwrap_or(*c)))
        .collect();
    // text on the selection: whichever of the two reads better on it
    if let Some(bg) = generate::get(&out, derived, "selectionBg") {
        let pick = [M::on_surface(), M::on_primary()]
            .map(|mut r| rgb(r.get_argb(&s)))
            .into_iter()
            .max_by(|&a, &b| {
                crate::theme::contrast(a, bg).total_cmp(&crate::theme::contrast(b, bg))
            });
        if let (Some(pick), Some(e)) = (pick, out.iter_mut().find(|(n, _)| n == "selectionFg")) {
            e.1 = pick;
        }
    }
    generate::enforce(&mut out, template, derived, contrast_level);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copper_dark() -> Vec<(String, Rgb)> {
        [
            ("bgDark", "1d1916"),
            ("bg", "2b201a"),
            ("bgAlt", "35241c"),
            ("surface", "473c31"),
            ("fg", "d4a97b"),
            ("fgBright", "ede0c8"),
            ("muted", "8d744a"),
            ("accent", "c86f42"),
            ("onAccent", "24221c"),
            ("selectionFg", "ede0c8"),
            ("red", "e56b55"),
            ("orange", "e18245"),
            ("yellow", "bfab36"),
            ("green", "99b05f"),
            ("blue", "949fb4"),
            ("magenta", "d261a5"),
        ]
        .iter()
        .map(|(n, h)| (n.to_string(), crate::theme::parse_hex(h).unwrap()))
        .collect()
    }

    fn hex(p: &[(String, Rgb)], n: &str) -> String {
        let c = generate::get(p, &[], n).unwrap();
        format!("{:02x}{:02x}{:02x}", c[0], c[1], c[2])
    }

    // matugen 4.2.0: `matugen image cherry.png -m dark --source-color-index 0`
    // (+ `--contrast 0.5`, + custom_colors blue = "#949fb4", blend = true)
    #[test]
    fn same_as_matugen() {
        let seed = argb([0xe1, 0x5f, 0x74]);
        let p = palette(&copper_dark(), &[], seed, Contrast::Theme);
        assert_eq!(hex(&p, "accent"), "ffb2ba");
        assert_eq!(hex(&p, "bg"), "1a1112");
        assert_eq!(hex(&p, "fgBright"), "f0dedf");
        assert_eq!(hex(&p, "red"), "ffb4ab");
        assert_eq!(hex(&p, "blue"), "b7c4ff");
        let p = palette(&copper_dark(), &[], seed, Contrast::High);
        assert_eq!(hex(&p, "accent"), "ffd1d5");
        assert_eq!(hex(&p, "fgBright"), "ffffff");
    }

    #[test]
    fn blending_never_makes_them_alike() {
        let t = copper_dark();
        for h in (0..360).step_by(10) {
            let seed = argb(generate::rgb(generate::Lch {
                l: 0.6,
                c: 0.12,
                h: h as f64,
            }));
            for lv in [Contrast::Theme, Contrast::High] {
                let p = palette(&t, &[], seed, lv);
                for (i, a) in SEMANTIC.iter().enumerate() {
                    for b in &SEMANTIC[i + 1..] {
                        let d = generate::apart(
                            generate::get(&p, &[], a).unwrap(),
                            generate::get(&p, &[], b).unwrap(),
                        );
                        // how far apart they are unblended
                        let s =
                            DynamicScheme::by_variant(seed, &Variant::TonalSpot, true, level(lv));
                        let one = |n: &str| {
                            if n == "red" {
                                rgb(M::error().get_argb(&s))
                            } else {
                                let c = generate::get(&t, &[], n).unwrap();
                                rgb(M::primary().get_argb(&DynamicScheme::by_variant(
                                    argb(c),
                                    &Variant::TonalSpot,
                                    true,
                                    level(lv),
                                )))
                            }
                        };
                        let want = generate::apart(one(a), one(b)).min(0.04);
                        assert!(
                            d >= want - 0.005,
                            "seed hue {h} {lv:?}: {a} {b} {d} < {want}"
                        );
                    }
                }
            }
        }
    }
}
