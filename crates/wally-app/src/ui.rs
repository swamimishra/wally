//! Offline-first `iced` 0.14 desktop UI: gallery strip, bounded cache, settings, about, and tray.

use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
};

use iced::{
    Alignment, Background, Border, Color, Element, Length, Point, Size, Subscription, Task, Theme,
    keyboard,
    widget::{
        button, column, container, image as iced_image, pick_list, row, scrollable, text, toggler,
    },
    window,
};
use wally_core::{CacheManifest, CachedPhoto, FitMode, PinState, Settings};

use crate::{
    GUI_WAKE_EVENT_NAME, icon,
    storage::AppStorage,
    tray::{TrayAction, TrayController, tray_subscription_stream},
    updater,
};

const MAX_PREVIEW_HANDLES: usize = 3;
const MAX_THUMB_HANDLES: usize = 24;
const SIDE_PANEL_WIDTH: f32 = 468.0;
const SIDE_PANEL_HEIGHT: f32 = 680.0;

fn side_panel_position(window_size: Size, monitor_size: Size) -> Point {
    const RIGHT_INSET: f32 = 18.0;
    const BOTTOM_INSET: f32 = 84.0;
    let x = (monitor_size.width - window_size.width - RIGHT_INSET).max(12.0);
    let y = (monitor_size.height - window_size.height - BOTTOM_INSET).max(16.0);
    Point::new(x, y)
}

/// Launches the Wally desktop window.
///
/// # Errors
/// Returns an [`iced::Error`] if window initialization fails.
pub fn run(start_minimized: bool) -> iced::Result {
    iced::application(
        move || WallyApp::new(start_minimized),
        WallyApp::update,
        WallyApp::view,
    )
    .title(WallyApp::title)
    .theme(WallyApp::theme)
    .subscription(WallyApp::subscription)
    .exit_on_close_request(false)
    .window(iced::window::Settings {
        size: (SIDE_PANEL_WIDTH, SIDE_PANEL_HEIGHT).into(),
        position: window::Position::SpecificWith(side_panel_position),
        resizable: false,
        visible: !start_minimized,
        icon: icon::window_icon(),
        ..Default::default()
    })
    .run()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActivePanel {
    Gallery,
    Settings,
    About,
}

#[derive(Default)]
struct BoundedHandleCache {
    previews: HashMap<PathBuf, iced_image::Handle>,
    preview_order: VecDeque<PathBuf>,
    thumbs: HashMap<PathBuf, iced_image::Handle>,
    thumb_order: VecDeque<PathBuf>,
}

impl BoundedHandleCache {
    fn preview_handle(&mut self, path: &Path) -> Option<iced_image::Handle> {
        Self::get_or_insert(
            &mut self.previews,
            &mut self.preview_order,
            path,
            MAX_PREVIEW_HANDLES,
        )
    }

    fn thumb_handle(&mut self, path: &Path) -> Option<iced_image::Handle> {
        Self::get_or_insert(
            &mut self.thumbs,
            &mut self.thumb_order,
            path,
            MAX_THUMB_HANDLES,
        )
    }

    fn get_or_insert(
        map: &mut HashMap<PathBuf, iced_image::Handle>,
        order: &mut VecDeque<PathBuf>,
        path: &Path,
        capacity: usize,
    ) -> Option<iced_image::Handle> {
        if let Some(handle) = map.get(path) {
            return Some(handle.clone());
        }
        if !path.exists() {
            return None;
        }
        if order.len() >= capacity
            && let Some(evicted) = order.pop_front()
        {
            map.remove(&evicted);
        }
        let owned = path.to_path_buf();
        let handle = iced_image::Handle::from_path(&owned);
        map.insert(owned.clone(), handle.clone());
        order.push_back(owned);
        Some(handle)
    }

    fn clear(&mut self) {
        self.previews.clear();
        self.preview_order.clear();
        self.thumbs.clear();
        self.thumb_order.clear();
    }
}

struct WallyApp {
    storage: Option<AppStorage>,
    settings: Settings,
    manifest: CacheManifest,
    selected_idx: usize,
    active_panel: ActivePanel,
    status: String,
    updating: bool,
    task_installed: bool,
    tray: TrayController,
    window_id: Option<window::Id>,
    image_cache: BoundedHandleCache,
    logo_handle: iced_image::Handle,
}

#[derive(Debug, Clone)]
enum Message {
    NoOp,
    ShowWindow,
    WindowOpened(window::Id),
    CloseRequested(window::Id),
    KeyboardEvent(keyboard::Event),
    TrayEvent(TrayAction),
    SwitchPanel(ActivePanel),
    SelectDay(usize),
    PrevDay,
    NextDay,
    TogglePin,
    ApplySelected,
    TriggerUpdate,
    UpdateFinished(Result<Option<String>, String>),
    RegionSelected(String),
    FitModeSelected(FitMode),
    RetentionSelected(usize),
    ToggleLockScreen(bool),
    ToggleStartAtLogon(bool),
    ToggleBackgroundTray(bool),
    ToggleDeduplicate(bool),
}

impl WallyApp {
    fn new(start_minimized: bool) -> (Self, Task<Message>) {
        let storage = AppStorage::open_default().ok();
        let settings = storage
            .as_ref()
            .and_then(|s| s.load_settings().ok())
            .unwrap_or_default();
        let mut manifest = storage
            .as_ref()
            .and_then(|s| s.load_manifest().ok())
            .unwrap_or_default();
        if settings.deduplicate_photos
            && let Some(store) = &storage
            && updater::deduplicate_manifest(store, &mut manifest) > 0
        {
            let _ = store.save_manifest(&manifest);
        }
        let task_installed = updater::is_task_installed();

        let mut tray = TrayController::new();
        let mut status = if manifest.items.is_empty() {
            String::from("Click Update to fetch today's Bing photo.")
        } else {
            String::new()
        };

        if settings.background_tray_mode
            && let Err(err) = tray.set_enabled(true)
        {
            status = format!("Tray unavailable: {err}");
        } else if start_minimized && !settings.background_tray_mode {
            status = String::from("Started normally (enable Tray Mode in Settings to minimize).");
        }

        let mut app = Self {
            storage,
            settings,
            manifest,
            selected_idx: 0,
            active_panel: ActivePanel::Gallery,
            status,
            updating: false,
            task_installed,
            tray,
            window_id: None,
            image_cache: BoundedHandleCache::default(),
            logo_handle: icon::ui_handle(),
        };
        app.warm_visible_handles();

        let init_task = window::oldest().map(|id| id.map_or(Message::NoOp, Message::WindowOpened));
        (app, init_task)
    }

    fn title(&self) -> String {
        String::from("Wally")
    }

    fn theme(&self) -> Theme {
        Theme::Dark
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            window::open_events().map(Message::WindowOpened),
            window::close_requests().map(Message::CloseRequested),
            keyboard::listen().map(Message::KeyboardEvent),
            Subscription::run(wake_subscription_stream).map(|()| Message::ShowWindow),
        ];
        if self.settings.background_tray_mode {
            subs.push(Subscription::run(tray_subscription_stream).map(Message::TrayEvent));
        }
        Subscription::batch(subs)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::NoOp => {}
            Message::ShowWindow => return self.restore_and_focus_window(),
            Message::WindowOpened(id) => {
                self.window_id = Some(id);
            }
            Message::CloseRequested(id) => {
                self.window_id = Some(id);
                if self.settings.background_tray_mode {
                    self.status = String::from("Minimized to system tray.");
                    return window::set_mode(id, window::Mode::Hidden);
                }
                self.tray.shutdown();
                return iced::exit();
            }
            Message::KeyboardEvent(keyboard::Event::KeyPressed { key, .. }) => {
                if self.active_panel == ActivePanel::Gallery {
                    match key {
                        keyboard::Key::Named(keyboard::key::Named::ArrowLeft) => {
                            return self.update(Message::PrevDay);
                        }
                        keyboard::Key::Named(keyboard::key::Named::ArrowRight) => {
                            return self.update(Message::NextDay);
                        }
                        _ => {}
                    }
                }
            }
            Message::KeyboardEvent(_) => {}
            Message::TrayEvent(action) => match action {
                TrayAction::OpenWindow => return self.restore_and_focus_window(),
                TrayAction::UpdateNow => return self.update(Message::TriggerUpdate),
                TrayAction::NextWallpaper => {
                    if !self.manifest.items.is_empty() {
                        let next_idx = (self.selected_idx + 1) % self.manifest.items.len();
                        self.selected_idx = next_idx;
                        self.warm_visible_handles();
                        return self.update(Message::ApplySelected);
                    }
                }
                TrayAction::Quit => {
                    self.tray.shutdown();
                    return iced::exit();
                }
            },
            Message::SwitchPanel(panel) => {
                self.active_panel = if self.active_panel == panel && panel != ActivePanel::Gallery {
                    ActivePanel::Gallery
                } else {
                    panel
                };
                if !self.updating {
                    self.status.clear();
                }
            }
            Message::SelectDay(idx) => {
                if idx < self.manifest.items.len() {
                    self.selected_idx = idx;
                    self.warm_visible_handles();
                    if !self.updating {
                        self.status.clear();
                    }
                }
            }
            Message::PrevDay => {
                if self.selected_idx + 1 < self.manifest.items.len() {
                    self.selected_idx += 1;
                    self.warm_visible_handles();
                    if !self.updating {
                        self.status.clear();
                    }
                }
            }
            Message::NextDay => {
                self.selected_idx = self.selected_idx.saturating_sub(1);
                self.warm_visible_handles();
                if !self.updating {
                    self.status.clear();
                }
            }
            Message::TogglePin => {
                if let Some(current) = self.manifest.items.get(self.selected_idx) {
                    let current_id = current.entry.id.clone();
                    if self.manifest.pin_state == PinState::Pinned
                        && self.manifest.pinned_id.as_deref() == Some(&current_id)
                    {
                        self.manifest.pin_state = PinState::Auto;
                        self.manifest.pinned_id = None;
                        self.status = String::from("Unpinned — daily automatic updates resumed.");
                    } else {
                        self.manifest.pin_state = PinState::Pinned;
                        self.manifest.pinned_id = Some(current_id);
                        self.status =
                            String::from("Pinned — future updates will keep this wallpaper.");
                    }
                    self.persist_manifest();
                }
            }
            Message::ApplySelected => {
                if let (Some(storage), Some(item)) =
                    (&self.storage, self.manifest.items.get(self.selected_idx))
                {
                    let id = item.entry.id.clone();
                    match updater::apply_cached_photo(
                        storage,
                        &mut self.manifest,
                        &self.settings,
                        &id,
                    ) {
                        Ok(msg) => self.status = msg,
                        Err(err) => self.status = format!("Failed to apply: {err}"),
                    }
                }
            }
            Message::TriggerUpdate => {
                if !self.updating {
                    self.updating = true;
                    self.status = String::from("Fetching today's wallpaper...");
                    return Task::perform(
                        async { updater::run_update(false, true).map_err(|err| err.to_string()) },
                        Message::UpdateFinished,
                    );
                }
            }
            Message::UpdateFinished(result) => {
                self.updating = false;
                match result {
                    Ok(msg) => {
                        if let Some(storage) = &self.storage
                            && let Ok(manifest) = storage.load_manifest()
                        {
                            self.manifest = manifest;
                            self.selected_idx = 0;
                            self.image_cache.clear();
                            self.warm_visible_handles();
                        }
                        self.status = msg.unwrap_or_else(|| String::from("Updated."));
                    }
                    Err(err) => {
                        self.status = format!("Update failed: {err}");
                    }
                }
            }
            Message::RegionSelected(region) => {
                self.settings.region = region.clone();
                self.persist_settings();
                self.status = format!("Region set to {region}. Click Update Now to fetch.");
            }
            Message::FitModeSelected(fit) => {
                self.settings.fit_mode = fit;
                self.persist_settings();
                self.status = format!("Fit mode set to {}.", fit.label());
            }
            Message::RetentionSelected(days) => {
                self.settings.retention_days = days;
                self.persist_settings();
                self.status = format!("Cache retention set to {days} days.");
            }
            Message::ToggleLockScreen(enabled) => {
                self.settings.set_lock_screen = enabled;
                self.persist_settings();
                self.status = if enabled {
                    String::from("Lock screen sync enabled (applies on next wallpaper update).")
                } else {
                    String::from("Lock screen sync disabled.")
                };
            }
            Message::ToggleStartAtLogon(enabled) => {
                self.settings.start_at_logon = enabled;
                self.persist_settings();
                match updater::sync_task_schedule(enabled) {
                    Ok(msg) => {
                        self.task_installed = enabled;
                        self.status = msg;
                    }
                    Err(err) => {
                        self.status = format!("Scheduler update failed: {err}");
                    }
                }
            }
            Message::ToggleBackgroundTray(enabled) => {
                self.settings.background_tray_mode = enabled;
                self.persist_settings();
                match self.tray.set_enabled(enabled) {
                    Ok(()) => {
                        self.status = if enabled {
                            String::from("Tray mode active: closing window hides to system tray.")
                        } else {
                            String::from("0 MB idle mode active: closing window exits completely.")
                        };
                    }
                    Err(err) => {
                        self.settings.background_tray_mode = false;
                        self.persist_settings();
                        self.status = format!("Unable to enable tray icon: {err}");
                    }
                }
            }
            Message::ToggleDeduplicate(enabled) => {
                self.settings.deduplicate_photos = enabled;
                self.persist_settings();
                if enabled && let Some(storage) = &self.storage {
                    let removed = updater::deduplicate_manifest(storage, &mut self.manifest);
                    self.selected_idx = self
                        .selected_idx
                        .min(self.manifest.items.len().saturating_sub(1));
                    self.image_cache.clear();
                    self.warm_visible_handles();
                    self.persist_manifest();
                    self.status = if removed > 0 {
                        format!("Removed {removed} duplicate market photo(s).")
                    } else {
                        String::from("Duplicate market photos will be skipped automatically.")
                    };
                } else {
                    self.status = String::from("Duplicate market photo skipping disabled.");
                }
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let body = match self.active_panel {
            ActivePanel::Gallery => self.view_gallery(),
            ActivePanel::Settings => self.view_settings(),
            ActivePanel::About => self.view_about(),
        };

        let mut content = column![body].spacing(10).padding(14).height(Length::Fill);
        if !self.status.is_empty() {
            content = content.push(
                container(text(&self.status).size(12))
                    .width(Length::Fill)
                    .padding([6, 10])
                    .style(|_| container::Style {
                        background: Some(Background::Color(Color::from_rgb8(24, 28, 36))),
                        border: Border {
                            radius: 6.0.into(),
                            width: 1.0,
                            color: Color::from_rgb8(46, 52, 64),
                        },
                        ..Default::default()
                    }),
            );
        }

        row![
            self.view_nav_rail(),
            container(content).width(Length::Fill).height(Length::Fill),
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn view_nav_rail(&self) -> Element<'_, Message> {
        let nav_item = |label: &'static str, panel: ActivePanel| {
            let active = self.active_panel == panel;
            button(
                container(text(label).size(11))
                    .width(Length::Fill)
                    .align_x(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([10, 4])
            .style(nav_button_style(active))
            .on_press(Message::SwitchPanel(panel))
        };

        container(
            column![
                container(
                    iced_image(self.logo_handle.clone())
                        .width(Length::Fixed(30.0))
                        .height(Length::Fixed(30.0)),
                )
                .width(Length::Fill)
                .padding([4, 0])
                .align_x(Alignment::Center),
                nav_item("Home", ActivePanel::Gallery),
                container(row![].height(Length::Fill)).height(Length::Fill),
                nav_item("Settings", ActivePanel::Settings),
                nav_item("About", ActivePanel::About),
            ]
            .spacing(8)
            .padding(6)
            .align_x(Alignment::Center),
        )
        .width(Length::Fixed(68.0))
        .height(Length::Fill)
        .style(|_| container::Style {
            background: Some(Background::Color(Color::from_rgb8(20, 23, 30))),
            border: Border {
                radius: 0.0.into(),
                width: 1.0,
                color: Color::from_rgb8(38, 43, 55),
            },
            ..Default::default()
        })
        .into()
    }

    fn view_gallery(&self) -> Element<'_, Message> {
        let header = row![
            column![
                text("Wally").size(17),
                text(self.settings.source.display_name()).size(11),
            ]
            .spacing(1),
            container(row![].width(Length::Fill)).width(Length::Fill),
            button(text(if self.updating { "..." } else { "Update" }).size(12))
                .padding([5, 12])
                .style(button::secondary)
                .on_press_maybe((!self.updating).then_some(Message::TriggerUpdate)),
        ]
        .align_y(Alignment::Center);

        let preview_section: Element<'_, Message> =
            if let Some(item) = self.manifest.items.get(self.selected_idx) {
                let is_pinned = self.manifest.pin_state == PinState::Pinned
                    && self.manifest.pinned_id.as_deref() == Some(item.entry.id.as_str());
                let is_active = self.manifest.active_id.as_deref() == Some(item.entry.id.as_str());

                let img_view: Element<'_, Message> =
                    if let Some(handle) = self.cached_preview_handle(item) {
                        iced_image(handle)
                            .width(Length::Fill)
                            .height(Length::Fixed(204.0))
                            .into()
                    } else {
                        container(text("Preview image not available offline."))
                            .width(Length::Fill)
                            .height(Length::Fixed(204.0))
                            .align_x(Alignment::Center)
                            .align_y(Alignment::Center)
                            .into()
                    };

                let status_tag = match (is_active, is_pinned) {
                    (true, true) => " · Active · Pinned",
                    (true, false) => " · Active",
                    (false, true) => " · Pinned",
                    (false, false) => "",
                };

                column![
                    container(img_view)
                        .width(Length::Fill)
                        .style(|_| container::Style {
                            background: Some(Background::Color(Color::from_rgb8(18, 21, 28))),
                            border: Border {
                                radius: 8.0.into(),
                                width: 1.0,
                                color: Color::from_rgb8(46, 52, 64),
                            },
                            ..Default::default()
                        }),
                    text(&item.entry.title).size(15),
                    text(format!(
                        "{} · {}{}",
                        item.entry.date, item.entry.credit, status_tag
                    ))
                    .size(11)
                    .color(Color::from_rgb8(170, 178, 192)),
                    row![
                        button(text("← Older").size(12))
                            .padding([5, 10])
                            .style(button::secondary)
                            .on_press_maybe(
                                (self.selected_idx + 1 < self.manifest.items.len())
                                    .then_some(Message::PrevDay)
                            ),
                        button(text("Newer →").size(12))
                            .padding([5, 10])
                            .style(button::secondary)
                            .on_press_maybe((self.selected_idx > 0).then_some(Message::NextDay)),
                        container(row![].width(Length::Fill)).width(Length::Fill),
                        button(text("Apply").size(12))
                            .padding([5, 12])
                            .on_press(Message::ApplySelected),
                        button(text(if is_pinned { "Unpin" } else { "Pin" }).size(12))
                            .padding([5, 10])
                            .style(if is_pinned {
                                button::primary
                            } else {
                                button::secondary
                            })
                            .on_press(Message::TogglePin),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                ]
                .spacing(7)
                .into()
            } else {
                container(
                    column![
                        text("No wallpapers downloaded yet.").size(15),
                        text("Click Update to fetch today's photo from Bing.").size(12),
                    ]
                    .spacing(6)
                    .align_x(Alignment::Center),
                )
                .width(Length::Fill)
                .height(Length::Fixed(204.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .into()
            };

        let mut grid = column![].spacing(6);
        for (row_idx, chunk) in self.manifest.items.chunks(3).enumerate() {
            let mut row_cards = row![].spacing(6);
            for (col_idx, item) in chunk.iter().enumerate() {
                let idx = row_idx * 3 + col_idx;
                let selected = idx == self.selected_idx;
                let thumb_el: Element<'_, Message> =
                    if let Some(handle) = self.cached_thumb_handle(item) {
                        iced_image(handle)
                            .width(Length::Fixed(104.0))
                            .height(Length::Fixed(58.0))
                            .into()
                    } else {
                        container(text(&item.entry.date).size(10))
                            .width(Length::Fixed(104.0))
                            .height(Length::Fixed(58.0))
                            .align_x(Alignment::Center)
                            .align_y(Alignment::Center)
                            .into()
                    };

                let marker = if selected {
                    format!("● {}", item.entry.date)
                } else {
                    item.entry.date.clone()
                };

                let card = button(
                    column![thumb_el, text(marker).size(10)]
                        .spacing(3)
                        .align_x(Alignment::Center),
                )
                .padding(4)
                .style(thumb_card_style(selected))
                .on_press(Message::SelectDay(idx));

                row_cards = row_cards.push(card);
            }
            grid = grid.push(row_cards);
        }

        column![
            header,
            preview_section,
            scrollable(grid).height(Length::Fill)
        ]
        .spacing(10)
        .height(Length::Fill)
        .into()
    }

    fn view_settings(&self) -> Element<'_, Message> {
        let regions: Vec<String> = Settings::REGIONS.iter().map(|r| (*r).to_owned()).collect();
        let retentions: Vec<usize> = Settings::RETENTION_PRESETS.to_vec();
        let schedule_badge = if self.task_installed {
            "Task Scheduler: Active (logon + daily, zero UAC)"
        } else {
            "Task Scheduler: Off"
        };

        scrollable(
            column![
                text("Settings").size(19),
                text("General")
                    .size(13)
                    .color(Color::from_rgb8(190, 198, 212)),
                setting_toggle_card(
                    "Daily wallpaper refresh",
                    "Automatically apply new wallpaper each day",
                    self.settings.start_at_logon,
                    Message::ToggleStartAtLogon,
                ),
                setting_toggle_card(
                    "Skip duplicate market images",
                    "Keep one photo when regions share an image",
                    self.settings.deduplicate_photos,
                    Message::ToggleDeduplicate,
                ),
                setting_toggle_card(
                    "Update Windows lock screen",
                    "Also sync lock screen on wallpaper update",
                    self.settings.set_lock_screen,
                    Message::ToggleLockScreen,
                ),
                setting_toggle_card(
                    "Keep running in system tray",
                    "Hide on close (Off exits for 0 MB idle RAM)",
                    self.settings.background_tray_mode,
                    Message::ToggleBackgroundTray,
                ),
                text("Feed & Storage")
                    .size(13)
                    .color(Color::from_rgb8(190, 198, 212)),
                setting_picker_card(
                    "Bing Market (mkt)",
                    "Switch market to discover more photos",
                    pick_list(
                        regions,
                        Some(self.settings.region.clone()),
                        Message::RegionSelected
                    )
                    .width(Length::Fixed(104.0))
                    .into(),
                ),
                setting_picker_card(
                    "Wallpaper fit mode",
                    "How images scale across your screen",
                    pick_list(
                        FitMode::ALL.as_slice(),
                        Some(self.settings.fit_mode),
                        Message::FitModeSelected
                    )
                    .width(Length::Fixed(104.0))
                    .into(),
                ),
                setting_picker_card(
                    "History retention (days)",
                    "Rolling cache days kept on disk",
                    pick_list(
                        retentions,
                        Some(self.settings.retention_days),
                        Message::RetentionSelected
                    )
                    .width(Length::Fixed(104.0))
                    .into(),
                ),
                text(schedule_badge)
                    .size(11)
                    .color(Color::from_rgb8(145, 154, 170)),
            ]
            .spacing(8)
            .width(Length::Fill),
        )
        .height(Length::Fill)
        .into()
    }

    fn view_about(&self) -> Element<'_, Message> {
        column![
            row![
                iced_image(self.logo_handle.clone())
                    .width(Length::Fixed(44.0))
                    .height(Length::Fixed(44.0)),
                column![
                    text("About Wally").size(18),
                    text(format!("Version {}", env!("CARGO_PKG_VERSION"))).size(13),
                ]
                .spacing(2),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            setting_card(
                column![
                    text("Lightweight Daily Wallpaper").size(13),
                    text("Pure Rust + iced with 0 MB idle memory by default.")
                        .size(11)
                        .color(Color::from_rgb8(160, 168, 184)),
                ]
                .spacing(3)
                .into(),
            ),
            setting_card(
                column![
                    text("Zero Bloat Guarantee").size(13),
                    text("Zero ads, zero telemetry, zero browser or search changes.")
                        .size(11)
                        .color(Color::from_rgb8(160, 168, 184)),
                ]
                .spacing(3)
                .into(),
            ),
            text("License: MIT · github.com/swamimishra/wally")
                .size(11)
                .color(Color::from_rgb8(150, 158, 174)),
            text("Built by Swami Mishra with Gemini / Antigravity.")
                .size(11)
                .color(Color::from_rgb8(150, 158, 174)),
        ]
        .spacing(10)
        .height(Length::Fill)
        .into()
    }

    fn warm_visible_handles(&mut self) {
        let Some(storage) = self.storage.clone() else {
            return;
        };
        if let Some(selected) = self.manifest.items.get(self.selected_idx).cloned()
            && let Some(path) = Self::preview_path_for(&storage, &selected)
        {
            let _ = self.image_cache.preview_handle(&path);
        }
        let thumbs: Vec<PathBuf> = self
            .manifest
            .items
            .iter()
            .take(MAX_THUMB_HANDLES)
            .filter_map(|item| item.thumb_path.as_deref().map(|rel| storage.resolve(rel)))
            .collect();
        for path in thumbs {
            let _ = self.image_cache.thumb_handle(&path);
        }
    }

    fn cached_preview_handle(&self, item: &CachedPhoto) -> Option<iced_image::Handle> {
        let storage = self.storage.as_ref()?;
        let path = Self::preview_path_for(storage, item)?;
        self.image_cache
            .previews
            .get(&path)
            .cloned()
            .or_else(|| path.exists().then(|| iced_image::Handle::from_path(path)))
    }

    fn cached_thumb_handle(&self, item: &CachedPhoto) -> Option<iced_image::Handle> {
        let storage = self.storage.as_ref()?;
        let rel = item.thumb_path.as_deref()?;
        let path = storage.resolve(rel);
        self.image_cache
            .thumbs
            .get(&path)
            .cloned()
            .or_else(|| path.exists().then(|| iced_image::Handle::from_path(path)))
    }

    fn preview_path_for(storage: &AppStorage, item: &CachedPhoto) -> Option<PathBuf> {
        let rel = item
            .preview_path
            .as_deref()
            .unwrap_or(item.full_path.as_str());
        Some(storage.resolve(rel))
    }

    fn persist_settings(&self) {
        if let Some(storage) = &self.storage {
            let _ = storage.save_settings(&self.settings);
        }
    }

    fn restore_and_focus_window(&self) -> Task<Message> {
        if let Some(id) = self.window_id {
            return show_window_tasks(id);
        }
        window::oldest().and_then(show_window_tasks)
    }

    fn persist_manifest(&self) {
        if let Some(storage) = &self.storage {
            let _ = storage.save_manifest(&self.manifest);
        }
    }
}

fn show_window_tasks(id: window::Id) -> Task<Message> {
    Task::batch([
        window::set_mode(id, window::Mode::Windowed),
        window::minimize(id, false),
        window::gain_focus(id),
    ])
}

fn setting_card<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    container(content)
        .width(Length::Fill)
        .padding([10, 12])
        .style(|_| container::Style {
            background: Some(Background::Color(Color::from_rgb8(30, 35, 45))),
            border: Border {
                radius: 8.0.into(),
                width: 1.0,
                color: Color::from_rgb8(48, 56, 72),
            },
            ..Default::default()
        })
        .into()
}

fn setting_toggle_card<'a>(
    title: &'a str,
    subtitle: &'a str,
    value: bool,
    on_toggle: fn(bool) -> Message,
) -> Element<'a, Message> {
    setting_card(
        row![
            column![
                text(title).size(13),
                text(subtitle)
                    .size(11)
                    .color(Color::from_rgb8(155, 164, 180)),
            ]
            .spacing(2)
            .width(Length::Fill),
            toggler(value).size(18).on_toggle(on_toggle),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into(),
    )
}

fn setting_picker_card<'a>(
    title: &'a str,
    subtitle: &'a str,
    picker: Element<'a, Message>,
) -> Element<'a, Message> {
    setting_card(
        row![
            column![
                text(title).size(13),
                text(subtitle)
                    .size(11)
                    .color(Color::from_rgb8(155, 164, 180)),
            ]
            .spacing(2)
            .width(Length::Fill),
            picker,
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into(),
    )
}

fn nav_button_style(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        if active {
            let mut st = button::primary(theme, status);
            st.border.radius = 8.0.into();
            st
        } else {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(if hovered {
                    Color::from_rgb8(34, 40, 52)
                } else {
                    Color::TRANSPARENT
                })),
                text_color: Color::from_rgb8(195, 204, 218),
                border: Border {
                    radius: 8.0.into(),
                    width: 0.0,
                    color: Color::TRANSPARENT,
                },
                ..Default::default()
            }
        }
    }
}

fn thumb_card_style(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let border_color = if selected {
            Color::from_rgb8(96, 145, 255)
        } else if hovered {
            Color::from_rgb8(95, 108, 130)
        } else {
            Color::from_rgb8(46, 52, 64)
        };
        let background = if selected {
            Color::from_rgb8(36, 46, 68)
        } else if hovered {
            Color::from_rgb8(34, 40, 52)
        } else {
            Color::from_rgb8(24, 28, 36)
        };
        button::Style {
            background: Some(Background::Color(background)),
            text_color: Color::from_rgb8(230, 235, 244),
            border: Border {
                radius: 6.0.into(),
                width: if selected { 2.0 } else { 1.0 },
                color: border_color,
            },
            ..Default::default()
        }
    }
}

fn wake_subscription_stream() -> impl iced::futures::Stream<Item = ()> {
    use iced::futures::{StreamExt, channel::mpsc};

    iced::stream::channel(8, |mut sender: mpsc::Sender<()>| async move {
        let (tx, mut rx) = mpsc::unbounded();
        std::thread::spawn(move || {
            let Ok(listener) = wally_platform::create_wake_listener(GUI_WAKE_EVENT_NAME) else {
                return;
            };
            while listener.wait_for_wake() {
                if tx.unbounded_send(()).is_err() {
                    break;
                }
            }
        });

        while let Some(()) = rx.next().await {
            if sender.try_send(()).is_err() {
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn bounded_handle_cache_evicts_oldest_entries_at_capacity() {
        let dir = std::env::temp_dir().join(format!("wally-cache-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let p1 = dir.join("1.jpg");
        let p2 = dir.join("2.jpg");
        let p3 = dir.join("3.jpg");
        for p in [&p1, &p2, &p3] {
            fs::write(p, b"fake").expect("write temp image");
        }

        let mut map = HashMap::new();
        let mut order = VecDeque::new();
        assert!(BoundedHandleCache::get_or_insert(&mut map, &mut order, &p1, 2).is_some());
        assert!(BoundedHandleCache::get_or_insert(&mut map, &mut order, &p2, 2).is_some());
        assert!(BoundedHandleCache::get_or_insert(&mut map, &mut order, &p3, 2).is_some());

        assert_eq!(map.len(), 2);
        assert!(!map.contains_key(&p1));
        assert!(map.contains_key(&p2));
        assert!(map.contains_key(&p3));

        let _ = fs::remove_dir_all(dir);
    }
}
