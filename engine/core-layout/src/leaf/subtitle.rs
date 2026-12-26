//! The second of the two texts that a native button stacks. UIKit shows it as the button's
//! subtitle
//! (https://developer.apple.com/documentation/uikit/uibutton/configuration-swift.struct/subtitle).
use super::*;
use crate::{slot_key, CoreLayoutDriver, NodeMeta};
use alloc::vec::Vec;
use exact_core::style_ir::{Display, FlexDirection};

pub(crate) struct Subtitle {
    text: Box<str>,
    font: FontSize,
    /// What the button's control size adds to the insets of a title alone, on both sides.
    insets: [i32; 2],
}

/// UIKit's size for a subtitle without a size of its own, where the reader's text size is `body`.
pub(super) fn points(body: f32) -> f32 {
    const SIZES: [[f32; 2]; 9] = [
        [17., 13.],
        [19., 15.],
        [21., 17.],
        [23., 19.],
        [28., 23.],
        [33., 27.],
        [40., 33.],
        [47., 38.],
        [53., 44.],
    ];
    let row = SIZES.iter().rev().find(|row| body >= row[0]);
    row.map_or(12., |row| row[1])
}

impl CoreLayoutDriver {
    /// The subtitle of `button`. `title` holds both texts and keeps the first.
    pub(crate) fn split_subtitle(&self, button: &NodeMeta, title: &mut String) -> Option<Subtitle> {
        if button.style.flex_direction != FlexDirection::Column {
            return None;
        }
        let mut texts = Vec::new();
        self.caption_texts(button, &mut texts);
        let [first, second] = texts[..] else {
            return None;
        };
        *title = first.text.trim().into();
        let mut font = font_size(second.kind, &second.style);
        let scaled = points(font.points());
        let [_, size] = button.style.button_configuration();
        // The subtitle of a mini or small button does not follow the reader's text size.
        let (own, insets) = match size {
            1 | 2 => (12., [-4, -2]),
            4 => (scaled, [16, 18]),
            _ => (scaled, [0, 2]),
        };
        if !second.style.text.font() {
            font = font.resized((own * 64.) as i32, second.style.text.start);
        }
        Some(Subtitle {
            text: second.text.trim().into(),
            font,
            insets: insets.map(|points| points * 64),
        })
    }

    fn caption_texts<'a>(&'a self, owner: &'a NodeMeta, out: &mut Vec<&'a NodeMeta>) {
        let captions = owner.captions.iter().flat_map(|ids| ids.iter());
        for meta in captions.filter_map(|&id| self.nodes.find(&slot_key(id))) {
            if meta.style.display == Display::None {
                continue;
            }
            if matches!(meta.kind, LayoutKind::Text | LayoutKind::AbsentText)
                && !meta.text.trim().is_empty()
            {
                out.push(meta);
            }
            self.caption_texts(meta, out);
        }
    }
}

impl CoreLeaf {
    pub(crate) fn set_subtitle(&mut self, subtitle: Subtitle) {
        let extras = self.extras.get_or_insert_with(Default::default);
        extras.subtitle = Some(subtitle);
    }

    /// Grow a title and the insets around it to hold the subtitle one point below. The insets
    /// that the box adds are 0 here and stay so.
    pub(super) fn add_subtitle(
        &self,
        measurer: &TextSource,
        [width, height]: [&mut i32; 2],
        chrome: &mut [i32; 3],
    ) {
        let Some(line) = self.extras.as_deref().and_then(|e| e.subtitle.as_ref()) else {
            return;
        };
        let font = MeasureFont {
            size: line.font,
            typography: None,
            runs: None,
        };
        let Ok((measured, exact)) = measurer.unwrapped(&line.text, font, i32::MAX) else {
            return;
        };
        let points =
            |p: f32| LayoutUnit::from_f64(f64::from(p), Rounding::Ceil).map_or(0, |u| u.raw());
        let [w, h] = exact.map_or([0; 2], |[w, h, _]| [w, h].map(points));
        // UIKit rounds each line up to a pixel. Whole points are enough at every scale.
        let whole = |units: i32| units.saturating_add(63) / 64 * 64;
        *width = measured.width.max(w).max(*width);
        *height = whole(*height) + 64 + whole(measured.height.max(h));
        for (inset, extra) in chrome.iter_mut().zip(line.insets) {
            if *inset > 0 {
                *inset = inset.saturating_add(extra).max(0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_core::{
        layout_seam::{Constraints, SessionInputs, TextRequest},
        style_ir::{Align, StyleOperand, StylePropId as P, StyleSite, StyleValue as V},
    };

    /// The numbers are UIKit's own, on iOS 26, for every kind of button configuration.
    #[test]
    fn subtitles_keep_uikits_size_at_every_text_size() {
        let bodies = [14., 15., 16., 17., 19., 21., 23., 28., 33., 40., 47., 53.];
        let sizes = [12., 12., 12., 13., 15., 17., 19., 23., 27., 33., 38., 44.];
        assert_eq!(bodies.map(points), sizes);
    }

    #[test]
    fn a_column_button_holds_its_second_text_on_a_line_of_its_own() {
        let mut inputs = SessionInputs::from(1);
        inputs.native_button_sizing = true;
        // A word is as wide as its letters, and a line 1.2 times as high as its font.
        let measure = |r: &TextRequest<'_>| [r.text.len() as f32 * r.size, r.size * 1.2, r.size];
        inputs.measure = Some(Rc::new(measure));
        let mut s = inputs.session();
        s.set_layout_driver(Some(crate::driver_all_without_inline()));
        let set = |v| Some(StyleOperand::Value(v));
        let [button, subtitle] = s
            .turn(|t| {
                let mut node = |parent, kind, text| {
                    let space = Constraints::new(6400 * 64, 6400 * 64);
                    t.layout_node(text, parent, kind, space, StyleSite::default())
                };
                let root = node(None, LayoutKind::Container, "")?;
                let button = node(Some(root), LayoutKind::Button, "")?;
                node(Some(button), LayoutKind::Text, "Good")?;
                let subtitle = node(Some(button), LayoutKind::Text, "10 minutes")?;
                t.set_style_value(root, P::DISPLAY, set(V::Display(Display::Flex)))?;
                t.set_style_value(root, P::ALIGN, set(V::Align(Align::FlexStart)))?;
                Ok([button, subtitle])
            })
            .unwrap();
        let size = |s: &exact_core::CoreSession| {
            let rect = s.layout_output(button).unwrap().rect;
            [rect.width, rect.height]
        };
        let row = size(&s);
        let column = set(V::FlexDirection(FlexDirection::Column));
        s.turn(|t| t.set_style_value(button, P::FLEX_DIRECTION, column))
            .unwrap();
        let stacked = size(&s);
        assert!(stacked[0] < row[0] && stacked[1] > row[1], "{stacked:?}");

        // Only the subtitle's words change, and the button grows for them.
        s.turn(|t| t.set_text(subtitle, "a week and 10 minutes"))
            .unwrap();
        let longer = size(&s);
        assert!(longer[0] > stacked[0] && longer[1] == stacked[1]);

        s.turn(|t| t.set_style_value(button, P::CONTROL_SIZE, set(V::Keyword(4))))
            .unwrap();
        assert_eq!(size(&s), longer.map(|side| side + 16 * 64));

        // Its own size counts, also when that is the size of the button's text.
        s.turn(|t| t.set_style_value(button, P::CONTROL_SIZE, None))
            .unwrap();
        for own in [set(V::Length(16 * 64)), None] {
            s.turn(|t| t.set_style_value(subtitle, P::FONT_SIZE, own))
                .unwrap();
            assert_eq!(size(&s)[1] > stacked[1], own.is_some());
        }

        // A subtitle with nothing in it leaves the title alone.
        s.turn(|t| t.set_text(subtitle, " ")).unwrap();
        let alone = size(&s);
        assert!(alone[0] < stacked[0] && alone[1] == row[1]);
    }
}
