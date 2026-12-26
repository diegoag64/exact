//! A run-time dial's formula (LLP 1172.020 E3): its canonical text and the
//! colour at a value.

use exact_color::dial::{resolved, Formula, Hue};

const LOBE: Formula = Formula {
    l: 0.54,
    a: 1.0,
    c0: 0.11,
    c1: 0.1,
    peak: 295.0,
    n: 3,
    hue: Hue::Own(0.0),
};
const PLAIN: Formula = Formula {
    c1: 0.0,
    peak: 0.0,
    n: 1,
    ..LOBE
};

/// Every form, with its text over the dial `hue`.
fn forms() -> Vec<(Formula, &'static str)> {
    vec![
        (PLAIN, "oklch(0.54 0.11 var(--exact-dial-hue))"),
        (
            Formula {
                a: 0.35,
                hue: Hue::Own(60.5),
                ..PLAIN
            },
            "oklch(0.54 0.11 calc(var(--exact-dial-hue) + 60.5) / 0.35)",
        ),
        (
            Formula {
                hue: Hue::Own(-0.1),
                ..PLAIN
            },
            "oklch(0.54 0.11 calc(var(--exact-dial-hue) - 0.1))",
        ),
        (LOBE, "oklch(0.54 calc(0.11 + 0.1 * pow(max(0, cos((var(--exact-dial-hue) - 295) * 1deg)), 3)) var(--exact-dial-hue))"),
        (
            Formula {
                l: 0.1 + 0.2,
                c0: 0.21,
                c1: -0.07,
                peak: -30.3,
                n: 1,
                hue: Hue::Own(-60.0),
                ..LOBE
            },
            "oklch(0.30000000000000004 calc(0.21 + -0.07 * max(0, cos((var(--exact-dial-hue) - -30.3) * 1deg))) calc(var(--exact-dial-hue) - 60))",
        ),
    ]
}

#[test]
fn the_canonical_text_reads_back_to_the_same_bits() {
    for (formula, text) in forms() {
        assert_eq!(formula.css("hue"), text);
        assert_eq!(Formula::parse(text), Some((formula, "hue")));
        let other = formula.css("brand-hue_2");
        assert_eq!(Formula::parse(&other), Some((formula, "brand-hue_2")));
    }
}

#[test]
fn no_other_text_is_read() {
    let lobe = forms()[3].1;
    for (from, to) in [
        // A term more, in the chroma, in the hue and after the colour.
        (", 3))", ", 3) + 0.01)"),
        ("hue))", "hue) + 0)"),
        ("hue))", "hue)) "),
        // The same numbers in other spellings.
        ("0.54", ".54"),
        ("0.54", "0.540"),
        ("0.54 ", "0.54  "),
        ("- 295", "+ -295"),
        // Another power, and none written.
        (", 3)", ", 2.5)"),
        (", 3)", ", 1)"),
        ("max(0", "max(1"),
        ("1deg", "2deg"),
        // Two dials.
        ("hue) - 295", "tint) - 295"),
        ("oklch(", "oklch(from red "),
    ] {
        assert!(lobe.contains(from), "{from}");
        let text = lobe.replacen(from, to, 1);
        assert_eq!(Formula::parse(&text), None, "{text}");
    }
    // Numbers and names that no design folds to.
    let hue = "var(--exact-dial-hue)";
    let lobe = |c0: &str, c1: &str| {
        format!("oklch(0.5 calc({c0} + {c1} * max(0, cos(({hue} - 295) * 1deg))) {hue})")
    };
    assert!(Formula::parse(&lobe("0.2", "-0.2")).is_some());
    for text in [
        format!("oklch(1.5 0.1 {hue})"),
        format!("oklch(-0.5 0.1 {hue})"),
        format!("oklch(0.5 -0.1 {hue})"),
        format!("oklch(0.5 0.1 {hue} / -0.5)"),
        lobe("-0.1", "0.2"),
        lobe("0.1", "-0.2"),
        forms()[3].1.replace(", 3)", ", 0)"),
        forms()[3].1.replace(", 3)", ", 9)"),
        PLAIN.css(""),
        PLAIN.css("2hue"),
        PLAIN.css("hue tint"),
        PLAIN.css("hue, 5"),
    ] {
        assert_eq!(Formula::parse(&text), None, "{text}");
    }
    for text in ["", "oklch(0.5 0.1 240)", "#ffffff", "oklch(0.5 0.1 hue)"] {
        assert_eq!(Formula::parse(text), None, "{text}");
    }
}

#[test]
fn a_turn_apart_is_the_same_colour() {
    for (formula, _) in forms() {
        assert_eq!(formula.at(0.0).srgb8(), formula.at(360.0).srgb8());
    }
}

#[test]
fn each_side_that_follows_a_dial_takes_the_colour_of_its_value() {
    let at = |dial: &str| (dial == "hue").then_some(200.0);
    let (plain, lobe) = (PLAIN.css("hue"), LOBE.css("hue"));
    let colour = |formula: Formula| formula.at(200.0).css();
    for (text, wanted) in [
        (plain.clone(), Some(colour(PLAIN))),
        // The comma between the sides is the one outside each formula.
        (
            format!("light-dark({lobe}, {plain})"),
            Some(format!("light-dark({}, {})", colour(LOBE), colour(PLAIN))),
        ),
        (
            format!("light-dark(#ffffff, {plain})"),
            Some(format!("light-dark(#ffffff, {})", colour(PLAIN))),
        ),
        ("light-dark(#ffffff, #000000)".into(), None),
        ("#ffffff".into(), None),
        (PLAIN.css("tint"), None),
    ] {
        assert_eq!(resolved(&text, at), wanted, "{text}");
    }
}
