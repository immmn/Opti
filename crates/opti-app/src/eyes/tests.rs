use super::*;

const IDS: [&str; 6] = ["flower", "tide", "dawn", "eclipse", "wings", "shutter"];

#[test]
fn signs_and_opening() {
    for id in IDS {
        for dark in [false, true] {
            for size in [16, 24, 40, 300] {
                let icon = sign(id, size, dark).expect("sign");
                assert_eq!((icon.width(), icon.height()), (size, size));
                assert!(icon.pixels().iter().any(|p| p.alpha() == 255));
                assert_eq!(icon.pixels()[0].alpha(), 0);
                let open = frame(id, dark, size, size * 7 / 12, State::default()).expect("art");
                let shut = frame(id, dark, size, size * 7 / 12, State { open: 0., ..State::default() }).expect("art");
                assert_ne!(open, shut, "{id} {size}");
                assert!(open.pixels().iter().all(|p| p.alpha() > 0));
                assert_ne!(open.pixel(size / 2, open.height() / 2), open.pixel(0, 0));
            }
        }
    }
}

/// A large frame is drawn in strips, each on its own thread. Edges may round differently; cut lines
/// (90 and more) would show as a seam.
#[test]
fn strips_join_without_a_seam() {
    let state = State { open: 0.5, time: 1.7, ..State::default() };
    for id in IDS {
        let strips = frame(id, false, 300, 175, state).expect("art");
        let mut whole = Pixmap::new(300, strips.height()).expect("size");
        Eye::new(id, false).expect("eye").draw(&mut whole, (0., strips.height()), state);
        let far = whole.data().iter().zip(strips.data()).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(far < Some(75), "{id}: {far:?}");
    }
}

/// `frame_again` keeps the lids between pictures. A picture they were just drawn for is the usual one; later
/// only their edges differ, by one step of the smoothing at most (a quarter of a pixel's height): drawn
/// afresh, they jump by it now and then.
#[test]
fn the_same_eye_again_looks_the_same() {
    let compare = |id, w, time| {
        let state = State { time, ..State::default() };
        let mut whole = Pixmap::new(w, 88).expect("size");
        Eye::new(id, false).expect("eye").draw(&mut whole, (0., 88), state);
        let again = frame_again(id, false, w, 88, state).expect("art");
        whole.data().iter().zip(again.data()).map(|(a, b)| a.abs_diff(*b)).max().expect("pixels")
    };
    for id in IDS {
        for (n, time) in [2., 2.7, 4.1, 5.8].into_iter().enumerate() {
            // Another size: the lids are drawn anew.
            assert!(compare(id, 150 + n as u32, time) <= 4, "{id} {time}");
        }
        assert!(compare(id, 153, 2.7) <= 64, "{id}");
    }
}

#[test]
fn dawn_blinks_twice_and_reopens() {
    let at = |time| opening(2, State { time, ..Default::default() });
    assert_eq!(at(6.5), 1.);
    assert!(at(6.7) < 0.001);
    assert_eq!(at(7.1), 1.);
    assert!(at(7.34) < 0.001);
    assert_eq!(at(7.75), 1.);
}

#[test]
fn opti_uses_the_builtin_art() {
    for id in ["opti", "unknown"] {
        assert!(frame(id, true, 40, 24, State::default()).is_none());
        assert!(sign(id, 24, true).is_none());
        assert_eq!(icon(id, true).as_ref(), crate::ICONS[1]);
    }
}

#[test]
fn windows_icon_sizes() {
    for id in IDS {
        for dark in [false, true] {
            let ico = icon(id, dark);
            let sizes = [16, 20, 24, 28, 32, 40, 48, 56, 64, 256];
            assert_eq!(ico[4] as usize, sizes.len());
            for (i, size) in sizes.into_iter().enumerate() {
                let entry = &ico[6 + i * 16..];
                assert_eq!(entry[0], size as u8);
                let start = u32::from_le_bytes(entry[12..16].try_into().expect("offset")) as usize;
                let len = u32::from_le_bytes(entry[8..12].try_into().expect("size")) as usize;
                assert!(start + len <= ico.len() && len > 40);
                let dib = &ico[start..start + len];
                assert_eq!(&dib[4..8], &(size as u32).to_le_bytes());
                assert_eq!(dib[43], 0, "rounded corner");
                let center = 40 + (size * (size / 2) + size / 2) * 4;
                assert_eq!(dib[center + 3], 255, "opaque center");
            }
        }
    }
}

#[test]
fn waves_leave_without_a_jump_and_end_with_the_sign() {
    let sign = (35., 40., 26.);
    let view = waves::View { w: 560, h: 360, sign, dark_tile: false };
    for id in IDS {
        for dark in [false, true] {
            let wait = waves::frame(id, dark, view, 3000., 1., None).expect("waiting");
            let start = waves::frame(id, dark, view, 3000., 1., Some(0.)).expect("first frame of the flight");
            let differs = |(a, b): &(&u8, &u8)| a.abs_diff(**b) > 60;
            let jump = wait.data().iter().zip(start.data()).filter(differs).count();
            assert!(jump * 500 < wait.data().len(), "{id} {dark}: {jump} bytes jump");

            let end = opti_core::splash::FLOW_MS as f32 + 200.;
            let end = waves::frame(id, dark, view, 3000. + end, 1., Some(end)).expect("last frame");
            for (i, p) in end.pixels().iter().enumerate() {
                let (x, y) = ((i % 560) as f32 + 0.5, (i / 560) as f32 + 0.5);
                let inside = (x - sign.0).abs() < 14. && (y - sign.1).abs() < 14.;
                assert!(inside || p.alpha() == 0, "{id} {dark}: paint left at {x}, {y}");
            }
            assert!(end.pixels().iter().any(|p| p.alpha() == 255), "{id} {dark}: no sign");
        }
    }
    waves::forget();
}
