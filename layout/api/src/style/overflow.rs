//! `safe` and `unsafe` alignment (CSS Align 3 §4.4).
use super::{AlignContent, AlignItems, AlignSelf, GridAlignment, JustifyContent};

/// Whether the solvers read `safe` and `unsafe` alignment: a product whose plan has neither
/// links no code for them.
pub const SAFE_ALIGNMENT: bool = cfg!(exact_safe_alignment);

macro_rules! safe_positions {
    ($($name:ident),+) => {
        $(impl $name {
            /// The `safe` form of a position: a box that overflows starts at the start edge.
            /// `start` has none, as it is there already.
            pub fn safe(self) -> Self {
                match self {
                    Self::Center => Self::SafeCenter,
                    Self::End => Self::SafeEnd,
                    Self::FlexStart => Self::SafeFlexStart,
                    Self::FlexEnd => Self::SafeFlexEnd,
                    other => other,
                }
            }

            /// The position without `safe`, and whether it had it.
            #[inline]
            pub fn split_safe(self) -> (Self, bool) {
                if !SAFE_ALIGNMENT {
                    return (self, false);
                }
                match self {
                    Self::SafeCenter => (Self::Center, true),
                    Self::SafeEnd => (Self::End, true),
                    Self::SafeFlexStart => (Self::FlexStart, true),
                    Self::SafeFlexEnd => (Self::FlexEnd, true),
                    other => (other, false),
                }
            }
        })+
    };
}
safe_positions!(JustifyContent, AlignItems, AlignSelf, AlignContent);

impl AlignContent {
    /// The `unsafe` form of a position. Only a block container reads it, whose content is
    /// otherwise aligned safely.
    pub fn allow_overflow(self) -> Self {
        match self {
            Self::Center => Self::UnsafeCenter,
            Self::End => Self::UnsafeEnd,
            Self::FlexEnd => Self::UnsafeFlexEnd,
            other => other,
        }
    }

    /// The position without `unsafe`, and whether it had it.
    #[inline]
    pub fn split_unsafe(self) -> (Self, bool) {
        if !SAFE_ALIGNMENT {
            return (self, false);
        }
        match self {
            Self::UnsafeCenter => (Self::Center, true),
            Self::UnsafeEnd => (Self::End, true),
            Self::UnsafeFlexEnd => (Self::FlexEnd, true),
            other => (other, false),
        }
    }
}

impl From<AlignSelf> for GridAlignment {
    fn from(value: AlignSelf) -> Self {
        match value.split_safe() {
            (align, true) => Self::Safe(align),
            (align, false) => Self::Standard(align),
        }
    }
}
