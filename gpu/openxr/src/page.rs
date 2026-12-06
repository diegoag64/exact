//! What a panel (`panel.rs`) asks of whatever draws the app's page: on a
//! Quest, Android (`java.rs`, `Immersive.kt`), which draws it into the
//! panel's surface itself; on Windows, the painted host, which asks here each
//! turn of its loop what is wanted (`xr_page`), takes the pointer's moves
//! (`xr_page_points`) and paints each new picture into the panel's next
//! image (`xr_page_target`), or hands it back (`xr_page_picture`;
//! `docs/quest.md`, "The page on a panel").

#[cfg(target_os = "android")]
pub(crate) use crate::java::{page_frame as frame, page_point as point, page_shows as shows};

#[cfg(windows)]
pub(crate) use desktop::*;

#[cfg(windows)]
mod desktop {
    use std::sync::Mutex;

    /// The pointer's moves kept for the host at most: a host that stops
    /// asking does not make the queue grow.
    const POINTS: usize = 64;

    /// The page a panel wants, while one does.
    pub(crate) struct Wanted {
        /// Its size, pixels, and how many of them a CSS pixel is.
        pub size: (i32, i32),
        pub scale: f32,
        /// The part of it the panels show ([`shows`]); None while none does.
        pub part: Option<[i32; 4]>,
        /// What the pointer did since the host last asked: whether it is on
        /// the page, whether it presses, where (pixels), and how a thumbstick
        /// pushes (right and down, each at most 1).
        pub points: Vec<[f32; 6]>,
    }

    static PAGE: Mutex<Option<Wanted>> = Mutex::new(None);

    fn with<T>(f: impl FnOnce(&mut Option<Wanted>) -> T) -> T {
        f(&mut PAGE.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// A panel wants the page at `size` pixels, `scale` of them a CSS pixel.
    pub(crate) fn want(size: (i32, i32), scale: f32) {
        with(|page| {
            *page = Some(Wanted {
                size,
                scale,
                part: None,
                points: Vec::new(),
            })
        });
    }

    /// No panel wants the page any longer.
    pub(crate) fn gone() {
        with(|page| *page = None);
    }

    /// The part of the page the panels show now; None where none does.
    pub(crate) fn shows(part: Option<[i32; 4]>) {
        with(|page| {
            if let Some(page) = page {
                page.part = part;
            }
        });
    }

    /// Where the hands point on the page, in its pixels, whether they press
    /// there, and how a thumbstick pushes it; None nowhere.
    pub(crate) fn point(point: Option<([f32; 2], bool, [f32; 2])>) {
        let ([x, y], pressed, [across, down]) = point.unwrap_or_default();
        let on = if point.is_some() { 1.0 } else { 0.0 };
        with(|page| {
            if let Some(page) = page {
                if page.points.len() == POINTS {
                    page.points.remove(0);
                }
                page.points.push([on, f32::from(u8::from(pressed)), x, y, across, down]);
            }
        });
    }

    /// A frame is done. The host paints the page on its own turns, between
    /// the headset's frames, so there is nothing to ask of it here.
    pub(crate) fn frame() {}

    /// What the host is asked: the page's size and scale and the part shown,
    /// or None while no panel wants it.
    pub(crate) fn wanted() -> Option<((i32, i32), f32, Option<[i32; 4]>)> {
        with(|page| page.as_ref().map(|p| (p.size, p.scale, p.part)))
    }

    /// The pointer's moves since the host last asked, oldest first.
    pub(crate) fn take_points() -> Vec<[f32; 6]> {
        with(|page| page.as_mut().map(|p| std::mem::take(&mut p.points)).unwrap_or_default())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_host_hears_the_pointer_only_while_a_panel_wants_the_page() {
            gone();
            point(Some(([1.0, 2.0], true, [0.0, 0.0])));
            assert!(wanted().is_none() && take_points().is_empty());
            want((3200, 1800), 2.5);
            shows(Some([0, 0, 640, 360]));
            point(Some(([10.0, 20.0], true, [0.0, 0.5])));
            point(None);
            assert_eq!(wanted(), Some(((3200, 1800), 2.5, Some([0, 0, 640, 360]))));
            assert_eq!(
                take_points(),
                [[1.0, 1.0, 10.0, 20.0, 0.0, 0.5], [0.0; 6]]
            );
            assert!(take_points().is_empty());
            for _ in 0..POINTS + 5 {
                point(None);
            }
            assert_eq!(take_points().len(), POINTS);
            gone();
            assert!(wanted().is_none());
        }
    }
}
