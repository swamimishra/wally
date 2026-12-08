//! Offline-first `iced` 0.14 desktop UI: adaptive Windows Light/Dark Fluent side panel.

use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
};

use iced::{
    Alignment, Background, Border, Color, ContentFit, Element, Length, Point, Size, Subscription,
    Task, Theme, keyboard, system, theme,
    widget::{
        button, column, container, image as iced_image, pick_list, row, scrollable, text, toggler,
    },
    window,
};
use wally_core::{CacheManifest, CachedPhoto, FitMode, PinState, Settings, ThemePreference};

use crate::{
    GUI_WAKE_EVENT_NAME, icon,
    storage::AppStorage,
    tray::{TrayAction, TrayController, tray_subscription_stream},
    updater,
};

const MAX_PREVIEW_HANDLES: usize = 3;
const MAX_THUMB_HANDLES: usize = 32;
const SIDE_PANEL_WIDTH: f32 = 476.0;
const SIDE_PANEL_HEIGHT: f32 = 684.0;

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
    Home,
    Library,
    Settings,
    About,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LibraryFilter {
    All,
    Pinned,
}

#[derive(Debug, Clone, Copy)]
struct WallyPalette {
    canvas: Color,
    rail: Color,
    card: Color,
    card_hover: Color,
    border: Color,
    text: Color,
    muted: Color,
    accent: Color,
    active_ring: Color,
    subtle_btn: Color,
    subtle_btn_hover: Color,
}

impl WallyPalette {
    const fn for_mode(is_dark: bool) -> Self {
        if is_dark {
            Self {
                canvas: Color::from_rgb8(31, 33, 39),
                rail: Color::from_rgb8(24, 26, 31),
                card: Color::from_rgb8(43, 46, 54),
                card_hover: Color::from_rgb8(52, 56, 66),
                border: Color::from_rgb8(60, 66, 79),
                text: Color::from_rgb8(242, 244, 248),
                muted: Color::from_rgb8(170, 178, 192),
                accent: Color::from_rgb8(56, 152, 236),
                active_ring: Color::from_rgb8(52, 199, 134),
                subtle_btn: Color::from_rgb8(49, 53, 64),
                subtle_btn_hover: Color::from_rgb8(60, 66, 80),
            }
        } else {
            Self {
                canvas: Color::from_rgb8(244, 246, 250),
                rail: Color::from_rgb8(236, 240, 246),
                card: Color::WHITE,
                card_hover: Color::from_rgb8(248, 250, 253),
                border: Color::from_rgb8(224, 229, 238),
                text: Color::from_rgb8(24, 28, 36),
                muted: Color::from_rgb8(96, 106, 122),
                accent: Color::from_rgb8(0, 103, 192),
                active_ring: Color::from_rgb8(16, 124, 65),
                subtle_btn: Color::WHITE,
                subtle_btn_hover: Color::from_rgb8(239, 243, 249),
            }
        }
    }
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
    library_filter: LibraryFilter,
    system_dark: bool,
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
    SystemThemeChanged(theme::Mode),
    KeyboardEvent(keyboard::Event),
    TrayEvent(TrayAction),
    SwitchPanel(ActivePanel),
    SetLibraryFilter(LibraryFilter),
    SelectDay(usize),
    PrevDay,
    NextDay,
    TogglePin,
    ApplySelected,
    TriggerUpdate,
    UpdateFinished(Result<Option<String>, String>),
    ThemeSelected(ThemePreference),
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
        let system_dark = wally_platform::system_uses_dark_theme();

        let mut tray = TrayController::new();
        let mut status = if manifest.items.is_empty() {
            String::from("Click Refresh to fetch today's Bing wallpaper.")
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
            active_panel: ActivePanel::Home,
            library_filter: LibraryFilter::All,
            system_dark,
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

    fn effective_dark(&self) -> bool {
        match self.settings.theme_mode {
            ThemePreference::System => self.system_dark,
            ThemePreference::Light => false,
            ThemePreference::Dark => true,
        }
    }

    fn palette_tokens(&self) -> WallyPalette {
        WallyPalette::for_mode(self.effective_dark())
    }

    fn title(&self) -> String {
        String::from("Wally")
    }

    fn theme(&self) -> Theme {
        let p = self.palette_tokens();
        let name = if self.effective_dark() {
            "Wally Dark"
        } else {
            "Wally Light"
        };
        Theme::custom(
            name,
            theme::Palette {
                background: p.canvas,
                text: p.text,
                primary: p.accent,
                success: p.active_ring,
                warning: Color::from_rgb8(217, 155, 38),
                danger: Color::from_rgb8(209, 52, 56),
            },
        )
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            window::open_events().map(Message::WindowOpened),
            window::close_requests().map(Message::CloseRequested),
            system::theme_changes().map(Message::SystemThemeChanged),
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
                    self.status.clear();
                    return window::set_mode(id, window::Mode::Hidden);
                }
                self.tray.shutdown();
                return iced::exit();
            }
            Message::SystemThemeChanged(mode) => {
                self.system_dark = match mode {
                    theme::Mode::Dark => true,
                    theme::Mode::Light => false,
                    theme::Mode::None => wally_platform::system_uses_dark_theme(),
                };
            }
            Message::KeyboardEvent(keyboard::Event::KeyPressed { key, .. }) => {
                if matches!(self.active_panel, ActivePanel::Home | ActivePanel::Library) {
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
                self.active_panel = panel;
                if !self.updating {
                    self.status.clear();
                }
            }
            Message::SetLibraryFilter(filter) => {
                self.library_filter = filter;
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
                        self.status = String::from("Unpinned — daily updates resumed.");
                    } else {
                        self.manifest.pin_state = PinState::Pinned;
                        self.manifest.pinned_id = Some(current_id);
                        self.status = String::from("Pinned — this wallpaper will stay active.");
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
                    self.status = String::from("Checking for new wallpapers...");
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
                        self.status = msg.unwrap_or_else(|| String::from("Up to date."));
                    }
                    Err(err) => {
                        self.status = format!("Update failed: {err}");
                    }
                }
            }
            Message::ThemeSelected(pref) => {
                self.settings.theme_mode = pref;
                self.persist_settings();
                self.status = format!("Theme set to {}.", pref.label());
            }
            Message::RegionSelected(region) => {
                self.settings.region = region.clone();
                self.persist_settings();
                self.status = format!("Market set to {region}. Click Refresh to fetch.");
            }
            Message::FitModeSelected(fit) => {
                self.settings.fit_mode = fit;
                self.persist_settings();
                self.status = format!("Fit mode set to {}.", fit.label());
            }
            Message::RetentionSelected(days) => {
                self.settings.retention_days = days;
                self.persist_settings();
                self.status = format!("Retention set to {days} days.");
            }
            Message::ToggleLockScreen(enabled) => {
                self.settings.set_lock_screen = enabled;
                self.persist_settings();
                self.status = if enabled {
                    String::from("Lock screen sync enabled.")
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
                            String::from("Tray icon active on taskbar.")
                        } else {
                            String::from("0 MB idle mode: closing window exits completely.")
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
                        format!("Cleaned {removed} duplicate market photo(s).")
                    } else {
                        String::from("Duplicate market photo skipping enabled.")
                    };
                } else {
                    self.status = String::from("Duplicate market photo skipping disabled.");
                }
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let p = self.palette_tokens();
        let body = match self.active_panel {
            ActivePanel::Home => self.view_home(p),
            ActivePanel::Library => self.view_library(p),
            ActivePanel::Settings => self.view_settings(p),
            ActivePanel::About => self.view_about(p),
        };

        let mut content = column![body].spacing(10).padding(14).height(Length::Fill);
        if !self.status.is_empty() {
            content = content.push(
                container(text(&self.status).size(12).color(p.text))
                    .width(Length::Fill)
                    .padding([8, 12])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(p.card)),
                        border: Border {
                            radius: 8.0.into(),
                            width: 1.0,
                            color: p.border,
                        },
                        ..Default::default()
                    }),
            );
        }

        row![
            self.view_nav_rail(p),
            container(content)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.canvas)),
                    ..Default::default()
                }),
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn view_nav_rail(&self, p: WallyPalette) -> Element<'_, Message> {
        let nav_item = |label: &'static str, panel: ActivePanel| {
            let active = self.active_panel == panel;
            let indicator = container(row![].width(Length::Fixed(3.0)).height(Length::Fixed(18.0)))
                .style(move |_| container::Style {
                    background: if active {
                        Some(Background::Color(p.accent))
                    } else {
                        None
                    },
                    border: Border {
                        radius: 2.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });

            button(
                row![
                    indicator,
                    container(text(label).size(11))
                        .width(Length::Fill)
                        .align_x(Alignment::Center),
                ]
                .spacing(2)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([10, 4])
            .style(rail_button_style(p, active))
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
                .padding([6, 0])
                .align_x(Alignment::Center),
                nav_item("Home", ActivePanel::Home),
                nav_item("Library", ActivePanel::Library),
                container(row![].height(Length::Fill)).height(Length::Fill),
                nav_item("Settings", ActivePanel::Settings),
                nav_item("About", ActivePanel::About),
            ]
            .spacing(6)
            .padding(6)
            .align_x(Alignment::Center),
        )
        .width(Length::Fixed(74.0))
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(p.rail)),
            border: Border {
                radius: 0.0.into(),
                width: 1.0,
                color: p.border,
            },
            ..Default::default()
        })
        .into()
    }

    fn view_home(&self, p: WallyPalette) -> Element<'_, Message> {
        let greeting = if self.manifest.items.is_empty() {
            "Welcome to Wally"
        } else {
            "Welcome back"
        };

        let header = row![
            column![
                text(greeting).size(19).color(p.text),
                text(format!("Today's Wallpaper · {}", self.settings.region))
                    .size(12)
                    .color(p.muted),
            ]
            .spacing(2),
            container(row![].width(Length::Fill)).width(Length::Fill),
            button(
                text(if self.updating {
                    "Updating..."
                } else {
                    "Refresh"
                })
                .size(12)
            )
            .padding([6, 12])
            .style(pill_button_style(p, false))
            .on_press_maybe((!self.updating).then_some(Message::TriggerUpdate)),
        ]
        .align_y(Alignment::Center);

        let hero: Element<'_, Message> = if let Some(item) =
            self.manifest.items.get(self.selected_idx)
        {
            let is_pinned = self.manifest.pin_state == PinState::Pinned
                && self.manifest.pinned_id.as_deref() == Some(item.entry.id.as_str());
            let is_active = self.manifest.active_id.as_deref() == Some(item.entry.id.as_str());

            let img_view: Element<'_, Message> =
                if let Some(handle) = self.cached_preview_handle(item) {
                    iced_image(handle)
                        .width(Length::Fill)
                        .height(Length::Fixed(196.0))
                        .content_fit(ContentFit::Cover)
                        .border_radius(8.0)
                        .into()
                } else {
                    container(text("Preview unavailable offline.").size(12).color(p.muted))
                        .width(Length::Fill)
                        .height(Length::Fixed(196.0))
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

            card_box(
                p,
                12.0,
                10,
                column![
                    img_view,
                    text(&item.entry.title).size(16).color(p.text),
                    text(format!(
                        "{} · {}{}",
                        item.entry.date, item.entry.credit, status_tag
                    ))
                    .size(11)
                    .color(p.muted),
                    row![
                        button(text("Set Wallpaper").size(12))
                            .padding([6, 14])
                            .style(pill_button_style(p, true))
                            .on_press(Message::ApplySelected),
                        button(text(if is_pinned { "Pinned" } else { "Pin" }).size(12))
                            .padding([6, 12])
                            .style(pill_button_style(p, is_pinned))
                            .on_press(Message::TogglePin),
                        container(row![].width(Length::Fill)).width(Length::Fill),
                        button(text("←").size(12))
                            .padding([6, 10])
                            .style(pill_button_style(p, false))
                            .on_press_maybe(
                                (self.selected_idx + 1 < self.manifest.items.len())
                                    .then_some(Message::PrevDay),
                            ),
                        button(text("→").size(12))
                            .padding([6, 10])
                            .style(pill_button_style(p, false))
                            .on_press_maybe((self.selected_idx > 0).then_some(Message::NextDay)),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                ]
                .spacing(8)
                .into(),
            )
        } else {
            card_box(
                p,
                12.0,
                18,
                column![
                    text("Ready for your first wallpaper")
                        .size(16)
                        .color(p.text),
                    text("Click Refresh above to fetch Bing's daily photo.")
                        .size(12)
                        .color(p.muted),
                ]
                .spacing(6)
                .align_x(Alignment::Center)
                .into(),
            )
        };

        let recent_header = row![
            text("Recent highlights").size(13).color(p.text),
            container(row![].width(Length::Fill)).width(Length::Fill),
            button(text("Open Library →").size(11).color(p.accent))
                .padding([2, 6])
                .style(link_button_style(p))
                .on_press(Message::SwitchPanel(ActivePanel::Library)),
        ]
        .align_y(Alignment::Center);

        let recent_indices: Vec<usize> = (0..self.manifest.items.len().min(6)).collect();
        let recent_grid = self.build_photo_grid(p, &recent_indices);

        column![header, hero, recent_header, recent_grid]
            .spacing(10)
            .height(Length::Fill)
            .into()
    }

    fn view_library(&self, p: WallyPalette) -> Element<'_, Message> {
        let visible_indices: Vec<usize> = self
            .manifest
            .items
            .iter()
            .enumerate()
            .filter_map(|(idx, item)| match self.library_filter {
                LibraryFilter::All => Some(idx),
                LibraryFilter::Pinned => (self.manifest.pinned_id.as_deref()
                    == Some(item.entry.id.as_str()))
                .then_some(idx),
            })
            .collect();

        let header = row![
            text("Library").size(19).color(p.text),
            container(row![].width(Length::Fill)).width(Length::Fill),
            text(format!("{} photos", visible_indices.len()))
                .size(12)
                .color(p.muted),
        ]
        .align_y(Alignment::Center);

        let regions: Vec<String> = Settings::REGIONS.iter().map(|r| (*r).to_owned()).collect();
        let filter_bar = row![
            button(text("All").size(12))
                .padding([5, 12])
                .style(pill_button_style(
                    p,
                    self.library_filter == LibraryFilter::All
                ))
                .on_press(Message::SetLibraryFilter(LibraryFilter::All)),
            button(text("Pinned").size(12))
                .padding([5, 12])
                .style(pill_button_style(
                    p,
                    self.library_filter == LibraryFilter::Pinned
                ))
                .on_press(Message::SetLibraryFilter(LibraryFilter::Pinned)),
            container(row![].width(Length::Fill)).width(Length::Fill),
            pick_list(
                regions,
                Some(self.settings.region.clone()),
                Message::RegionSelected
            )
            .text_size(12)
            .width(Length::Fixed(86.0)),
            button(text(if self.updating { "..." } else { "Fetch" }).size(12))
                .padding([5, 10])
                .style(pill_button_style(p, false))
                .on_press_maybe((!self.updating).then_some(Message::TriggerUpdate)),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let grid_section: Element<'_, Message> = if visible_indices.is_empty() {
            card_box(
                p,
                10.0,
                18,
                column![
                    text(match self.library_filter {
                        LibraryFilter::All => "No photos in Library yet.",
                        LibraryFilter::Pinned => "No pinned photo yet.",
                    })
                    .size(14)
                    .color(p.text),
                    text("Fetch a Bing market or pin a favorite wallpaper from Home.")
                        .size(11)
                        .color(p.muted),
                ]
                .spacing(4)
                .align_x(Alignment::Center)
                .into(),
            )
        } else {
            scrollable(self.build_photo_grid(p, &visible_indices))
                .height(Length::Fill)
                .into()
        };

        let mut col = column![header, filter_bar, grid_section]
            .spacing(10)
            .height(Length::Fill);

        if let Some(selected) = self.manifest.items.get(self.selected_idx) {
            let is_pinned = self.manifest.pin_state == PinState::Pinned
                && self.manifest.pinned_id.as_deref() == Some(selected.entry.id.as_str());
            col = col.push(card_box(
                p,
                10.0,
                10,
                row![
                    column![
                        text(&selected.entry.title).size(13).color(p.text),
                        text(&selected.entry.date).size(11).color(p.muted),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    button(text("Apply").size(12))
                        .padding([6, 12])
                        .style(pill_button_style(p, true))
                        .on_press(Message::ApplySelected),
                    button(text(if is_pinned { "Unpin" } else { "Pin" }).size(12))
                        .padding([6, 10])
                        .style(pill_button_style(p, false))
                        .on_press(Message::TogglePin),
                ]
                .spacing(6)
                .align_y(Alignment::Center)
                .into(),
            ));
        }

        col.into()
    }

    fn build_photo_grid(&self, p: WallyPalette, indices: &[usize]) -> Element<'_, Message> {
        let mut grid = column![].spacing(8);
        for chunk in indices.chunks(3) {
            let mut row_cards = row![].spacing(8);
            for &idx in chunk {
                let Some(item) = self.manifest.items.get(idx) else {
                    continue;
                };
                let is_selected = idx == self.selected_idx;
                let is_active = self.manifest.active_id.as_deref() == Some(item.entry.id.as_str());

                let thumb_el: Element<'_, Message> =
                    if let Some(handle) = self.cached_thumb_handle(item) {
                        iced_image(handle)
                            .width(Length::Fixed(110.0))
                            .height(Length::Fixed(64.0))
                            .content_fit(ContentFit::Cover)
                            .border_radius(6.0)
                            .into()
                    } else {
                        container(text(&item.entry.date).size(10).color(p.muted))
                            .width(Length::Fixed(110.0))
                            .height(Length::Fixed(64.0))
                            .align_x(Alignment::Center)
                            .align_y(Alignment::Center)
                            .into()
                    };

                let card = button(thumb_el)
                    .padding(2)
                    .style(photo_tile_style(p, is_selected, is_active))
                    .on_press(Message::SelectDay(idx));

                row_cards = row_cards.push(card);
            }
            grid = grid.push(row_cards);
        }
        grid.into()
    }

    fn view_settings(&self, p: WallyPalette) -> Element<'_, Message> {
        let regions: Vec<String> = Settings::REGIONS.iter().map(|r| (*r).to_owned()).collect();
        let retentions: Vec<usize> = Settings::RETENTION_PRESETS.to_vec();
        let schedule_badge = if self.task_installed {
            "Task Scheduler: Active (logon + daily, zero UAC)"
        } else {
            "Task Scheduler: Off"
        };

        scrollable(
            column![
                text("Settings").size(19).color(p.text),
                text("Appearance").size(13).color(p.muted),
                setting_picker_card(
                    p,
                    "App theme",
                    "Match Windows setting or choose manually",
                    pick_list(
                        ThemePreference::ALL.as_slice(),
                        Some(self.settings.theme_mode),
                        Message::ThemeSelected
                    )
                    .text_size(12)
                    .width(Length::Fixed(128.0))
                    .into(),
                ),
                text("General").size(13).color(p.muted),
                setting_toggle_card(
                    p,
                    "Daily wallpaper refresh",
                    "Automatically apply new photo each day",
                    self.settings.start_at_logon,
                    Message::ToggleStartAtLogon,
                ),
                setting_toggle_card(
                    p,
                    "Skip duplicate market images",
                    "Hide identical photos shared across markets",
                    self.settings.deduplicate_photos,
                    Message::ToggleDeduplicate,
                ),
                setting_toggle_card(
                    p,
                    "Update Windows lock screen",
                    "Sync lock screen on wallpaper change",
                    self.settings.set_lock_screen,
                    Message::ToggleLockScreen,
                ),
                setting_toggle_card(
                    p,
                    "Keep running in system tray",
                    "Minimize on close (Off = 0 MB idle RAM)",
                    self.settings.background_tray_mode,
                    Message::ToggleBackgroundTray,
                ),
                text("Library & Storage").size(13).color(p.muted),
                setting_picker_card(
                    p,
                    "Bing Market (mkt)",
                    "Switch region to explore extra daily photos",
                    pick_list(
                        regions,
                        Some(self.settings.region.clone()),
                        Message::RegionSelected
                    )
                    .text_size(12)
                    .width(Length::Fixed(110.0))
                    .into(),
                ),
                setting_picker_card(
                    p,
                    "Wallpaper fit mode",
                    "How images fill your display",
                    pick_list(
                        FitMode::ALL.as_slice(),
                        Some(self.settings.fit_mode),
                        Message::FitModeSelected
                    )
                    .text_size(12)
                    .width(Length::Fixed(110.0))
                    .into(),
                ),
                setting_picker_card(
                    p,
                    "History retention (days)",
                    "Rolling days kept offline",
                    pick_list(
                        retentions,
                        Some(self.settings.retention_days),
                        Message::RetentionSelected
                    )
                    .text_size(12)
                    .width(Length::Fixed(110.0))
                    .into(),
                ),
                text(schedule_badge).size(11).color(p.muted),
            ]
            .spacing(8)
            .width(Length::Fill),
        )
        .height(Length::Fill)
        .into()
    }

    fn view_about(&self, p: WallyPalette) -> Element<'_, Message> {
        column![
            row![
                iced_image(self.logo_handle.clone())
                    .width(Length::Fixed(44.0))
                    .height(Length::Fixed(44.0)),
                column![
                    text("About Wally").size(18).color(p.text),
                    text(format!("Version {}", env!("CARGO_PKG_VERSION")))
                        .size(13)
                        .color(p.muted),
                ]
                .spacing(2),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            card_box(
                p,
                10.0,
                12,
                column![
                    text("Lightweight Daily Wallpaper").size(13).color(p.text),
                    text("Native Rust + iced side panel designed to blend cleanly with Windows.")
                        .size(11)
                        .color(p.muted),
                ]
                .spacing(4)
                .into(),
            ),
            card_box(
                p,
                10.0,
                12,
                column![
                    text("Zero Bloat Guarantee").size(13).color(p.text),
                    text("Zero ads, zero telemetry, zero browser or search modifications.")
                        .size(11)
                        .color(p.muted),
                ]
                .spacing(4)
                .into(),
            ),
            text("License: MIT · github.com/swamimishra/wally")
                .size(11)
                .color(p.muted),
            text("Built by Swami Mishra with Gemini / Antigravity.")
                .size(11)
                .color(p.muted),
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

fn card_box<'a>(
    p: WallyPalette,
    radius: f32,
    pad: u16,
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    container(content)
        .width(Length::Fill)
        .padding(pad)
        .style(move |_| container::Style {
            background: Some(Background::Color(p.card)),
            border: Border {
                radius: radius.into(),
                width: 1.0,
                color: p.border,
            },
            ..Default::default()
        })
        .into()
}

fn setting_toggle_card<'a>(
    p: WallyPalette,
    title: &'a str,
    subtitle: &'a str,
    value: bool,
    on_toggle: fn(bool) -> Message,
) -> Element<'a, Message> {
    card_box(
        p,
        10.0,
        11,
        row![
            column![
                text(title).size(13).color(p.text),
                text(subtitle).size(11).color(p.muted),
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
    p: WallyPalette,
    title: &'a str,
    subtitle: &'a str,
    picker: Element<'a, Message>,
) -> Element<'a, Message> {
    card_box(
        p,
        10.0,
        11,
        row![
            column![
                text(title).size(13).color(p.text),
                text(subtitle).size(11).color(p.muted),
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

fn rail_button_style(
    p: WallyPalette,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let background = if active {
            p.card
        } else if hovered {
            p.card_hover
        } else {
            Color::TRANSPARENT
        };
        button::Style {
            background: Some(Background::Color(background)),
            text_color: if active { p.text } else { p.muted },
            border: Border {
                radius: 8.0.into(),
                width: if active { 1.0 } else { 0.0 },
                color: if active { p.border } else { Color::TRANSPARENT },
            },
            ..Default::default()
        }
    }
}

fn pill_button_style(
    p: WallyPalette,
    primary: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let disabled = matches!(status, button::Status::Disabled);
        if primary {
            let bg = if hovered {
                Color {
                    r: (p.accent.r * 0.92).max(0.0),
                    g: (p.accent.g * 0.92).max(0.0),
                    b: (p.accent.b * 0.92).max(0.0),
                    a: 1.0,
                }
            } else {
                p.accent
            };
            button::Style {
                background: Some(Background::Color(bg)),
                text_color: Color::WHITE,
                border: Border {
                    radius: 8.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        } else {
            button::Style {
                background: Some(Background::Color(if hovered {
                    p.subtle_btn_hover
                } else {
                    p.subtle_btn
                })),
                text_color: if disabled { p.muted } else { p.text },
                border: Border {
                    radius: 8.0.into(),
                    width: 1.0,
                    color: p.border,
                },
                ..Default::default()
            }
        }
    }
}

fn link_button_style(p: WallyPalette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, _status| button::Style {
        background: None,
        text_color: p.accent,
        border: Border::default(),
        ..Default::default()
    }
}

fn photo_tile_style(
    p: WallyPalette,
    selected: bool,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (border_width, border_color) = if active {
            (2.0, p.active_ring)
        } else if selected {
            (2.0, p.accent)
        } else if hovered {
            (1.5, p.muted)
        } else {
            (1.0, Color::TRANSPARENT)
        };
        button::Style {
            background: Some(Background::Color(Color::TRANSPARENT)),
            text_color: p.text,
            border: Border {
                radius: 8.0.into(),
                width: border_width,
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
