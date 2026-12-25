//! The sidebar's sections and their order, and what of it isn't wanted there.
//!
//! A section ([`SidebarSection`]) is a title with what stands below it. `Settings::sidebar_order` keeps their order, each
//! by its [`SidebarSection::code`], once it isn't the one they come in.
//!
//! `Settings::sidebar_hidden` keeps what is hidden, each [`SidebarPart`] by its [`SidebarPart::code`]: a whole section, or
//! one of the places that are there by themselves (Quick access', the drives, the Linux systems, the Recycle Bin). A
//! pinned folder, a saved search or a connection is there because someone added it, and is taken out the same way.

use crate::location::Location;
use crate::paths::{KnownId, is_network_path};
use crate::plugins::OfPlugin;
use std::collections::{BTreeMap, BTreeSet};

/// A section of the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SidebarSection {
    /// The files opened lately, the photos and videos, Windows' known folders, and the pinned places put with them.
    QuickAccess,
    /// The folders pinned on this PC.
    Pinned,
    /// The drives in this PC, and the Recycle Bin.
    ThisPc,
    /// Cloud storage drives and folders (Google Drive, iCloud Drive, Proton Drive, rclone mounts…).
    CloudDrives,
    /// What is on other computers: network drives, connections and pinned shares.
    Network,
    /// The Linux systems (WSL).
    Linux,
    /// The labels' line of dots.
    Labels,
    /// The tags' chips.
    Tags,
    /// The saved searches.
    Searches,
    /// The pages that plugins add.
    Plugins,
}

impl SidebarSection {
    /// Every section, in the order they come in: where you go first, then what finds things.
    pub const ALL: [SidebarSection; 10] = [
        SidebarSection::QuickAccess,
        SidebarSection::Pinned,
        SidebarSection::ThisPc,
        SidebarSection::CloudDrives,
        SidebarSection::Network,
        SidebarSection::Linux,
        SidebarSection::Plugins,
        SidebarSection::Labels,
        SidebarSection::Tags,
        SidebarSection::Searches,
    ];

    /// What the settings file keeps it by. Never translated, and never changed: an old file has it.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            SidebarSection::QuickAccess => "quickAccess",
            SidebarSection::Pinned => "pinned",
            SidebarSection::ThisPc => "thisPc",
            SidebarSection::CloudDrives => "cloudDrives",
            SidebarSection::Network => "network",
            SidebarSection::Linux => "linux",
            SidebarSection::Labels => "labels",
            SidebarSection::Tags => "tags",
            SidebarSection::Searches => "searches",
            SidebarSection::Plugins => "plugins",
        }
    }

    /// Its title, in English (the view translates it). `Settings::sidebar_folded` keeps a folded section by it.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            SidebarSection::QuickAccess => crate::english!("Quick access"),
            SidebarSection::Pinned => crate::english!("Pinned"),
            SidebarSection::ThisPc => crate::english!("This PC"),
            SidebarSection::CloudDrives => crate::english!("Cloud drives"),
            SidebarSection::Network => crate::english!("Network"),
            SidebarSection::Linux => crate::english!("Linux"),
            SidebarSection::Labels => crate::english!("Labels"),
            SidebarSection::Tags => crate::english!("Tags"),
            SidebarSection::Searches => crate::english!("Searches"),
            SidebarSection::Plugins => crate::english!("Plugins"),
        }
    }

    /// The custom title given to this section (`Settings::sidebar_section_names`), if any.
    #[must_use]
    pub fn custom_name(self, names: &BTreeMap<String, String>) -> Option<&str> {
        names
            .get(self.code())
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty())
    }

    /// Sets or clears this section's custom title. An empty name, or one matching `default_display` or the English
    /// title, removes the override so the built-in translated title is shown again.
    pub fn set_custom_name(self, names: &mut BTreeMap<String, String>, name: &str, default_display: &str) {
        let cleaned = crate::store::clean_pin_name(name);
        if cleaned.is_empty() || cleaned == default_display || cleaned == self.title() {
            names.remove(self.code());
        } else {
            names.insert(self.code().to_string(), cleaned);
        }
    }

    /// The section that a place is in once it is pinned, and until it is put in Quick access: Network for one on
    /// another computer, else Pinned.
    #[must_use]
    pub fn home_of_pin(place: &Location) -> Self {
        // A share is told by its path's text.
        if is_network_path(&place.text()) {
            SidebarSection::Network
        } else {
            SidebarSection::Pinned
        }
    }

    /// The section that the pinned place `place` is in: Quick access when it is one of `quick`
    /// ([`AppState::quick_pins`](crate::store::AppState::quick_pins)), else its home.
    #[must_use]
    pub fn of_pin(place: &Location, quick: &BTreeSet<String>) -> Self {
        if quick.contains(&*place.map_key()) {
            SidebarSection::QuickAccess
        } else {
            SidebarSection::home_of_pin(place)
        }
    }

    /// Every section, in the order `saved` (`Settings::sidebar_order`) gives them.
    #[must_use]
    pub fn in_order(saved: &[String]) -> Vec<Self> {
        let by_code = |code: String| Self::ALL.into_iter().find(|section| section.code() == code);
        whole_order(saved).into_iter().filter_map(by_code).collect()
    }

    /// Moves it in the order `saved` to where `target` stands, which makes room towards where it came from.
    pub fn take_place_of(self, target: Self, saved: &mut Vec<String>) {
        let mut order = whole_order(saved);
        let place = |section: Self| order.iter().position(|code| code == section.code());
        if let (Some(from), Some(to)) = (place(self), place(target)) {
            let moved = order.remove(from);
            order.insert(to, moved);
        }
        // The order they come in isn't kept, so that a section of a later version stands where that one has it.
        if order == Self::ALL.map(Self::code) {
            order.clear();
        }
        *saved = order;
    }
}

/// The codes in `saved`, each once, and those of the sections it doesn't have: each after the one that it comes after
/// when nothing was moved. A code this version doesn't know (a newer one wrote it) keeps its place.
fn whole_order(saved: &[String]) -> Vec<String> {
    let mut order: Vec<String> = Vec::new();
    for code in saved {
        if !order.contains(code) {
            order.push(code.clone());
        }
    }
    for (nth, section) in SidebarSection::ALL.into_iter().enumerate() {
        if order.iter().any(|code| code == section.code()) {
            continue;
        }
        let before = nth.checked_sub(1).and_then(|nth| SidebarSection::ALL.get(nth));
        let after = before.and_then(|before| order.iter().position(|code| code == before.code()));
        order.insert(after.map_or(0, |at| at + 1), section.code().to_owned());
    }
    order
}

/// File-system substrings used by virtual cloud mounts on Windows.
const CLOUD_FS_MARKERS: [&str; 17] = [
    "rclone",
    "googledrive",
    "drivefs",
    "raidrive",
    "pcloud",
    "boxfs",
    "box drive",
    "mountainduck",
    "cyberduck",
    "cryptomator",
    "seadrive",
    "koofr",
    "cloudfs",
    "webdav",
    "filen",
    "megafs",
    "dokan",
];

/// Whether a drive looks like a mounted cloud volume by its file system or (for fixed/unknown drives only) its label.
#[must_use]
pub fn is_cloud_drive(fixed_or_unknown: bool, fs: &str, label: &str) -> bool {
    let fs_low = fs.trim().to_ascii_lowercase();
    if CLOUD_FS_MARKERS.iter().any(|marker| fs_low.contains(marker)) {
        return true;
    }
    if fixed_or_unknown {
        let label_low = label.trim().to_ascii_lowercase();
        if label_low == "google drive"
            || label_low.ends_with(" - google drive")
            || label_low == "pcloud drive"
            || label_low == "box drive"
            || label_low == "proton drive"
        {
            return true;
        }
    }
    false
}

/// The sidebar section a drive belongs to after applying any manual override between `ThisPc` and `CloudDrives`.
#[must_use]
pub fn drive_section(
    path: &str,
    default_section: SidebarSection,
    overrides: &BTreeMap<String, String>,
) -> SidebarSection {
    if !matches!(default_section, SidebarSection::ThisPc | SidebarSection::CloudDrives) {
        return default_section;
    }
    let found = overrides
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(path))
        .map(|(_, v)| v.as_str());
    match found {
        Some("cloudDrives") => SidebarSection::CloudDrives,
        Some("thisPc") => SidebarSection::ThisPc,
        _ => default_section,
    }
}

/// Records or clears a manual section override (`ThisPc` <-> `CloudDrives`) for `path`.
pub fn set_drive_section(
    path: &str,
    default_section: SidebarSection,
    target: SidebarSection,
    overrides: &mut BTreeMap<String, String>,
) {
    if !matches!(default_section, SidebarSection::ThisPc | SidebarSection::CloudDrives)
        || !matches!(target, SidebarSection::ThisPc | SidebarSection::CloudDrives)
    {
        return;
    }
    overrides.retain(|k, _| !k.eq_ignore_ascii_case(path));
    if target != default_section {
        overrides.insert(path.to_string(), target.code().to_string());
    }
}

/// Orders `items` according to `saved` (case-insensitive key match), preserving relative order for any item not listed.
#[must_use]
pub fn order_drives<T>(items: Vec<T>, key: impl Fn(&T) -> &str, saved: &[String]) -> Vec<T> {
    order_by_keys(items, key, saved)
}

/// Orders built-in Quick access items according to `saved` (case-insensitive code match), preserving relative order for
/// any item not listed.
#[must_use]
pub fn order_quick<T>(items: Vec<T>, key: impl Fn(&T) -> &str, saved: &[String]) -> Vec<T> {
    order_by_keys(items, key, saved)
}

fn order_by_keys<T>(items: Vec<T>, key: impl Fn(&T) -> &str, saved: &[String]) -> Vec<T> {
    if saved.is_empty() {
        return items;
    }
    let mut slots: Vec<Option<T>> = items.into_iter().map(Some).collect();
    let mut ordered = Vec::with_capacity(slots.len());
    for wanted in saved {
        if let Some(pos) = slots
            .iter()
            .position(|slot| slot.as_ref().is_some_and(|item| key(item).eq_ignore_ascii_case(wanted)))
            && let Some(item) = slots.get_mut(pos).and_then(Option::take)
        {
            ordered.push(item);
        }
    }
    for item in slots.into_iter().flatten() {
        ordered.push(item);
    }
    ordered
}

/// Moves `from` to the position of `to` within `section_keys`, updating `saved` while keeping entries from other
/// sections or unplugged drives intact. Clears `saved` if the result matches `default_keys`.
pub fn reorder_drive(from: &str, to: &str, section_keys: &[String], default_keys: &[String], saved: &mut Vec<String>) {
    reorder_by_keys(from, to, section_keys, default_keys, saved);
}

/// Moves `from` to the position of `to` within `section_keys` for built-in Quick access items, keeping hidden or
/// currently absent entries intact. Clears `saved` if the result matches `default_keys`.
pub fn reorder_quick(from: &str, to: &str, section_keys: &[String], default_keys: &[String], saved: &mut Vec<String>) {
    reorder_by_keys(from, to, section_keys, default_keys, saved);
}

fn reorder_by_keys(from: &str, to: &str, section_keys: &[String], default_keys: &[String], saved: &mut Vec<String>) {
    let Some(from_idx) = section_keys.iter().position(|k| k.eq_ignore_ascii_case(from)) else {
        return;
    };
    let Some(to_idx) = section_keys.iter().position(|k| k.eq_ignore_ascii_case(to)) else {
        return;
    };
    if from_idx == to_idx {
        return;
    }
    let mut next = section_keys.to_vec();
    let moved = next.remove(from_idx);
    next.insert(to_idx, moved);

    let mut merged: Vec<String> = Vec::with_capacity(saved.len() + next.len());
    for entry in saved.iter() {
        if !merged.iter().any(|existing| existing.eq_ignore_ascii_case(entry)) {
            merged.push(entry.clone());
        }
    }

    let in_section = |k: &str| section_keys.iter().any(|s| s.eq_ignore_ascii_case(k));
    let mut next_iter = next.into_iter();
    let mut out = Vec::with_capacity(merged.len() + section_keys.len());
    for entry in merged {
        if in_section(&entry) {
            if let Some(replacement) = next_iter.next() {
                out.push(replacement);
            }
        } else {
            out.push(entry);
        }
    }
    out.extend(next_iter);

    if out.len() == default_keys.len() && out.iter().zip(default_keys).all(|(a, b)| a.eq_ignore_ascii_case(b)) {
        out.clear();
    }
    *saved = out;
}

/// Inserts `drive` into `saved` relative to `target_keys`, either before `before` or at the end of `target_keys`.
pub fn place_drive_before(drive: &str, before: Option<&str>, target_keys: &[String], saved: &mut Vec<String>) {
    if before.is_none() && target_keys.is_empty() {
        return;
    }
    saved.retain(|k| !k.eq_ignore_ascii_case(drive));
    let ensure_target_keys = |saved: &mut Vec<String>| {
        for key in target_keys {
            if !key.eq_ignore_ascii_case(drive) && !saved.iter().any(|existing| existing.eq_ignore_ascii_case(key)) {
                saved.push(key.clone());
            }
        }
    };
    if let Some(next_key) = before {
        ensure_target_keys(saved);
        if let Some(at) = saved.iter().position(|k| k.eq_ignore_ascii_case(next_key)) {
            saved.insert(at, drive.to_string());
        } else {
            saved.push(drive.to_string());
        }
    } else {
        let has_target = target_keys
            .iter()
            .any(|tk| saved.iter().any(|existing| existing.eq_ignore_ascii_case(tk)));
        if has_target {
            ensure_target_keys(saved);
            saved.push(drive.to_string());
        }
    }
}

/// A part of the sidebar that can be hidden: a place, or a whole section.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SidebarPart {
    /// The files opened lately.
    Recent,
    /// The photos and videos.
    Gallery,
    /// One of Windows' known folders, in Quick access.
    Known(KnownId),
    /// The Recycle Bin, under the drives.
    RecycleBin,
    /// A drive or a Linux system, by its root: `E:\`, `\\wsl.localhost\Ubuntu`. A cloud drive, by its folder.
    Drive(String),
    /// A plugin's page.
    Plugin(OfPlugin),
    /// A section, with all that is in it.
    Section(SidebarSection),
}

impl SidebarPart {
    /// What the settings file keeps it by. Never translated, and never changed: an old file has it.
    #[must_use]
    pub fn code(&self) -> &str {
        match self {
            SidebarPart::Recent => "recent",
            SidebarPart::Gallery => "gallery",
            SidebarPart::Known(KnownId::Home) => "home",
            SidebarPart::Known(KnownId::Desktop) => "desktop",
            SidebarPart::Known(KnownId::Documents) => "documents",
            SidebarPart::Known(KnownId::Downloads) => "downloads",
            SidebarPart::Known(KnownId::Pictures) => "pictures",
            SidebarPart::Known(KnownId::Music) => "music",
            SidebarPart::Known(KnownId::Videos) => "videos",
            SidebarPart::RecycleBin => "recycleBin",
            SidebarPart::Drive(root) => root,
            SidebarPart::Plugin(place) => place.text(),
            SidebarPart::Section(section) => section.code(),
        }
    }

    fn matches_code(&self, code: &str) -> bool {
        match self {
            SidebarPart::Drive(root) => code.eq_ignore_ascii_case(root),
            _ => code == self.code(),
        }
    }

    /// Whether `hidden` (`Settings::sidebar_hidden`) has it.
    #[must_use]
    pub fn is_hidden(&self, hidden: &[String]) -> bool {
        hidden.iter().any(|code| self.matches_code(code))
    }

    /// Puts it in `hidden`, or takes it out. A code this version doesn't know (a newer one wrote it) stays.
    pub fn set_hidden(&self, hidden: &mut Vec<String>, hide: bool) {
        hidden.retain(|code| !self.matches_code(code));
        if hide {
            hidden.push(self.code().to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_part_has_a_code_of_its_own() {
        let known = [
            KnownId::Home,
            KnownId::Desktop,
            KnownId::Documents,
            KnownId::Downloads,
            KnownId::Pictures,
            KnownId::Music,
            KnownId::Videos,
        ];
        let parts: Vec<SidebarPart> = [SidebarPart::Recent, SidebarPart::Gallery, SidebarPart::RecycleBin]
            .into_iter()
            .chain(known.map(SidebarPart::Known))
            .chain(SidebarSection::ALL.map(SidebarPart::Section))
            .chain(["E:\\", "\\\\wsl.localhost\\Ubuntu"].map(|root| SidebarPart::Drive(root.into())))
            .chain(OfPlugin::new("git", "Plugins").map(SidebarPart::Plugin))
            .collect();
        let codes: std::collections::HashSet<&str> = parts.iter().map(SidebarPart::code).collect();
        assert_eq!(codes.len(), parts.len());
    }

    #[test]
    fn each_section_has_a_code_and_a_title_of_its_own() {
        let set = |of: fn(SidebarSection) -> &'static str| -> std::collections::HashSet<&str> {
            SidebarSection::ALL.into_iter().map(of).collect()
        };
        for names in [set(SidebarSection::code), set(SidebarSection::title)] {
            assert_eq!(names.len(), SidebarSection::ALL.len());
        }
    }

    #[test]
    fn a_section_takes_the_place_of_another_and_the_order_they_come_in_is_not_kept() {
        use SidebarSection::{
            CloudDrives, Labels, Linux, Network, Pinned, Plugins, QuickAccess, Searches, Tags, ThisPc,
        };
        let mut saved = Vec::new();
        assert_eq!(SidebarSection::in_order(&saved), SidebarSection::ALL);
        // From above it goes below the one whose place it takes, and from below above it.
        QuickAccess.take_place_of(ThisPc, &mut saved);
        let order = [
            Pinned,
            ThisPc,
            QuickAccess,
            CloudDrives,
            Network,
            Linux,
            Plugins,
            Labels,
            Tags,
            Searches,
        ];
        assert_eq!(SidebarSection::in_order(&saved), order);
        Searches.take_place_of(Pinned, &mut saved);
        let order = [
            Searches,
            Pinned,
            ThisPc,
            QuickAccess,
            CloudDrives,
            Network,
            Linux,
            Plugins,
            Labels,
            Tags,
        ];
        assert_eq!(SidebarSection::in_order(&saved), order);
        Searches.take_place_of(Searches, &mut saved);
        assert_eq!(SidebarSection::in_order(&saved), order);
        // Both back where they came from.
        Searches.take_place_of(Tags, &mut saved);
        QuickAccess.take_place_of(Pinned, &mut saved);
        assert_eq!(saved, Vec::<String>::new());
    }

    #[test]
    fn a_section_the_kept_order_lacks_stands_after_the_one_it_comes_after_and_an_unknown_one_keeps_its_place() {
        use SidebarSection::{
            CloudDrives, Labels, Linux, Network, Pinned, Plugins, QuickAccess, Searches, Tags, ThisPc,
        };
        let mut saved = ["tags", "from a newer Glint", "thisPc", "pinned", "tags"]
            .map(String::from)
            .to_vec();
        let order = [
            QuickAccess,
            Tags,
            Searches,
            ThisPc,
            CloudDrives,
            Network,
            Linux,
            Plugins,
            Labels,
            Pinned,
        ];
        assert_eq!(SidebarSection::in_order(&saved), order);
        Pinned.take_place_of(QuickAccess, &mut saved);
        let order = [
            Pinned,
            QuickAccess,
            Tags,
            Searches,
            ThisPc,
            CloudDrives,
            Network,
            Linux,
            Plugins,
            Labels,
        ];
        assert_eq!(SidebarSection::in_order(&saved), order);
        let at = |code: &str| saved.iter().position(|kept| kept == code);
        assert!(at("searches") < at("from a newer Glint") && at("from a newer Glint") < at("thisPc"));
    }

    #[test]
    fn a_part_is_hidden_once_and_shown_again_and_an_unknown_code_is_kept() {
        let music = SidebarPart::Known(KnownId::Music);
        let mut hidden = vec!["from a newer Glint".to_string()];
        assert!(!music.is_hidden(&hidden));
        music.set_hidden(&mut hidden, true);
        music.set_hidden(&mut hidden, true);
        assert_eq!(hidden, ["from a newer Glint", "music"]);
        assert!(music.is_hidden(&hidden) && !SidebarPart::Section(SidebarSection::Labels).is_hidden(&hidden));
        music.set_hidden(&mut hidden, false);
        assert_eq!(hidden, ["from a newer Glint"]);

        // Drive paths match ASCII case-insensitively.
        let mut drive_hidden = vec!["e:\\".to_string()];
        let upper = SidebarPart::Drive("E:\\".into());
        assert!(upper.is_hidden(&drive_hidden));
        upper.set_hidden(&mut drive_hidden, true);
        assert_eq!(drive_hidden, ["E:\\"]);
        SidebarPart::Drive("e:\\".into()).set_hidden(&mut drive_hidden, false);
        assert_eq!(drive_hidden, Vec::<String>::new());
    }

    #[test]
    fn cloud_drives_are_detected_by_fs_or_fixed_label_and_not_plain_disks() {
        assert!(is_cloud_drive(true, "FUSE-rclone", "Medien"));
        assert!(is_cloud_drive(false, "Dokan", "Cloud"));
        assert!(is_cloud_drive(true, "FAT32", "Google Drive"));
        assert!(is_cloud_drive(true, "NTFS", "user@example.com - Google Drive"));
        assert!(is_cloud_drive(true, "NTFS", "pCloud Drive"));
        assert!(is_cloud_drive(true, "NTFS", "Box Drive"));
        assert!(is_cloud_drive(true, "NTFS", "Proton Drive"));
        assert!(!is_cloud_drive(false, "NTFS", "Google Drive"), "USB stick stays local");
        assert!(!is_cloud_drive(true, "NTFS", "Windows"));
        assert!(!is_cloud_drive(true, "NTFS", "TOSHIBA EXT"));
        assert!(!is_cloud_drive(true, "exFAT", ""));
        assert!(!is_cloud_drive(true, "ReFS", "Data"));
    }

    #[test]
    fn drive_section_overrides_only_switch_between_this_pc_and_cloud_drives() {
        let mut overrides = BTreeMap::new();
        assert_eq!(
            drive_section("G:\\", SidebarSection::ThisPc, &overrides),
            SidebarSection::ThisPc
        );
        set_drive_section(
            "G:\\",
            SidebarSection::ThisPc,
            SidebarSection::CloudDrives,
            &mut overrides,
        );
        assert_eq!(
            drive_section("g:\\", SidebarSection::ThisPc, &overrides),
            SidebarSection::CloudDrives
        );
        set_drive_section("G:\\", SidebarSection::ThisPc, SidebarSection::ThisPc, &mut overrides);
        assert_eq!(overrides, BTreeMap::new(), "returning to default clears the override");

        // Network and WSL stay in their own sections.
        set_drive_section(
            "Z:\\",
            SidebarSection::Network,
            SidebarSection::CloudDrives,
            &mut overrides,
        );
        assert_eq!(overrides, BTreeMap::new());
        overrides.insert("Z:\\".into(), "cloudDrives".into());
        assert_eq!(
            drive_section("Z:\\", SidebarSection::Network, &overrides),
            SidebarSection::Network
        );
        // Invalid override value falls back to default.
        overrides.insert("D:\\".into(), "invalid".into());
        assert_eq!(
            drive_section("D:\\", SidebarSection::ThisPc, &overrides),
            SidebarSection::ThisPc
        );
    }

    #[test]
    fn drives_are_ordered_reordered_and_placed_preserving_unplugged_entries() {
        let items = vec!["C:\\", "D:\\", "G:\\"];
        assert_eq!(
            order_drives(items.clone(), |s| s, &["g:\\".into(), "c:\\".into()]),
            ["G:\\", "C:\\", "D:\\"]
        );
        assert_eq!(order_drives(items, |s| s, &[]), ["C:\\", "D:\\", "G:\\"]);

        let section = ["C:\\", "D:\\", "G:\\"].map(String::from);
        let defaults = section.clone();
        let mut saved = vec!["U:\\".to_string(), "M:\\".to_string(), "c:\\".to_string()];
        reorder_drive("G:\\", "D:\\", &section, &defaults, &mut saved);
        assert_eq!(saved, ["U:\\", "M:\\", "C:\\", "G:\\", "D:\\"]);

        // Reordering back to default with no extra drives clears saved order.
        let mut only = Vec::new();
        reorder_drive("G:\\", "D:\\", &section, &defaults, &mut only);
        assert_eq!(only, ["C:\\", "G:\\", "D:\\"]);
        let current = only.clone();
        reorder_drive("G:\\", "D:\\", &current, &defaults, &mut only);
        assert_eq!(only, Vec::<String>::new());

        // Same key or unknown key is a no-op.
        let mut unchanged = vec!["G:\\".to_string(), "C:\\".to_string()];
        reorder_drive("C:\\", "C:\\", &section, &defaults, &mut unchanged);
        reorder_drive("Z:\\", "C:\\", &section, &defaults, &mut unchanged);
        assert_eq!(unchanged, ["G:\\", "C:\\"]);

        // Placing before a target or at the end of a section that already participates in custom order.
        let mut placed = vec!["E:\\".to_string(), "M:\\".to_string()];
        let clouds = ["E:\\", "M:\\"].map(String::from);
        place_drive_before("G:\\", Some("M:\\"), &clouds, &mut placed);
        assert_eq!(placed, ["E:\\", "G:\\", "M:\\"]);
        place_drive_before("G:\\", None, &clouds, &mut placed);
        assert_eq!(placed, ["E:\\", "M:\\", "G:\\"]);

        // An empty target slice with no anchor preserves the existing order instead of deleting the drive.
        let mut kept = vec!["C:\\".to_string(), "G:\\".to_string(), "D:\\".to_string()];
        place_drive_before("G:\\", None, &[], &mut kept);
        assert_eq!(kept, ["C:\\", "G:\\", "D:\\"]);
    }

    #[test]
    fn section_custom_names_clean_and_clear_on_default_or_empty() {
        let mut names = BTreeMap::new();
        assert_eq!(SidebarSection::ThisPc.custom_name(&names), None);
        SidebarSection::ThisPc.set_custom_name(&mut names, "  Festplatten  ", "Dieser PC");
        assert_eq!(SidebarSection::ThisPc.custom_name(&names), Some("Festplatten"));
        SidebarSection::ThisPc.set_custom_name(&mut names, "   ", "Dieser PC");
        assert_eq!(names, BTreeMap::new());
        SidebarSection::ThisPc.set_custom_name(&mut names, "Festplatten", "Dieser PC");
        SidebarSection::ThisPc.set_custom_name(&mut names, "Dieser PC", "Dieser PC");
        assert_eq!(names, BTreeMap::new());
        SidebarSection::ThisPc.set_custom_name(&mut names, "Festplatten", "Dieser PC");
        SidebarSection::ThisPc.set_custom_name(&mut names, "This PC", "Dieser PC");
        assert_eq!(names, BTreeMap::new());
    }

    #[test]
    fn quick_access_items_are_ordered_and_cleared_when_returned_to_default() {
        let items = vec!["recent", "gallery", "desktop", "documents", "downloads"];
        let saved = ["downloads", "recent"].map(String::from).to_vec();
        assert_eq!(
            order_quick(items, |s| s, &saved),
            ["downloads", "recent", "gallery", "desktop", "documents"]
        );

        let visible = ["recent", "desktop", "documents", "downloads"].map(String::from);
        let defaults = visible.clone();
        let mut kept = vec!["gallery".to_string(), "recent".to_string()];
        reorder_quick("downloads", "desktop", &visible, &defaults, &mut kept);
        assert_eq!(kept, ["gallery", "recent", "downloads", "desktop", "documents"]);

        // Without extra entries, moving back to default clears saved order.
        let mut only = Vec::new();
        reorder_quick("downloads", "desktop", &visible, &defaults, &mut only);
        assert_eq!(only, ["recent", "downloads", "desktop", "documents"]);
        let current = only.clone();
        reorder_quick("downloads", "documents", &current, &defaults, &mut only);
        assert_eq!(only, Vec::<String>::new());
    }
}
