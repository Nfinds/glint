//! The sidebar's order: sections and pinned places dragged to another's place, and moved from their menus.

use super::*;
use crate::components::menus::SidebarSeat;
use glint_model::store::SavedSearch;

const PHOTOS: &str = r"\\nas\photos";
const MUSIC: &str = r"\\nas\music";
const WORK: &str = r"D:\Work";

impl World {
    /// The sections, top to bottom.
    pub(super) fn titles(&mut self) -> Vec<String> {
        let names = self.names().into_iter();
        names
            .filter_map(|name| name.strip_prefix("# ").map(str::to_owned))
            .collect()
    }

    /// The order of the sections as the settings keep it.
    pub(super) fn order(&mut self) -> Vec<String> {
        self.cx.update(|_, cx| state::settings(cx).sidebar_order.clone())
    }

    /// The pinned places, in the order they are kept.
    pub(super) fn pinned(&mut self) -> Vec<String> {
        let pinned = self
            .cx
            .update(|_, cx| persistence::app(cx).expect("a saved state").pinned.clone());
        pinned.iter().map(|place| place.text().into_owned()).collect()
    }

    /// Drags the title or the place with the key `from` to the middle of the one with the key `to`.
    fn drag_to(&mut self, from: &str, to: &str) {
        let kind = |key: &str| if key.starts_with("h:") { "heading" } else { "place" };
        let (from, to) = (self.drawn(kind(from), from), self.drawn(kind(to), to));
        self.cx.update(|window, cx| window.drag(from.center(), to.center(), cx));
        self.cx.run_until_parked();
        self.frame();
    }

    /// Drags the place with the key `from` to the middle line of the title or the place with the key `to`, that share of
    /// its width from the left.
    fn drag_beside(&mut self, from: &str, to: &str, across: f32) {
        let kind = if to.starts_with("h:") { "heading" } else { "place" };
        let (from, to) = (self.drawn("place", from).center(), self.drawn(kind, to));
        let at = point(to.left() + to.size.width * across, to.center().y);
        self.cx.update(|window, cx| window.drag(from, at, cx));
        self.cx.run_until_parked();
        self.frame();
    }

    /// What the section with the title `title` lists.
    fn places_in(&mut self, title: &str) -> Vec<String> {
        let names = self
            .names()
            .into_iter()
            .skip_while(|name| *name != format!("# {title}"));
        names.skip(1).take_while(|name| !name.starts_with("# ")).collect()
    }

    /// Where the place with the key `key` is in the sidebar, as its menu is told.
    fn seat_of(&mut self, key: &str) -> SidebarSeat {
        let ix = self.row_of(key);
        self.right_click(("place", ix));
        let Some(SidebarRequest::ContextMenu { seat, .. }) = self.requests.borrow().last().cloned() else {
            panic!("no menu was asked for");
        };
        seat
    }
}

/// The world with something in Pinned, Network and Searches too.
pub(super) fn full(cx: &mut TestAppContext) -> World {
    let mut w = world(cx);
    for place in [DOCS, WORK, PHOTOS, MUSIC] {
        w.pin(place);
    }
    w.cx.update(|_, cx| {
        persistence::update_app(cx, |app| {
            app.toggle_saved_search(SavedSearch {
                query: "invoice".into(),
                folder: Location::default(),
            });
        });
    });
    w.tiles(true);
    w.frame();
    assert_eq!(w.titles(), ["Quick access", "Pinned", "This PC", "Network", "Searches"]);
    w
}

#[gpui_kit::test]
fn a_section_dragged_by_its_title_takes_the_place_of_the_one_it_is_dropped_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    // From above it goes below, wherever in the section it is dropped.
    w.drag_to("h:Pinned", "p:C:\\");
    assert_eq!(w.titles(), ["Quick access", "This PC", "Pinned", "Network", "Searches"]);
    assert_eq!(
        w.order()[..3],
        ["quickAccess", "thisPc", "pinned"],
        "the settings keep it"
    );
    // From below it goes above.
    w.drag_to("h:Searches", "h:Quick access");
    assert_eq!(w.titles(), ["Searches", "Quick access", "This PC", "Pinned", "Network"]);
    // Below them all is the end.
    let (from, end) = (w.drawn("heading", "h:Searches").center(), w.bounds_of("places"));
    let below = point(from.x, end.bottom() - px(2.));
    w.cx.update(|window, cx| window.drag(from, below, cx));
    w.cx.run_until_parked();
    assert_eq!(w.titles(), ["Quick access", "This PC", "Pinned", "Network", "Searches"]);
    w.drag_to("h:Pinned", "h:This PC");
    assert_eq!(w.titles(), ["Quick access", "Pinned", "This PC", "Network", "Searches"]);
    // A press that moves no further than a press does folds the section, as ever.
    w.click("Pinned");
    assert_eq!(w.folded(), ["Pinned"]);
}

#[gpui_kit::test]
fn a_title_dropped_on_its_own_section_or_outside_stays_where_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    w.drag_to("h:This PC", "p:C:\\");
    let from = w.drawn("heading", "h:This PC").center();
    w.cx.update(|window, cx| window.drag(from, point(px(-20.), px(-20.)), cx));
    w.cx.run_until_parked();
    assert_eq!(w.order(), Vec::<String>::new());
    assert_eq!(w.path(), HOME, "and what it names isn't opened");
}

#[gpui_kit::test]
fn a_titles_menu_moves_its_section_past_the_next_one_that_is_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    let moves = |w: &mut World| -> Vec<String> {
        let rows = w.title_rows().into_iter().map(|(_, name, _)| name);
        rows.filter(|name| name.starts_with("Move")).collect()
    };
    w.cursor_on("h:Network");
    w.press("menu");
    w.frame();
    assert_eq!(moves(&mut w), ["Move up", "Move down"]);
    // Linux, the labels and the tags would follow, but they aren't there.
    w.choose("Move down");
    assert_eq!(w.titles(), ["Quick access", "Pinned", "This PC", "Searches", "Network"]);
    // The keyboard goes along, and what can't be isn't offered.
    assert_eq!(w.cursor_row().as_deref(), Some("h:Network"));
    w.press("menu");
    w.frame();
    assert_eq!(moves(&mut w), ["Move up"]);
    w.choose("Move up");
    assert_eq!(w.titles(), ["Quick access", "Pinned", "This PC", "Network", "Searches"]);
    w.cursor_on("h:Quick access");
    w.press("menu");
    w.frame();
    assert_eq!(moves(&mut w), ["Move down"]);
}

/// Word moves a paragraph with the same keys.
#[gpui_kit::test]
fn alt_shift_and_an_arrow_put_the_row_the_keyboard_is_on_elsewhere(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    w.cursor_on("h:This PC");
    w.press("alt-shift-down");
    w.press("alt-shift-down");
    w.press("alt-shift-down");
    assert_eq!(
        w.titles(),
        ["Quick access", "Pinned", "Network", "Searches", "This PC"],
        "and no further than the end"
    );
    assert_eq!(w.cursor_row().as_deref(), Some("h:This PC"), "the keyboard goes along");
    w.press("alt-shift-up");
    assert_eq!(w.titles().last().map(String::as_str), Some("Searches"));
    w.cursor_on(&format!("p:{WORK}"));
    w.press("alt-shift-up");
    assert_eq!(w.pinned()[..2], [WORK, DOCS]);
    assert_eq!(w.cursor_row(), Some(format!("p:{WORK}")));
    // A drive moves within its section with Alt+Shift+Up/Down.
    w.cursor_on("p:C:\\");
    w.press("alt-shift-down");
    assert_eq!(w.places_in("This PC")[..2], ["Photos (E:)", "Local Disk (C:)"]);
    assert_eq!(w.cursor_row().as_deref(), Some("p:C:\\"));
    w.press("alt-shift-up");
    assert_eq!(w.places_in("This PC")[..2], ["Local Disk (C:)", "Photos (E:)"]);
    assert_eq!(
        w.cx.update(|_, cx| state::settings(cx).sidebar_drive_order.clone()),
        Vec::<String>::new(),
        "returning to default clears the saved drive order"
    );
}

/// The keyboard doesn't land on the labels' title, as there is nothing to fold.
#[gpui_kit::test]
fn a_labels_menu_is_its_titles(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    w.set_labels(vec![mark_label("Important", 0x00ef_4444, &[])]);
    w.cursor_on("l:Important");
    w.press("menu");
    w.frame();
    w.choose("Move up");
    assert_eq!(
        w.titles(),
        ["Quick access", "Pinned", "This PC", "Labels", "Network", "Searches"]
    );
}

#[gpui_kit::test]
fn a_pinned_place_is_put_elsewhere_among_those_of_its_section(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    let pin = |path: &str| format!("p:{path}");
    let place = |path: &str| Some(Location::parse(path));
    // Its menu is told what is next to it: the pinned places of this PC, and those of others apart.
    let documents = w.rows().iter().rposition(|r| r.key() == pin(DOCS)).expect("a row");
    w.right_click(("place", documents));
    assert!(matches!(
        w.requests.borrow().last(),
        Some(SidebarRequest::ContextMenu { seat, .. }) if seat.above.is_none() && seat.below == place(WORK)
    ));
    let seat = w.seat_of(&pin(WORK));
    assert_eq!((seat.above, seat.below), (place(DOCS), None));
    let seat = w.seat_of(&pin(PHOTOS));
    assert_eq!((seat.above, seat.below), (None, place(MUSIC)));
    let seat = w.seat_of("p:C:\\");
    assert_eq!((seat.above, seat.below), (None, None), "a drive is not a pin");
    assert_eq!(seat.drive_above, None);
    assert_eq!(seat.drive_below.as_deref(), Some("E:\\"));
    assert_eq!(seat.drive_section, Some(SidebarSection::CloudDrives));

    w.drag_to(&pin(MUSIC), &pin(PHOTOS));
    assert_eq!(w.pinned(), [DOCS, WORK, MUSIC, PHOTOS]);
    // A pin stays in its section; dragging a drive onto another drive reorders them.
    w.drag_to(&pin(WORK), &pin(PHOTOS));
    assert_eq!(w.pinned(), [DOCS, WORK, MUSIC, PHOTOS]);
    assert_eq!(w.order(), Vec::<String>::new());
    w.drag_to("p:C:\\", "p:E:\\");
    assert_eq!(w.places_in("This PC")[..2], ["Photos (E:)", "Local Disk (C:)"]);
    assert_eq!(
        w.cx.update(|_, cx| state::settings(cx).sidebar_drive_order.clone()),
        ["E:\\", "C:\\"]
    );
}

/// [#49](https://github.com/shadijhade/glint/issues/49)
#[gpui_kit::test]
fn a_pinned_place_is_dragged_to_quick_access_and_back_home(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    let pin = |path: &str| format!("p:{path}");
    // Onto anything there that isn't pinned, it comes after them all.
    w.drag_to(&pin(WORK), &pin(HOME));
    assert_eq!(
        w.places_in("Quick access"),
        ["Recent", "Gallery", "Home", "Documents", "Work"]
    );
    assert_eq!(w.places_in("Pinned"), ["Documents"]);
    w.drag_to(&pin(PHOTOS), "h:Quick access");
    assert_eq!(w.places_in("Quick access")[4..], ["Work", r"photos (\\nas)"]);
    // Onto one that is, it goes before it or after it, by the half of the tile that the pointer is on.
    w.drag_beside(&pin(MUSIC), &pin(WORK), 0.75);
    assert_eq!(w.pinned(), [DOCS, WORK, MUSIC, PHOTOS]);
    assert_eq!(
        w.titles(),
        ["Quick access", "Pinned", "This PC", "Searches"],
        "nothing is left in Network"
    );
    // Among them, it takes the place of the one it is dropped on.
    w.drag_to(&pin(PHOTOS), &pin(WORK));
    assert_eq!(
        w.places_in("Quick access")[4..],
        [r"photos (\\nas)", "Work", r"music (\\nas)"]
    );

    // Back home: a folder of this PC to Pinned, and one of another computer not.
    w.drag_to(&pin(PHOTOS), "h:Pinned");
    assert_eq!(w.places_in("Pinned"), ["Documents"]);
    w.drag_beside(&pin(WORK), "h:Pinned", 0.5);
    assert_eq!(w.places_in("Pinned"), ["Documents", "Work"]);
    let documents = w.rows().iter().rposition(|r| r.key() == pin(DOCS)).expect("a row");
    let (from, over) = (w.drawn("place", &pin(WORK)).center(), w.bounds_of(("place", documents)));
    w.cx.update(|window, cx| window.drag(from, over.center(), cx));
    assert_eq!(w.places_in("Pinned"), ["Work", "Documents"]);
    assert_eq!(w.order(), Vec::<String>::new());

    // As a list, the half is the upper or the lower one.
    w.tiles(false);
    let music = w.drawn("place", &pin(MUSIC));
    let from = w.drawn("place", &pin(WORK)).center();
    let upper = point(music.center().x, music.top() + px(3.));
    w.cx.update(|window, cx| window.drag(from, upper, cx));
    w.cx.run_until_parked();
    assert_eq!(
        w.places_in("Quick access")[4..],
        [r"photos (\\nas)", "Work", r"music (\\nas)"]
    );
}

#[gpui_kit::test]
fn in_a_right_to_left_sidebar_the_tiles_first_half_is_its_right_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = full(cx);
    let pin = |path: &str| format!("p:{path}");
    w.drag_to(&pin(WORK), &pin(HOME));
    testing::set_rtl(true);
    w.frame();
    w.drag_beside(&pin(PHOTOS), &pin(WORK), 0.75);
    assert_eq!(w.places_in("Quick access")[4..], [r"photos (\\nas)", "Work"]);
    w.drag_beside(&pin(MUSIC), &pin(WORK), 0.25);
    assert_eq!(
        w.places_in("Quick access")[4..],
        [r"photos (\\nas)", "Work", r"music (\\nas)"]
    );
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_pinned_places_menu_puts_it_in_quick_access_or_back_and_shows_the_section(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    let pin = |path: &str| format!("p:{path}");
    let quick = Some(SidebarSection::QuickAccess);
    assert_eq!(w.seat_of(&pin(WORK)).elsewhere, quick);
    assert_eq!(w.seat_of(&pin(PHOTOS)).elsewhere, quick);
    // What isn't pinned stays where it is, and so does what is there by itself: Documents is pinned as well.
    assert_eq!(w.seat_of("p:C:\\").elsewhere, None);
    assert_eq!(w.seat_of(&pin(DOCS)).elsewhere, None);

    let put = |w: &mut World, place: &str, section| {
        let place = Location::parse(place);
        w.cx.update(|window, cx| pins::put_in(&place, PinKind::Folder, section, None, window, cx));
        w.cx.run_until_parked();
    };
    w.cx.update(|_, cx| {
        state::update(cx, |s| {
            s.sidebar_hidden = ["quickAccess", "network"].map(String::from).to_vec();
        });
    });
    put(&mut w, WORK, SidebarSection::QuickAccess);
    assert_eq!(w.hidden(), ["network"], "it is seen where it was put");
    assert_eq!(w.seat_of(&pin(WORK)).elsewhere, Some(SidebarSection::Pinned));
    put(&mut w, PHOTOS, SidebarSection::QuickAccess);
    assert_eq!(w.seat_of(&pin(PHOTOS)).elsewhere, Some(SidebarSection::Network));
    put(&mut w, PHOTOS, SidebarSection::Network);
    assert_eq!(w.hidden(), Vec::<String>::new());
    assert_eq!(w.places_in("Network"), [r"music (\\nas)", r"photos (\\nas)"]);
}

/// The panes take a folder of the tree as they take a place: what is dragged is the folder.
#[gpui_kit::test]
fn a_folder_of_the_tree_is_dragged_and_lands_nowhere_in_the_sidebar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = full(cx);
    w.tiles(false);
    w.sidebar.update(&mut w.cx, |s, cx| {
        s.toggle_folder(&Location::parse(HOME), Some(true), cx);
    });
    let folder = format!("f:{DOCS}");
    w.settle(|w| w.rows().iter().any(|row| row.key() == folder));
    let from = w.drawn("folder", &folder).center();
    let to = w.drawn("place", &format!("p:{WORK}")).center();
    let none = Modifiers::none();
    w.cx.simulate_mouse_down(from, MouseButton::Left, none);
    w.cx.simulate_mouse_move(to, MouseButton::Left, none);
    assert!(w.cx.update(|_, cx| place_is_dragged(cx)));
    assert!(w.sidebar.read_with(&w.cx, |s, _| s.landing.is_none()));
    w.cx.simulate_mouse_up(to, MouseButton::Left, none);
    assert!(!w.cx.update(|_, cx| place_is_dragged(cx)));
    assert_eq!(w.path(), HOME);
}

/// A drag that is under way shows where it would land, and nothing is left of that after it.
#[gpui_kit::test]
fn a_line_shows_where_a_dragged_title_would_land(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    let (from, over) = (
        w.drawn("heading", "h:Pinned").center(),
        w.drawn("place", "p:C:\\").center(),
    );
    let mark = |w: &mut World| {
        w.sidebar.update(&mut w.cx, |sidebar, cx| {
            let t = theme::tokens(cx).clone();
            sidebar.landing_mark(&t, cx).is_some()
        })
    };
    assert!(!mark(&mut w));
    w.cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    for at in [from + point(px(0.), px(8.)), over, over + point(px(1.), px(0.))] {
        w.cx.simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::default());
        w.frame();
    }
    assert!(mark(&mut w));
    w.cx.simulate_mouse_up(point(px(-20.), px(-20.)), MouseButton::Left, Modifiers::default());
    w.frame();
    assert!(!mark(&mut w));
    assert_eq!(w.order(), Vec::<String>::new());
}

#[gpui_kit::test]
fn drives_move_between_this_pc_and_cloud_drives_and_auto_clouds_coexist_with_folders(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    let proton = format!("{HOME}\\ProtonDrive");
    w.disk.folder(&proton, vec![]);
    let disk = |path: &str, label: &str, fs: &str, total: u64, free: u64| Drive {
        path: path.into(),
        label: label.into(),
        kind: DriveKind::Fixed,
        fs: fs.into(),
        total,
        free,
    };
    w.disk.set_drives(vec![
        disk("C:\\", "Local Disk", "NTFS", 1000, 500),
        disk("D:\\", "TOSHIBA EXT", "NTFS", 2000, 1000),
        disk("G:\\", "Data", "NTFS", 1000, 400),
        disk("M:\\", "Medien", "FUSE-rclone", 5000, 4900),
    ]);
    w.explorer.update(&mut w.cx, |e, cx| e.refresh_drives(cx).detach());
    *w.fakes.clouds.lock().unwrap() = vec![CloudDrive {
        name: "Proton Drive".into(),
        path: proton.clone().into(),
    }];
    w.cx.update(|_, cx| {
        state::update(cx, |s| {
            s.clouds.in_sidebar = true;
            s.sidebar_hidden.push("cloudDrives".into());
        });
    });
    w.settle(|w| {
        w.explorer
            .read_with(&w.cx, |e, _| e.drives().iter().any(|d| d.path == "M:\\"))
            && w.sidebar.read_with(&w.cx, |s, _| !s.clouds.found.is_empty())
    });
    w.frame();
    // Moving a drive into a hidden Cloud drives section shows it again.
    w.cx.update(|_, cx| {
        put_drive("G:\\", SidebarSection::CloudDrives, None, &[], cx);
    });
    w.frame();
    assert!(!w.hidden().contains(&"cloudDrives".to_string()));
    assert_eq!(
        w.places_in("Cloud drives"),
        ["Data (G:)", "Medien (M:)", "Proton Drive"]
    );
    // Reorder inside Cloud drives via drag & drop.
    w.drag_to("p:M:\\", "p:G:\\");
    assert_eq!(
        w.places_in("Cloud drives"),
        ["Medien (M:)", "Data (G:)", "Proton Drive"]
    );
    // Move G:\ back to This PC via drag & drop (center of the inner row lands just above D:\'s midpoint).
    w.drag_to("p:G:\\", "p:D:\\");
    assert_eq!(
        w.places_in("This PC"),
        ["Local Disk (C:)", "Data (G:)", "TOSHIBA EXT (D:)", "Recycle Bin"]
    );
    assert_eq!(w.places_in("Cloud drives"), ["Medien (M:)", "Proton Drive"]);
    // Also render in RTL to ensure mirrored layout does not panic.
    testing::set_rtl(true);
    w.frame();
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_section_heading_can_be_renamed_from_its_menu_and_cleared_via_empty_name_or_reset(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    w.cx.update(|_, cx| {
        state::update(cx, |s| {
            SidebarSection::ThisPc.set_custom_name(&mut s.sidebar_section_names, "Festplatten", "This PC");
        });
    });
    w.frame();
    assert!(w.titles().contains(&"Festplatten".to_string()));
    // Right-click menu offers Rename…
    let title = w.row_of("h:This PC");
    w.right_click(("heading", title));
    w.frame();
    let menu_items: Vec<String> = w.title_rows().into_iter().map(|(_, name, _)| name).collect();
    assert!(menu_items.contains(&"Rename…".to_string()), "{menu_items:?}");

    // Clearing with empty name restores the default title.
    w.cx.update(|_, cx| {
        state::update(cx, |s| {
            SidebarSection::ThisPc.set_custom_name(&mut s.sidebar_section_names, "", "This PC");
        });
    });
    w.frame();
    assert!(w.titles().contains(&"This PC".to_string()));
    assert_eq!(
        w.cx.update(|_, cx| state::settings(cx).sidebar_section_names.clone()),
        BTreeMap::new()
    );
}

#[gpui_kit::test]
fn folded_heading_drop_preserves_drive_order_and_unknown_drive_is_noop(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    let proton = format!("{HOME}\\ProtonDrive");
    w.disk.folder(&proton, vec![]);
    let disk = |path: &str, label: &str, fs: &str, total: u64, free: u64| Drive {
        path: path.into(),
        label: label.into(),
        kind: DriveKind::Fixed,
        fs: fs.into(),
        total,
        free,
    };
    w.disk.set_drives(vec![
        disk("C:\\", "Local Disk", "NTFS", 1000, 500),
        disk("D:\\", "TOSHIBA EXT", "NTFS", 2000, 1000),
        disk("G:\\", "Data", "NTFS", 1000, 400),
        disk("M:\\", "Medien", "FUSE-rclone", 5000, 4900),
    ]);
    w.explorer.update(&mut w.cx, |e, cx| e.refresh_drives(cx).detach());
    *w.fakes.clouds.lock().unwrap() = vec![CloudDrive {
        name: "Proton Drive".into(),
        path: proton.clone().into(),
    }];
    w.cx.update(|_, cx| {
        state::update(cx, |s| {
            s.clouds.in_sidebar = true;
            s.sidebar_drive_order = vec![
                "C:\\".into(),
                "G:\\".into(),
                "D:\\".into(),
                proton.clone(),
                "M:\\".into(),
            ];
            s.sidebar_folded.push("Cloud drives".into());
        });
    });
    w.settle(|w| {
        w.explorer
            .read_with(&w.cx, |e, _| e.drives().iter().any(|d| d.path == "M:\\"))
            && w.sidebar.read_with(&w.cx, |s, _| !s.clouds.found.is_empty())
    });
    w.frame();
    // Dropping G:\ onto the folded Cloud drives heading appends it after M:\ instead of deleting its slot.
    w.drag_to("p:G:\\", "h:Cloud drives");
    let order = w.cx.update(|_, cx| state::settings(cx).sidebar_drive_order.clone());
    assert_eq!(order, ["C:\\", "D:\\", proton.as_str(), "M:\\", "G:\\"]);
    // Moving an unknown drive path is a no-op.
    w.cx.update(|_, cx| {
        put_drive("Z:\\", SidebarSection::CloudDrives, None, &[], cx);
    });
    let sections = w.cx.update(|_, cx| state::settings(cx).sidebar_drive_sections.clone());
    assert!(!sections.contains_key("Z:\\"));
    assert_eq!(
        w.cx.update(|_, cx| state::settings(cx).sidebar_drive_order.clone()),
        order
    );
}

#[gpui_kit::test]
fn edit_mode_reordering_drives_with_a_hidden_drive_clears_back_to_default(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    let disk = |path: &str, label: &str, total: u64, free: u64| Drive {
        path: path.into(),
        label: label.into(),
        kind: DriveKind::Fixed,
        fs: "NTFS".into(),
        total,
        free,
    };
    w.disk.set_drives(vec![
        disk("C:\\", "Local Disk", 1000, 500),
        disk("D:\\", "TOSHIBA EXT", 2000, 1000),
        disk("G:\\", "Data", 1000, 400),
    ]);
    w.explorer.update(&mut w.cx, |e, cx| e.refresh_drives(cx).detach());
    w.settle(|w| {
        w.explorer
            .read_with(&w.cx, |e, _| e.drives().iter().any(|d| d.path == "G:\\"))
    });
    w.cx.update(|_, cx| {
        state::update(cx, |s| {
            s.sidebar_hidden.push("d:\\".into());
            s.sidebar_drive_order = vec!["C:\\".into(), "G:\\".into(), "D:\\".into()];
        });
    });
    w.sidebar.update(&mut w.cx, |s, cx| s.set_editing(true, cx));
    w.frame();
    // Move G:\ down past hidden D:\ using Alt+Shift+Down while editing; saved order should clear to default.
    w.cursor_on("p:G:\\");
    w.press("alt-shift-down");
    let order = w.cx.update(|_, cx| state::settings(cx).sidebar_drive_order.clone());
    assert_eq!(order, Vec::<String>::new());
}

#[gpui_kit::test]
fn long_and_rtl_custom_section_headings_render_cleanly(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let long_name = "S".repeat(60);
    let mut w = full(cx);
    w.cx.update(|_, cx| {
        state::update(cx, |s| {
            SidebarSection::ThisPc.set_custom_name(&mut s.sidebar_section_names, &long_name, "This PC");
            SidebarSection::Searches.set_custom_name(&mut s.sidebar_section_names, "مجلدات البحث الطويلة", "Searches");
        });
    });
    testing::set_rtl(false);
    w.frame();
    testing::set_rtl(true);
    w.frame();
    testing::set_rtl(false);
    assert!(w.titles().contains(&long_name));
}

#[gpui_kit::test]
fn quick_access_items_reorder_by_drag_menu_and_keyboard_in_list_tiles_and_rtl(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    // Right-click menu seat reports QuickSeat without affecting pins or `elsewhere`.
    let seat = w.seat_of(&format!("p:{DOCS}"));
    let quick = seat.quick.expect("quick seat for Documents");
    assert_eq!(quick.code, "documents");
    assert_eq!(quick.above.as_deref(), Some("home"));
    assert_eq!(quick.below, None);
    assert_eq!(quick.siblings, ["recent", "gallery", "home", "documents"]);
    assert_eq!(quick.defaults, ["recent", "gallery", "home", "documents"]);
    assert_eq!(seat.elsewhere, None);
    assert_eq!(seat.above, None);
    assert_eq!(seat.below, None);

    // Pin Work into Quick access and verify built-in items reorder independently above pins.
    let pin_work = format!("p:{WORK}");
    w.drag_to(&pin_work, &format!("p:{HOME}"));
    assert_eq!(
        w.places_in("Quick access"),
        ["Recent", "Gallery", "Home", "Documents", "Work"]
    );
    // Tiles mode drag (LTR): drag Documents onto Recent.
    w.drag_to(&format!("p:{DOCS}"), "p:shell:Recent");
    assert_eq!(
        w.places_in("Quick access"),
        ["Documents", "Recent", "Gallery", "Home", "Work"]
    );
    // Tiles mode drag (RTL): drag Home onto Gallery.
    testing::set_rtl(true);
    w.frame();
    w.drag_to(&format!("p:{HOME}"), "p:shell:Gallery");
    assert_eq!(
        w.places_in("Quick access"),
        ["Documents", "Recent", "Home", "Gallery", "Work"]
    );
    testing::set_rtl(false);
    w.frame();

    // List mode drag & keyboard Alt+Shift+Up/Down.
    w.tiles(false);
    w.drag_to("p:shell:Gallery", "p:shell:Recent");
    assert_eq!(
        w.places_in("Quick access"),
        ["Documents", "Gallery", "Recent", "Home", "Work"]
    );
    w.cursor_on("p:shell:Recent");
    w.press("alt-shift-down");
    assert_eq!(
        w.places_in("Quick access"),
        ["Documents", "Gallery", "Home", "Recent", "Work"]
    );
    // Verify Pin's seat still has quick == None.
    assert!(w.seat_of(&pin_work).quick.is_none());

    // Reset back to default via Alt+Shift clears sidebar_quick_order.
    w.cx.update(|_, cx| {
        state::update(cx, |s| s.sidebar_quick_order.clear());
    });
    w.frame();
    w.cursor_on("p:shell:Recent");
    w.press("alt-shift-down");
    assert_eq!(
        w.cx.update(|_, cx| state::settings(cx).sidebar_quick_order.clone()),
        ["gallery", "recent", "home", "documents"]
    );
    w.press("alt-shift-up");
    assert_eq!(
        w.cx.update(|_, cx| state::settings(cx).sidebar_quick_order.clone()),
        Vec::<String>::new()
    );
}

#[gpui_kit::test]
fn edit_mode_reordering_quick_access_with_a_hidden_item_clears_back_to_default(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    w.tiles(false);
    w.cx.update(|_, cx| {
        state::update(cx, |s| {
            s.sidebar_hidden.push("gallery".into());
            s.sidebar_quick_order = ["recent", "home", "gallery", "documents"].map(String::from).to_vec();
        });
    });
    w.sidebar.update(&mut w.cx, |s, cx| s.set_editing(true, cx));
    w.frame();
    w.cursor_on(&format!("p:{HOME}"));
    w.press("alt-shift-down");
    assert_eq!(
        w.cx.update(|_, cx| state::settings(cx).sidebar_quick_order.clone()),
        Vec::<String>::new()
    );
}
