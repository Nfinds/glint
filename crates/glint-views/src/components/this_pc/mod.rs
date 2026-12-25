//! This PC: the known folders, unless the settings leave them out, then every drive with its space and quick actions.
//!
//! [`ThisPc`] is shown while the pane's tab is This PC. The drives and known folders are the explorer model's; tiles
//! are `KnownTile` and `DriveTile`. Every tile is a tab stop; the arrows move by tile
//! and row (reversed in Arabic) and Enter opens one. A click opens it in this pane, a middle click in a new tab, a
//! right click or the menu key emits [`ThisPcEvent::ContextMenu`]. Files dragged over a tile light it and a drop copies, moves
//! or links them in. The instant search card reads the service's state from `IndexModel`. The disk-usage map, recent
//! changes and duplicates are the window's; this view only says which drive was asked for.

mod model;
mod tiles;

#[cfg(test)]
mod tests;

use crate::components::cursor::{asks_for_menu, menu_under};
use crate::components::status_bar::index::{self, IndexModel, shared_model};
use crate::explorer::{Drive, DriveKind, Explorer, ExplorerEvent, KnownId, NavOptions, Tab, TabId, drive_name};
use crate::kit::prelude::*;
use crate::platform::dragdrop::Answer;
use crate::state::UiState;
use crate::{actions, drops, i18n, state, t, theme};
use glint_core::fsx::CloudDrive;
use glint_model::format::format_size;
use glint_model::location::Location;
use glint_model::sidebar::{SidebarSection, order_drives};
pub(crate) use model::is_ejectable;
use model::{FolderCards, Step, card_width};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

/// What This PC asks the window to do: the menus and windows that belong to other parts of the app.
#[derive(Clone, Debug)]
pub enum ThisPcEvent {
    /// A right click or the menu key on a folder or drive tile: the window's menu for `path`, at `position` in the
    /// window.
    ContextMenu { path: Location, position: Point<Pixels> },
    /// "Recent changes" on a drive: its timeline.
    RecentChanges { path: String },
    /// "Map disk usage" on a drive: the drive was opened in `tab`; show that tab's usage map, unless it's on.
    DiskUsage { tab: TabId },
}

impl EventEmitter<ThisPcEvent> for ThisPc {}

/// A known folder's tile: Home, Desktop, Documents…
struct KnownTile {
    id: KnownId,
    name: SharedString,
    path: Location,
    focus: FocusHandle,
}

/// A drive's tile, with what its numbers say. Built when the drives change, not per frame.
struct DriveTile {
    path: Location,
    kind: DriveKind,
    /// True for mounted virtual cloud drives and registered cloud folders.
    cloud: bool,
    title: SharedString,
    /// The free space and size as text, or the path for a WSL distribution, or the file system, or "Not ready".
    subtitle: SharedString,
    /// The file system, shown as a badge (not for WSL).
    fs: String,
    total: u64,
    free: u64,
    percent: u32,
    focus: FocusHandle,
}

impl DriveTile {
    fn new(drive: &Drive, focus: FocusHandle, cloud: bool) -> Self {
        let wsl = drive.kind == DriveKind::Wsl;
        let subtitle: SharedString = if wsl {
            drive.path.clone().into()
        } else {
            let sized = free_of(drive.total, drive.free);
            if !sized.is_empty() {
                sized
            } else if !drive.fs.is_empty() {
                drive.fs.clone().into()
            } else {
                t!("Not ready")
            }
        };
        DriveTile {
            // glint-core names a drive by its text.
            path: Location::parse(&drive.path),
            kind: drive.kind,
            cloud,
            title: drive_name(drive).into(),
            subtitle,
            fs: drive.fs.clone(),
            total: drive.total,
            free: drive.free,
            percent: model::used_percent(drive.total, drive.free),
            focus,
        }
    }

    fn cloud_folder(cloud: &CloudDrive, focus: FocusHandle) -> Self {
        let path = Location::from_path(&cloud.path);
        let subtitle = SharedString::from(path.text().into_owned());
        DriveTile {
            path,
            kind: DriveKind::Fixed,
            cloud: true,
            title: SharedString::from(cloud.name.clone()),
            subtitle,
            fs: String::new(),
            total: 0,
            free: 0,
            percent: 0,
            focus,
        }
    }
}

/// A grouped section of drive tiles on This PC (local drives, cloud drives, network, Linux).
struct DriveSection {
    section: SidebarSection,
    title: SharedString,
    totals: Option<model::Totals>,
    range: Range<usize>,
}

/// This PC's view of the explorer. One per pane: the pane shows This PC while its tab is This PC.
pub struct ThisPc {
    /// The pane (0 or 1) this view is in: its tab is where clicks navigate.
    pane: usize,
    /// Has the keyboard while no tile does.
    focus: FocusHandle,
    /// Whether the known folders are shown (the settings).
    shows_folders: bool,
    /// Their tiles, none where they aren't shown.
    known: Vec<KnownTile>,
    drives: Vec<DriveTile>,
    sections: Vec<DriveSection>,
    /// The width of the content, measured while painting: the arrow keys need the columns of each grid.
    width: Rc<Cell<Pixels>>,
    /// The page's scroll: the arrow keys bring the focused tile into view.
    scroll: ScrollHandle,
    /// Where each folder tile and each drive section's tiles were painted last, in window pixels.
    folder_bounds: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    section_bounds: Vec<Rc<RefCell<Vec<Bounds<Pixels>>>>>,
    /// Registered cloud drive folders found on this PC (e.g. Proton Drive, iCloud Drive).
    clouds: Vec<CloudDrive>,
    clouds_reading: bool,
    /// The tile (by its index, folders first) that files dragged over would drop into, while a drop there is
    /// taken. The tiles light from it; it's shared with their paint closures.
    drop_over: drops::Lit,
    /// Instant search's state, for the card.
    index: Entity<IndexModel>,
    /// The offer of instant search was closed here. The saved state remembers that ([`OFFER_CLOSED`]), except in a
    /// secondary window, which changes nothing there.
    offer_closed: bool,
    /// Sidebar settings this view last built tiles from.
    last_drive_order: Vec<String>,
    last_drive_sections: BTreeMap<String, String>,
    last_section_names: BTreeMap<String, String>,
    last_clouds_in_sidebar: bool,
    _subscriptions: Vec<Subscription>,
}

/// The notice that remembers, in the saved state, that the offer of instant search was closed (issue #94).
const OFFER_CLOSED: &str = "this-pc-offer-closed";

/// The hover group of a folder tile: its picture lifts while the pointer is on the tile.
const FOLDER_GROUP: &str = "this-pc-folder";

impl ThisPc {
    /// This PC for `pane`, from the drives and folders the explorer already holds.
    pub fn new(pane: usize, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = crate::explorer::explorer(cx);
        let index = shared_model(cx);
        let subscriptions = vec![
            cx.observe(&index, |_, _, cx| cx.notify()),
            cx.observe(&explorer, |_, _, cx| cx.notify()),
            cx.observe_global::<UiState>(|this, cx| {
                let Some(s) = state::try_settings(cx) else {
                    return;
                };
                let clouds_turned_on = s.clouds.in_sidebar && !this.last_clouds_in_sidebar;
                if this.shows_folders != s.this_pc.folders
                    || s.sidebar_drive_order != this.last_drive_order
                    || s.sidebar_drive_sections != this.last_drive_sections
                    || s.sidebar_section_names != this.last_section_names
                    || s.clouds.in_sidebar != this.last_clouds_in_sidebar
                {
                    this.rebuild(cx);
                }
                if clouds_turned_on {
                    this.read_clouds(cx);
                }
            }),
            cx.subscribe(&explorer, |this, _, event: &ExplorerEvent, cx| {
                if matches!(event, ExplorerEvent::DrivesChanged | ExplorerEvent::KnownFoldersChanged) {
                    this.rebuild(cx);
                    if matches!(event, ExplorerEvent::DrivesChanged) {
                        this.read_clouds(cx);
                    }
                }
            }),
        ];
        let mut this = ThisPc {
            pane,
            focus: cx.focus_handle(),
            shows_folders: true,
            known: Vec::new(),
            drives: Vec::new(),
            sections: Vec::new(),
            width: Rc::new(Cell::new(px(0.))),
            scroll: ScrollHandle::new(),
            folder_bounds: Rc::new(RefCell::new(Vec::new())),
            section_bounds: Vec::new(),
            clouds: Vec::new(),
            clouds_reading: false,
            drop_over: drops::Lit::default(),
            index,
            offer_closed: false,
            last_drive_order: Vec::new(),
            last_drive_sections: BTreeMap::new(),
            last_section_names: BTreeMap::new(),
            last_clouds_in_sidebar: false,
            _subscriptions: subscriptions,
        };
        this.rebuild(cx);
        this.read_clouds(cx);
        this
    }

    /// Reads registered cloud drive folders when cloud drives are enabled in settings.
    fn read_clouds(&mut self, cx: &mut Context<Self>) {
        let enabled = crate::state::try_settings(cx).is_some_and(|s| s.clouds.in_sidebar);
        if self.clouds_reading || !enabled || cx.try_global::<crate::core_bridge::Core>().is_none() {
            return;
        }
        self.clouds_reading = true;
        let reading = glint_core::fsx::cloud_drives();
        cx.spawn(async move |this, cx| {
            let found = crate::core_bridge::call(reading).await;
            this.update(cx, |this, cx| {
                this.clouds_reading = false;
                if let Ok(found) = found
                    && this.clouds != found
                {
                    this.clouds = found;
                    this.rebuild(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    #[cfg(test)]
    pub(crate) fn set_clouds(&mut self, clouds: Vec<CloudDrive>, cx: &mut Context<Self>) {
        self.clouds = clouds;
        self.rebuild(cx);
    }

    /// Makes the tiles from the explorer's folders and drives. Tiles keep their focus handles across a rebuild, so
    /// the keyboard stays where it was.
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        self.shows_folders = state::settings(cx).this_pc.folders;
        let (known, drives) = {
            let explorer = crate::explorer::explorer(cx);
            let explorer = explorer.read(cx);
            let known = if self.shows_folders {
                explorer.known_folders().clone()
            } else {
                Arc::default()
            };
            (known, explorer.drives().clone())
        };
        let (drive_order, drive_sections, section_names, clouds_in_sidebar) = crate::state::try_settings(cx)
            .map(|s| {
                (
                    s.sidebar_drive_order.clone(),
                    s.sidebar_drive_sections.clone(),
                    s.sidebar_section_names.clone(),
                    s.clouds.in_sidebar,
                )
            })
            .unwrap_or_default();
        let old_known: Vec<FocusHandle> = self.known.iter().map(|k| k.focus.clone()).collect();
        let known_tiles: Vec<KnownTile> = known
            .iter()
            .enumerate()
            .map(|(i, k)| KnownTile {
                id: k.id,
                name: known_name(k.id),
                path: Location::from_path(&k.path),
                focus: old_known
                    .get(i)
                    .cloned()
                    .unwrap_or_else(|| cx.focus_handle().tab_stop(true)),
            })
            .collect();

        let old_drives: Vec<(Location, FocusHandle)> =
            self.drives.iter().map(|d| (d.path.clone(), d.focus.clone())).collect();
        let clouds = if clouds_in_sidebar { self.clouds.as_slice() } else { &[] };
        let (drive_tiles, sections) = build_drive_sections(
            &drives,
            clouds,
            &drive_order,
            &drive_sections,
            &section_names,
            &old_drives,
            cx,
        );

        self.known = known_tiles;
        self.drives = drive_tiles;
        self.section_bounds
            .resize_with(sections.len(), || Rc::new(RefCell::new(Vec::new())));
        self.sections = sections;
        self.last_drive_order = drive_order;
        self.last_drive_sections = drive_sections;
        self.last_section_names = section_names;
        self.last_clouds_in_sidebar = clouds_in_sidebar;
        cx.notify();
    }

    /// Gives the page the keyboard, on no tile yet: an arrow goes to the first.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    /// Whether the page or one of its tiles has the keyboard (the workspace moves it on when This PC gives way to a
    /// folder).
    #[must_use]
    pub fn has_focus(&self, window: &Window) -> bool {
        self.focus.is_focused(window) || self.focused_tile(window).is_some()
    }

    /// Every tile's focus handle, folders first.
    fn focus_handles(&self) -> impl Iterator<Item = &FocusHandle> {
        self.known
            .iter()
            .map(|k| &k.focus)
            .chain(self.drives.iter().map(|d| &d.focus))
    }

    /// The tile that has the keyboard, by its index (folders first).
    fn focused_tile(&self, window: &Window) -> Option<usize> {
        self.focus_handles().position(|focus| focus.is_focused(window))
    }

    /// The focus handle of the tile at `index` (folders first).
    fn focus_at(&self, index: usize) -> Option<&FocusHandle> {
        let known = self.known.len();
        if index < known {
            self.known.get(index).map(|k| &k.focus)
        } else {
            self.drives.get(index - known).map(|d| &d.focus)
        }
    }

    /// Where the tile of the folder or drive at `path` was painted last, if it has one: where a flight into it
    /// begins and one out of it ends ([`crate::stage`]).
    #[must_use]
    pub fn spot_of(&self, path: &Path) -> Option<Bounds<Pixels>> {
        let path = Location::from_path(path);
        if let Some(index) = self.known.iter().position(|tile| tile.path.same(&path)) {
            return self.folder_bounds.borrow().get(index).copied();
        }
        let index = self.drives.iter().position(|tile| tile.path.same(&path))?;
        self.bounds_of_drive(index)
    }

    fn bounds_of_drive(&self, drive_index: usize) -> Option<Bounds<Pixels>> {
        for (sec_idx, sec) in self.sections.iter().enumerate() {
            if sec.range.contains(&drive_index) {
                return self
                    .section_bounds
                    .get(sec_idx)?
                    .borrow()
                    .get(drive_index - sec.range.start)
                    .copied();
            }
        }
        None
    }

    /// The path a tile opens, by its index (folders first).
    fn path_at(&self, index: usize) -> Option<Location> {
        let known = self.known.len();
        if index < known {
            self.known.get(index).map(|k| k.path.clone())
        } else {
            self.drives.get(index - known).map(|d| d.path.clone())
        }
    }

    /// The number of columns of the folders' grid and of the drives' grid, at the width last painted.
    fn columns(&self, window: &Window) -> (usize, usize) {
        let rem = f32::from(window.rem_size());
        let width = f32::from(self.width.get());
        (
            FolderCards::of(self.known.len(), width, rem).columns(width, rem),
            model::grid_columns(width, model::DRIVE_TILE_REM * rem, model::DRIVE_GAP_REM * rem),
        )
    }

    /// Opens a folder or drive in this pane (`navigate`): the pane is made the active one first, as a click in
    /// it does.
    fn open(&self, path: &Location, cx: &mut Context<Self>) {
        let pane = self.pane;
        let explorer = crate::explorer::explorer(cx);
        explorer.update(cx, |explorer, cx| {
            explorer.focus_pane(pane, cx);
            let tab = explorer.pane_tab_id(pane);
            explorer.navigate(path.clone(), NavOptions::in_tab(tab), cx);
        });
    }

    /// A middle click: the folder opens in a new tab beside this pane's.
    fn open_in_new_tab(&self, path: &Location, cx: &mut Context<Self>) {
        let pane = self.pane;
        let explorer = crate::explorer::explorer(cx);
        explorer.update(cx, |explorer, cx| {
            explorer.focus_pane(pane, cx);
            explorer.open_in_new_tab(path.clone(), cx);
        });
    }

    /// "Map disk usage": opens the drive in this pane's tab, then asks the window to show its usage map.
    fn map_usage(&self, path: Location, cx: &mut Context<Self>) {
        let pane = self.pane;
        let explorer = crate::explorer::explorer(cx);
        let tab = explorer.update(cx, |explorer, cx| {
            explorer.focus_pane(pane, cx);
            let tab = explorer.pane_tab_id(pane);
            explorer.navigate(path, NavOptions::in_tab(tab), cx);
            tab
        });
        cx.emit(ThisPcEvent::DiskUsage { tab });
    }

    /// Whether the offer of instant search was closed, in this run or an earlier one.
    fn is_offer_closed(&self, cx: &App) -> bool {
        self.offer_closed || crate::persistence::app(cx).is_some_and(|app| app.notices.contains_key(OFFER_CLOSED))
    }

    /// Takes the offer of instant search away for good. The status bar and Settings still turn it on.
    fn close_offer(&mut self, cx: &mut Context<Self>) {
        self.offer_closed = true;
        crate::persistence::first_notice(cx, OFFER_CLOSED, "1");
        // This PC in another pane has the offer too, and is drawn again with the index.
        self.index.update(cx, |_, cx| cx.notify());
    }

    /// The instant search card, or nothing when there is nothing to offer or say.
    fn render_index_card(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let card = model::card(self.index.read(cx).info())?;
        let offer = card.words == model::Words::Offer;
        if offer && self.is_offer_closed(cx) {
            return None;
        }
        let text: SharedString = match &card.words {
            model::Words::Offer => {
                t!(
                    "Turn on instant search to find files on every drive in milliseconds and see folder sizes as they open."
                )
            }
            model::Words::Starting => t!("Instant search is starting…"),
            model::Words::Drives { reading, failed } => {
                let reading = reading.iter().map(|(volume, percent)| match percent {
                    Some(percent) => t!(
                        "Indexing {volume} {percent}%…",
                        volume = volume.clone(),
                        percent = *percent
                    ),
                    None => t!("Indexing {volume}…", volume = volume.clone()),
                });
                let failed = failed
                    .iter()
                    .map(|volume| t!("{volume} couldn't be indexed", volume = volume.clone()));
                i18n::join(&reading.chain(failed).collect::<Vec<_>>(), i18n::Separator::Dot).into()
            }
        };
        let lead = if card.busy {
            Spinner::new().small().color(t.primary).into_any_element()
        } else {
            icon(IconName::Zap).size_4().text_color(t.primary).into_any_element()
        };
        // While a turn from this card or another view is under way, the button is disabled and spins.
        let turning = self.index.read(cx).turning();
        let button = card.button.map(|which| {
            let label = match which {
                model::Button::TurnOn => t!("Turn on instant search"),
                model::Button::Retry => t!("Retry"),
            };
            Button::new("this-pc-instant-search-button")
                .primary()
                .small()
                .icon(IconName::ShieldCheck)
                .label(label)
                .loading(turning)
                .disabled(turning)
                .tooltip(t!("Windows asks for administrator approval"))
                // "Turn on instant search" and "Retry" both turn it on, or start it again.
                .on_click(|_: &ClickEvent, window, cx| index::turn_on(window, cx).detach())
        });
        let close = offer.then(|| {
            Button::new("this-pc-instant-search-close")
                .ghost()
                .xsmall()
                .icon(IconName::X)
                .accessibility_label(t!("Don't offer this again"))
                .tooltip(t!("Don't offer this again (Settings → Instant search)"))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_offer(cx)))
        });
        Some(
            row_start()
                .id("this-pc-instant-search")
                .role(Role::Status)
                .aria_label(text.clone())
                .test_support()
                .items_center()
                .gap(space(3.))
                .rounded(theme::size::RADIUS_LG)
                .border_1()
                .border_color(t.border)
                .bg(t.primary.opacity(0.05))
                .px(space(4.))
                .py(space(3.))
                .child(div().flex_none().child(lead))
                .child(div().min_w_0().flex_1().text_size(theme::size::SM).child(text))
                .children(button)
                .children(close)
                .into_any_element(),
        )
    }

    /// Scrolls the page so the tile at `index` is wholly in view. The tiles' places are the ones painted last,
    /// which is what the person is looking at.
    fn reveal(&self, index: usize) {
        let known = self.known.len();
        let tile = if index < known {
            self.folder_bounds.borrow().get(index).copied()
        } else {
            self.bounds_of_drive(index - known)
        };
        let Some(tile) = tile else {
            return;
        };
        let view = self.scroll.bounds();
        let mut offset = self.scroll.offset();
        if tile.top() < view.top() {
            offset.y += view.top() - tile.top();
        } else if tile.bottom() > view.bottom() {
            offset.y -= tile.bottom() - view.bottom();
        }
        self.scroll.set_offset(offset);
    }

    /// Files dragged over a tile (every tile hears every move): while the pointer is over it and a drop would be
    /// taken, the tile lights and the drag's words say what the drop does there; otherwise the drop is refused.
    fn drag_over_tile(
        &mut self,
        index: usize,
        dest: &Location,
        name: &str,
        disc: bool,
        event: &DragMoveEvent<ExternalPaths>,
        cx: &mut Context<Self>,
    ) {
        if !drops::are_over(event, cx) {
            self.drop_over.leave(index, cx);
            return;
        }
        if model::drop_accepted(drops::dragged(event), dest, disc) {
            drops::answer(cx, Answer::Accept(drops::into_folder(name, &dest.to_path_buf())));
            self.drop_over.enter(index, cx);
        } else {
            drops::answer(cx, Answer::Refuse);
            self.drop_over.leave(index, cx);
        }
    }

    /// Files dropped on a tile go into its folder: copied, moved or linked, as the drop says. The explorer says how
    /// it went.
    fn drop_on_tile(&mut self, dest: &Location, disc: bool, dropped: &ExternalPaths, cx: &mut Context<Self>) {
        self.drop_over.clear();
        cx.notify();
        if !model::drop_accepted(dropped.paths(), dest, disc) {
            return;
        }
        let (dest, paths) = (dest.to_path_buf(), dropped.paths().to_vec());
        let Some(action) = drops::action(&paths, &dest, cx) else {
            return;
        };
        let explorer = crate::explorer::explorer(cx);
        explorer.update(cx, |_, cx| Explorer::drop_files(paths, &dest, action, cx).detach());
    }

    /// Puts the keyboard on the tile at `index` (folders first), and the tile in view.
    fn go_to_tile(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(focus) = self.focus_at(index) {
            focus.focus(window, cx);
        }
        self.reveal(index);
        cx.notify();
        cx.stop_propagation();
    }

    /// Keys on the tiles: the arrows move, Home and End jump, Enter and Space open the tile under the focus, and the menu
    /// key its menu. While no tile has the focus, an arrow goes to the first. Backspace goes back. Other keys with a
    /// modifier are the shortcuts' (Ctrl+T and the like), so they pass by.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_focus(window) {
            return;
        }
        if event.keystroke.key == "backspace" && !event.keystroke.modifiers.modified() {
            window.dispatch_action(Box::new(actions::BackOrUp), cx);
            cx.stop_propagation();
            return;
        }
        let Some(current) = self.focused_tile(window) else {
            let last = (self.known.len() + self.drives.len()).saturating_sub(1);
            match event.keystroke.key.as_str() {
                _ if event.keystroke.modifiers.modified() => {}
                "up" | "down" | "left" | "right" | "home" => self.go_to_tile(0, window, cx),
                "end" => self.go_to_tile(last, window, cx),
                _ => {}
            }
            return;
        };
        if asks_for_menu(&event.keystroke) {
            if let Some(path) = self.path_at(current)
                && let Some(place) = self.spot_of(&path.to_path_buf())
            {
                let position = menu_under(place);
                cx.emit(ThisPcEvent::ContextMenu { path, position });
            }
            cx.stop_propagation();
            return;
        }
        if event.keystroke.modifiers.modified() {
            return;
        }
        let rtl = i18n::is_rtl();
        let step = match event.keystroke.key.as_str() {
            // "Next" is the arrow that points along the reading direction, so it swaps in Arabic.
            "right" if rtl => Step::Previous,
            "right" => Step::Next,
            "left" if rtl => Step::Next,
            "left" => Step::Previous,
            "up" => Step::Up,
            "down" => Step::Down,
            "home" => Step::First,
            "end" => Step::Last,
            "enter" | "space" => {
                if let Some(path) = self.path_at(current) {
                    self.open(&path, cx);
                }
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        let (columns_known, columns_drives) = self.columns(window);
        let mut grid_sections = Vec::with_capacity(1 + self.sections.len());
        grid_sections.push((self.known.len(), columns_known));
        for sec in &self.sections {
            grid_sections.push((sec.range.len(), columns_drives));
        }
        let target = model::step_sections(current, step, &grid_sections);
        if let Some(target) = target {
            self.go_to_tile(target, window, cx);
        }
    }
}

impl Render for ThisPc {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        // The view belongs to a pane whose tab is This PC; when that tab shows a folder, or a search of every drive,
        // nothing is drawn here.
        let shown = crate::explorer::explorer(cx)
            .read(cx)
            .pane_tab(self.pane)
            .is_some_and(Tab::shows_this_pc);
        if !shown {
            return div().size_full().into_any_element();
        }

        // Measured at paint: how many cards a row holds goes by it, and how the folders' stand. A row that turns out
        // another width than these were drawn for is drawn once more.
        let (width, view) = (self.width.clone(), cx.entity_id());
        let measure = canvas(
            move |bounds, window, _| {
                if (width.replace(bounds.size.width) - bounds.size.width).abs() > px(0.5) {
                    window.on_next_frame(move |_, cx| cx.notify(view));
                }
            },
            |_, (), _, _| {},
        )
        .w_full()
        .h(space(0.));

        // Every card of a section is as wide as the row allows: as many columns as fit the minimum width, the row
        // shared out between them, the last row's cards as wide as those above them (left-aligned).
        let rem = f32::from(window.rem_size());
        let row = f32::from(self.width.get());
        let scale = window.scale_factor();
        let card_of =
            |i: usize, min: f32, gap: f32| px(card_width(i, row, min * rem, gap * rem, scale).unwrap_or(min * rem));
        let cards = FolderCards::of(self.known.len(), row, rem);
        let folder_card = |i| card_of(i, cards.least_rem(), model::FOLDER_GAP_REM);
        let drive_card = |i| card_of(i, model::DRIVE_TILE_REM, model::DRIVE_GAP_REM);

        // Each grid records where its tiles were painted, for the arrow keys' scroll and the drops.
        let folder_places = Rc::clone(&self.folder_bounds);
        let folders = self
            .known
            .iter()
            .enumerate()
            .map(|(i, tile)| self.render_folder(i, tile, (cards, folder_card(i)), &t, cx));
        let folder_grid = row_start()
            .on_children_prepainted(move |places, _, _| *folder_places.borrow_mut() = places)
            .id("this-pc-folders")
            .role(Role::Group)
            .aria_label(t!("Folders"))
            .test_support()
            .flex_wrap()
            .gap(space(model::FOLDER_GAP_REM / 0.25))
            .children(folders);
        let folders_header = div()
            .mb(space(2.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(theme::size::SM)
            .child(t!("Folders"));
        let folders = self
            .shows_folders
            .then(|| div().child(folders_header).child(folder_grid));

        let drive_sections: Vec<Div> = (0..self.sections.len())
            .map(|sec_idx| self.render_drive_section(sec_idx, &drive_card, &t, window, cx))
            .collect();

        let body = col().w_full().px(space(6.)).py(space(5.)).child(measure).child(
            col()
                .w_full()
                .gap(space(8.))
                .children(folders)
                .children(self.render_index_card(&t, cx))
                .children(drive_sections),
        );

        div()
            .id("this-pc")
            .role(Role::Group)
            .aria_label(t!("This PC"))
            .test_support()
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .text_start()
            .text_size(theme::size::SM)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.on_key(event, window, cx)))
            .child(body)
            .into_any_element()
    }
}

impl ThisPc {
    /// Renders one grouped drive section (heading plus its wrapped tile grid).
    fn render_drive_section(
        &self,
        sec_idx: usize,
        drive_card: &impl Fn(usize) -> Pixels,
        t: &theme::Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let sec = &self.sections[sec_idx];
        let known = self.known.len();
        let header = section_header(sec.section, &sec.title, sec.totals, t);
        let bounds_cell = self.section_bounds.get(sec_idx).cloned().unwrap_or_default();
        let tiles = self.drives[sec.range.clone()].iter().enumerate().map(|(offset, tile)| {
            self.render_drive(
                known + sec.range.start + offset,
                tile,
                drive_card(offset),
                t,
                window,
                cx,
            )
        });
        let grid_id: ElementId = if sec.section == SidebarSection::ThisPc {
            "this-pc-drives".into()
        } else {
            SharedString::from(format!("this-pc-drives-{}", sec.section.code())).into()
        };
        let drive_grid = row_start()
            .on_children_prepainted(move |places, _, _| *bounds_cell.borrow_mut() = places)
            .id(grid_id)
            .role(Role::Group)
            .aria_label(crate::kit::spoken(sec.title.clone()))
            .test_support()
            // The tiles of a row are as tall as the tallest of them.
            .items_stretch()
            .flex_wrap()
            .gap(space(3.))
            .children(tiles);
        div().child(header).child(drive_grid)
    }
}

/// Groups drives and cloud folders into ordered sections, keeping focus handles matched by path.
fn build_drive_sections(
    drives: &[Drive],
    clouds: &[CloudDrive],
    drive_order: &[String],
    drive_sections: &BTreeMap<String, String>,
    section_names: &BTreeMap<String, String>,
    old_drives: &[(Location, FocusHandle)],
    cx: &mut Context<ThisPc>,
) -> (Vec<DriveTile>, Vec<DriveSection>) {
    let focus_for = |path: &Location, cx: &mut Context<ThisPc>| {
        old_drives
            .iter()
            .find(|(p, _)| p.same(path))
            .map_or_else(|| cx.focus_handle().tab_stop(true), |(_, f)| f.clone())
    };

    let mut drive_tiles = Vec::new();
    let mut sections = Vec::new();
    for section in [
        SidebarSection::ThisPc,
        SidebarSection::CloudDrives,
        SidebarSection::Network,
        SidebarSection::Linux,
    ] {
        let section_drives: Vec<Drive> = drives
            .iter()
            .filter(|d| model::section_of_drive(d, drive_sections) == section)
            .cloned()
            .collect();
        let start = drive_tiles.len();
        if section == SidebarSection::CloudDrives {
            enum CloudEntry<'a> {
                Drive(&'a Drive),
                Folder(&'a CloudDrive, String),
            }
            impl CloudEntry<'_> {
                fn key(&self) -> &str {
                    match self {
                        Self::Drive(d) => d.path.as_str(),
                        Self::Folder(_, text) => text.as_str(),
                    }
                }
            }
            let mut entries: Vec<CloudEntry<'_>> = section_drives.iter().map(CloudEntry::Drive).collect();
            for cloud in clouds {
                let place = Location::from_path(&cloud.path);
                if drives.iter().any(|d| Location::parse(&d.path).same(&place)) {
                    continue;
                }
                entries.push(CloudEntry::Folder(cloud, place.text().into_owned()));
            }
            for entry in order_drives(entries, CloudEntry::key, drive_order) {
                match entry {
                    CloudEntry::Drive(d) => {
                        let loc = Location::parse(&d.path);
                        let focus = focus_for(&loc, cx);
                        drive_tiles.push(DriveTile::new(d, focus, true));
                    }
                    CloudEntry::Folder(cloud, _) => {
                        let loc = Location::from_path(&cloud.path);
                        let focus = focus_for(&loc, cx);
                        drive_tiles.push(DriveTile::cloud_folder(cloud, focus));
                    }
                }
            }
        } else {
            for d in order_drives(section_drives.clone(), |d| d.path.as_str(), drive_order) {
                let loc = Location::parse(&d.path);
                let focus = focus_for(&loc, cx);
                drive_tiles.push(DriveTile::new(&d, focus, false));
            }
        }
        let end = drive_tiles.len();
        if end > start {
            sections.push(DriveSection {
                section,
                title: section_title(section, section_names),
                totals: model::totals(&section_drives),
                range: start..end,
            });
        }
    }
    if sections.is_empty() {
        sections.push(DriveSection {
            section: SidebarSection::ThisPc,
            title: section_title(SidebarSection::ThisPc, section_names),
            totals: None,
            range: 0..0,
        });
    }
    (drive_tiles, sections)
}

/// The heading title for a drive section on This PC, respecting custom sidebar section names.
fn section_title(section: SidebarSection, names: &BTreeMap<String, String>) -> SharedString {
    if let Some(custom) = section.custom_name(names) {
        return SharedString::from(custom.to_owned());
    }
    match section {
        SidebarSection::ThisPc => t!("Devices and drives"),
        SidebarSection::CloudDrives => t!("Cloud drives"),
        SidebarSection::Network => t!("Network"),
        SidebarSection::Linux => t!("Linux"),
        _ => t!(section.title()),
    }
}

/// The title over a drive section, with the total of what its mounted drives hold.
fn section_header(
    section: SidebarSection,
    title: &SharedString,
    totals: Option<model::Totals>,
    t: &theme::Tokens,
) -> Div {
    let totals = totals.map(|totals| {
        let sentence = t!(
            "Total: {used} used of {capacity}",
            used = format_size(totals.used),
            capacity = format_size(totals.capacity)
        );
        let free = t!("{free} free", free = format_size(totals.free));
        let percent = t!("{n}%", n = totals.percent);
        // A screen reader hears the facts of one thing, set apart by the language's comma.
        let line = i18n::join(
            &[sentence.as_ref(), free.as_ref(), percent.as_ref()],
            i18n::Separator::Comma,
        );
        let totals_id: ElementId = if section == SidebarSection::ThisPc {
            "this-pc-totals".into()
        } else {
            SharedString::from(format!("this-pc-totals-{}", section.code())).into()
        };
        row_start()
            .id(totals_id)
            .items_center()
            .gap(space(2.5))
            .whitespace_nowrap()
            .role(Role::Group)
            .aria_label(SharedString::from(line))
            .test_support()
            .rounded_full()
            .border_1()
            .border_color(t.border)
            .bg(t.muted.opacity(0.3))
            .px(space(3.))
            .py(space(1.))
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .children(crate::kit::set_apart(
                [
                    div().child(sentence).into_any_element(),
                    div().text_color(t.success).child(free).into_any_element(),
                ],
                i18n::Separator::Dot,
            ))
            .child(
                div()
                    .rounded(theme::size::RADIUS_SM)
                    .bg(t.primary.opacity(0.15))
                    .px(space(1.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.primary)
                    .child(percent),
            )
    });
    row_start()
        .flex_wrap()
        .justify_between()
        .items_center()
        .gap(space(2.))
        .mb(space(3.))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(theme::size::SM)
                .child(isolate(title.clone())),
        )
        .children(totals)
}

/// A known folder's name as the sidebar shows it: translated (the explorer keeps the English).
fn known_name(id: KnownId) -> SharedString {
    match id {
        KnownId::Home => t!("Home"),
        KnownId::Desktop => t!("Desktop"),
        KnownId::Documents => t!("Documents"),
        KnownId::Downloads => t!("Downloads"),
        KnownId::Pictures => t!("Pictures"),
        KnownId::Music => t!("Music"),
        KnownId::Videos => t!("Videos"),
    }
}

/// Makes a USB drive or a disc safe to take out, through the explorer, and says how it went. Then the drives are read
/// again, so an ejected one leaves the lists.
pub(crate) fn eject(drive: &Location, name: SharedString, window: &mut Window, cx: &mut App) {
    let explorer = crate::explorer::explorer(cx);
    // A drive is ejected by its text.
    let ejecting = explorer.update(cx, |explorer, cx| explorer.eject(&drive.text(), cx));
    window
        .spawn(cx, async move |cx| {
            let result = ejecting.await;
            let ejected = result.is_ok();
            cx.update(|window, cx| match result {
                Ok(()) => window.push_notification(Notification::success(t!("Safely ejected {name}", name = name)), cx),
                Err(error) => window.push_notification(
                    Notification::error(error.to_string()).title(t!("Couldn't eject {name}", name = name)),
                    cx,
                ),
            })
            .ok();
            if ejected {
                explorer.update(cx, |explorer, cx| explorer.refresh_drives(cx).detach());
            }
        })
        .detach();
}
