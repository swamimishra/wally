//! Offline-first `iced` 0.14 desktop UI: adaptive Windows Light/Dark Fluent side panel.

use std::{
    borrow::Borrow,
    collections::{HashMap, VecDeque},
    fmt::Write as _,
    path::{Path, PathBuf},
};

use iced::{
    Alignment, Background, Border, Color, ContentFit, Element, Length, Padding, Point, Shadow,
    Size, Subscription, Task, Theme, clipboard, keyboard,
    overlay::menu,
    system, theme,
    widget::{
        button, column, container, image as iced_image, pick_list, row, scrollable, stack, text,
        text_input, toggler,
    },
    window,
};
use wally_core::{
    ABOUT_SUMMARY_CHARS, BingMarket, CacheManifest, CachedPhoto, FitMode, PhotoSourceId,
    RotationInterval, Settings, ThemePreference, VersionCheck, release,
};

use crate::{
    GUI_WAKE_EVENT_NAME,
    i18n::{self, Language, Localized, Shown, long_date, shown, tr, trf},
    icon,
    icons::{self, Symbol},
    storage::AppStorage,
    tray::{TrayAction, TrayController, tray_subscription_stream},
    updater,
};

/// Name of the OS service that runs `wally --update` in the background (a translation key or a
/// proper name that [`tr`] passes through unchanged).
#[cfg(windows)]
const SCHEDULER_NAME: &str = "Task Scheduler";
#[cfg(target_os = "macos")]
const SCHEDULER_NAME: &str = "launchd";
#[cfg(all(unix, not(target_os = "macos")))]
const SCHEDULER_NAME: &str = "systemd timer";
#[cfg(not(any(windows, unix)))]
const SCHEDULER_NAME: &str = "scheduler.generic";

#[cfg(windows)]
const THEME_HINT: &str = "theme.hint_windows";
#[cfg(not(windows))]
const THEME_HINT: &str = "theme.hint_system";

#[cfg(windows)]
const LOCK_SCREEN_LABEL: &str = "lock.windows";
#[cfg(target_os = "macos")]
const LOCK_SCREEN_LABEL: &str = "lock.macos";
#[cfg(all(unix, not(target_os = "macos")))]
const LOCK_SCREEN_LABEL: &str = "lock.linux";
#[cfg(not(any(windows, unix)))]
const LOCK_SCREEN_LABEL: &str = "lock.generic";

const MAX_PREVIEW_HANDLES: usize = 3;
const MAX_THUMB_HANDLES: usize = 48;
const SIDE_PANEL_WIDTH: f32 = 442.0;
const SIDE_PANEL_HEIGHT: f32 = 690.0;
const GITHUB_REPO_URL: &str = "https://github.com/swamimishra/wally";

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
pub fn run(start_minimized: bool, screenshot_dir: Option<PathBuf>) -> iced::Result {
    iced::application(
        move || {
            WallyApp::new(
                start_minimized && screenshot_dir.is_none(),
                screenshot_dir.clone(),
            )
        },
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
    Feedback,
    About,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LibraryTab {
    Themes,
    Favorites,
    Collections,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FeedbackCategory {
    Bug,
    Feature,
    Question,
}

impl FeedbackCategory {
    const ALL: [Self; 3] = [Self::Bug, Self::Feature, Self::Question];

    /// English name, used in the GitHub issue so maintainers can read it.
    const fn label(self) -> &'static str {
        match self {
            Self::Bug => "Bug report",
            Self::Feature => "Feature idea",
            Self::Question => "Question",
        }
    }

    /// Name shown in the app, in the current language.
    fn shown(self) -> &'static str {
        tr(match self {
            Self::Bug => "feedback.bug",
            Self::Feature => "feedback.feature",
            Self::Question => "feedback.question",
        })
    }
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
    heart: Color,
    subtle_btn: Color,
    subtle_btn_hover: Color,
    /// Fill of dropdowns and text boxes (Windows 11 "control fill").
    control: Color,
    control_hover: Color,
    control_pressed: Color,
    /// Thin outline of dropdowns, text boxes and the off toggle track.
    control_border: Color,
    /// Background of an open dropdown list and its hovered row.
    menu: Color,
    menu_hover: Color,
    /// Outline and knob of a toggle that is off.
    toggle_off: Color,
    /// Scrollbar thumb.
    scroller: Color,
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
                heart: Color::from_rgb8(244, 96, 122),
                subtle_btn: Color::from_rgb8(49, 53, 64),
                subtle_btn_hover: Color::from_rgb8(60, 66, 80),
                control: Color::from_rgb8(53, 57, 66),
                control_hover: Color::from_rgb8(61, 65, 76),
                control_pressed: Color::from_rgb8(47, 50, 58),
                control_border: Color::from_rgb8(78, 84, 98),
                menu: Color::from_rgb8(44, 47, 56),
                menu_hover: Color::from_rgb8(60, 64, 76),
                toggle_off: Color::from_rgb8(196, 201, 210),
                scroller: Color::from_rgb8(98, 105, 120),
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
                heart: Color::from_rgb8(212, 48, 78),
                subtle_btn: Color::WHITE,
                subtle_btn_hover: Color::from_rgb8(239, 243, 249),
                control: Color::from_rgb8(251, 251, 252),
                control_hover: Color::from_rgb8(245, 246, 248),
                control_pressed: Color::from_rgb8(240, 241, 244),
                control_border: Color::from_rgb8(210, 214, 221),
                menu: Color::WHITE,
                menu_hover: Color::from_rgb8(241, 243, 247),
                toggle_off: Color::from_rgb8(112, 116, 124),
                scroller: Color::from_rgb8(186, 191, 200),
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
    library_tab: LibraryTab,
    feedback_category: FeedbackCategory,
    feedback_note: String,
    system_dark: bool,
    status: String,
    updating: bool,
    task_installed: bool,
    tray: TrayController,
    /// How many photos the chosen photo folders hold (worked out when they change).
    folder_photo_count: Option<usize>,
    window_id: Option<window::Id>,
    image_cache: BoundedHandleCache,
    logo_handle: iced_image::Handle,
    /// Set by `--screenshots DIR`: capture each main screen into DIR, then exit.
    screenshot_dir: Option<PathBuf>,
    screenshots_started: bool,
    /// Whether a Settings dropdown is open.
    picker_open: bool,
    /// Flipped when Settings scrolls while a dropdown is open, to close it (see `view_settings`).
    settings_scroll_flip: bool,
    /// What Wally knows about newer versions (`version-check.json`).
    version_check: VersionCheck,
}

/// Screens captured by `--screenshots`, in order: (file name, panel, dark theme).
const SCREENSHOTS: [(&str, ActivePanel, bool); 5] = [
    ("home", ActivePanel::Home, false),
    ("library", ActivePanel::Library, false),
    ("settings", ActivePanel::Settings, false),
    ("about", ActivePanel::About, false),
    ("home-dark", ActivePanel::Home, true),
];

#[derive(Debug, Clone)]
enum Message {
    NoOp,
    /// A Settings dropdown opened or closed (tracked so scrolling can close it).
    PickerOpened,
    PickerClosed,
    SettingsScrolled,
    ShowWindow,
    WindowOpened(window::Id),
    CloseRequested(window::Id),
    SystemThemeChanged(theme::Mode),
    KeyboardEvent(keyboard::Event),
    TrayEvent(TrayAction),
    SwitchPanel(ActivePanel),
    SwitchLibraryTab(LibraryTab),
    SelectAndApply(usize),
    PrevDay,
    NextDay,
    ToggleFavorite(String),
    HidePhoto(String),
    UnhidePhoto(String),
    TogglePause(bool),
    AddCollectionPhotos,
    RemoveCollectionPhoto(String),
    AddPhotoFolder,
    RemovePhotoFolder(usize),
    TriggerUpdate,
    UpdateFinished(Result<Option<String>, String>),
    ThemeSelected(ThemePreference),
    FitModeSelected(FitMode),
    RetentionSelected(usize),
    SourceSelected(PhotoSourceId),
    MarketSelected(BingMarket),
    LanguageSelected(Language),
    ToggleFillAllSources(bool),
    NasaKeyChanged(String),
    ScreenshotStep(usize),
    ScreenshotTaken(usize, window::Screenshot),
    RotationSelected(RotationInterval),
    ToggleRotateFavorites(bool),
    ToggleShuffleRotation(bool),
    RotationTick,
    ToggleLockScreen(bool),
    ToggleStartAtLogon(bool),
    ToggleBackgroundTray(bool),
    FeedbackCategorySelected(FeedbackCategory),
    FeedbackNoteChanged(String),
    SubmitFeedbackGitHub,
    CopyDiagnostics,
    OpenUrl(String),
    VersionChecked(VersionCheck),
    DismissVersionNotice,
    ToggleVersionCheck(bool),
}

impl WallyApp {
    fn new(start_minimized: bool, screenshot_dir: Option<PathBuf>) -> (Self, Task<Message>) {
        let storage = AppStorage::open_default().ok();
        let mut recovered_files: Vec<&str> = Vec::new();
        let mut settings = match storage.as_ref().map(AppStorage::load_settings_checked) {
            Some(Ok((loaded, backup))) => {
                if backup.is_some() {
                    recovered_files.push(tr("status.recovered_settings"));
                }
                loaded
            }
            _ => Settings::default(),
        };
        // README screenshots stay in English; otherwise follow the saved language.
        i18n::set_language(if screenshot_dir.is_some() {
            Language::En
        } else {
            Language::from_code(&settings.language)
        });
        if !settings.deduplicate_photos {
            settings.deduplicate_photos = true;
            if let Some(store) = &storage {
                let _ = store.save_settings(&settings);
            }
        }
        let mut manifest = match storage.as_ref().map(AppStorage::load_manifest_checked) {
            Some(Ok((loaded, backup))) => {
                if backup.is_some() {
                    recovered_files.push(tr("status.recovered_library"));
                }
                loaded
            }
            _ => CacheManifest::default(),
        };
        if let Some(store) = &storage
            && updater::deduplicate_manifest(store, &mut manifest) > 0
        {
            let _ = store.save_manifest(&manifest);
        }
        let task_installed = updater::is_task_installed();
        let system_dark = wally_platform::system_uses_dark_theme();

        let mut tray = TrayController::new();
        tray.set_paused(settings.pause_changes);
        let mut status = if !recovered_files.is_empty() {
            trf(
                "status.recovered",
                &[&recovered_files.join(tr("status.and"))],
            )
        } else if manifest.items.is_empty() {
            tr("status.click_refresh").to_owned()
        } else {
            String::new()
        };

        if settings.background_tray_mode
            && let Err(err) = tray.set_enabled(true)
        {
            status = trf("status.tray_unavailable", &[&err]);
        } else if start_minimized && !settings.background_tray_mode {
            status = tr("status.started_normally").to_owned();
        }

        let version_check = storage
            .as_ref()
            .map(AppStorage::load_version_check)
            .unwrap_or_default();
        // Ask GitHub about a newer version in the background, at most once a day. The window
        // never waits for it (offline-first), and screenshots stay the same on every run.
        let version_task = match &storage {
            Some(store)
                if screenshot_dir.is_none()
                    && settings.check_for_new_versions
                    && version_check.is_due(updater::current_unix_epoch_secs()) =>
            {
                let store = store.clone();
                let settings = settings.clone();
                Task::perform(
                    async move {
                        updater::check_for_new_version(
                            &store,
                            &settings,
                            updater::current_unix_epoch_secs(),
                        )
                    },
                    Message::VersionChecked,
                )
            }
            _ => Task::none(),
        };

        let mut app = Self {
            storage,
            settings,
            selected_idx: active_index(&manifest),
            manifest,
            active_panel: ActivePanel::Home,
            library_tab: LibraryTab::Themes,
            feedback_category: FeedbackCategory::Bug,
            feedback_note: String::new(),
            system_dark,
            status,
            updating: false,
            task_installed,
            tray,
            folder_photo_count: None,
            window_id: None,
            image_cache: BoundedHandleCache::default(),
            logo_handle: icon::ui_handle(),
            screenshot_dir,
            screenshots_started: false,
            picker_open: false,
            settings_scroll_flip: false,
            version_check,
        };
        app.warm_visible_handles();
        app.count_folder_photos();

        let init_task = window::oldest().map(|id| id.map_or(Message::NoOp, Message::WindowOpened));
        // After an upgrade (or when sources or markets were added) fill the library straight
        // away, instead of showing only what the older version kept until the next scheduled
        // update. The same debounce as the scheduled update applies, so it is a no-op otherwise.
        let launch_update = app.screenshot_dir.is_none()
            && app.storage.is_some()
            && !app.manifest.items.is_empty()
            && updater::update_due(&app.settings, &app.manifest);
        if launch_update {
            app.updating = true;
            app.status = tr("status.fetching").to_owned();
            let update = Task::perform(
                async { updater::run_update(false, false).map_err(|err| err.to_string()) },
                Message::UpdateFinished,
            );
            return (app, Task::batch([init_task, version_task, update]));
        }
        (app, Task::batch([init_task, version_task]))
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
        // Only spawn the lightweight 60-second check thread when intra-day rotation is enabled.
        if self.settings.rotation_interval != RotationInterval::Daily {
            subs.push(Subscription::run(rotation_tick_stream).map(|()| Message::RotationTick));
        }
        Subscription::batch(subs)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::NoOp => {}
            Message::PickerOpened => self.picker_open = true,
            Message::PickerClosed => self.picker_open = false,
            Message::SettingsScrolled => {
                if self.picker_open {
                    self.picker_open = false;
                    self.settings_scroll_flip = !self.settings_scroll_flip;
                }
            }
            Message::ShowWindow => return self.restore_and_focus_window(),
            Message::WindowOpened(id) => {
                self.window_id = Some(id);
                if self.screenshot_dir.is_some() && !self.screenshots_started {
                    self.screenshots_started = true;
                    return self.update(Message::ScreenshotStep(0));
                }
            }
            Message::ScreenshotStep(step) => {
                let (Some((_, panel, dark)), Some(id)) = (SCREENSHOTS.get(step), self.window_id)
                else {
                    return iced::exit();
                };
                self.active_panel = *panel;
                self.settings.theme_mode = if *dark {
                    ThemePreference::Dark
                } else {
                    ThemePreference::Light
                };
                self.warm_visible_handles();
                // Give images a moment to load and the frame to redraw before capturing.
                return Task::perform(
                    async { std::thread::sleep(std::time::Duration::from_millis(1500)) },
                    |()| Message::NoOp,
                )
                .chain(
                    window::screenshot(id).map(move |shot| Message::ScreenshotTaken(step, shot)),
                );
            }
            Message::ScreenshotTaken(step, shot) => {
                if let (Some(dir), Some((name, _, _))) =
                    (&self.screenshot_dir, SCREENSHOTS.get(step))
                {
                    let path = dir.join(format!("{name}.png"));
                    let saved = std::fs::create_dir_all(dir).ok().and_then(|()| {
                        image::RgbaImage::from_raw(
                            shot.size.width,
                            shot.size.height,
                            shot.rgba.to_vec(),
                        )
                    });
                    match saved.map(|img| img.save(&path)) {
                        Some(Ok(())) => println!("saved {}", path.display()),
                        _ => eprintln!("could not save {}", path.display()),
                    }
                }
                return self.update(Message::ScreenshotStep(step + 1));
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
                        self.apply_index(next_idx);
                    }
                }
                TrayAction::AboutPhoto => {
                    // Open the story of the photo on the desktop; without a web page,
                    // show it in the app instead.
                    let url = self
                        .manifest
                        .active_id
                        .as_deref()
                        .and_then(|id| self.manifest.items.iter().find(|i| i.entry.id == id))
                        .and_then(|item| item.entry.learn_more_url())
                        .map(str::to_owned);
                    match url {
                        Some(url) => return self.update(Message::OpenUrl(url)),
                        None => return self.restore_and_focus_window(),
                    }
                }
                TrayAction::TogglePause => {
                    return self.update(Message::TogglePause(!self.settings.pause_changes));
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
            Message::SwitchLibraryTab(tab) => {
                self.library_tab = tab;
                if !self.updating {
                    self.status.clear();
                }
            }
            Message::SelectAndApply(idx) => {
                self.apply_index(idx);
            }
            Message::PrevDay => {
                if self.selected_idx + 1 < self.manifest.items.len() {
                    self.apply_index(self.selected_idx + 1);
                }
            }
            Message::NextDay => {
                if self.selected_idx > 0 {
                    self.apply_index(self.selected_idx - 1);
                }
            }
            Message::ToggleFavorite(id) => {
                let is_fav = self.manifest.toggle_favorite(&id);
                self.persist_manifest();
                self.status = if is_fav {
                    tr("status.fav_added").to_owned()
                } else {
                    tr("status.fav_removed").to_owned()
                };
            }
            Message::HidePhoto(id) => {
                if let Some(storage) = &self.storage {
                    match updater::hide_photo(storage, &mut self.manifest, &self.settings, &id) {
                        Ok(msg) => self.status = msg,
                        Err(err) => self.status = trf("status.hide_failed", &[&err]),
                    }
                    self.selected_idx = active_index(&self.manifest)
                        .min(self.manifest.items.len().saturating_sub(1));
                    self.warm_visible_handles();
                }
            }
            Message::UnhidePhoto(id) => {
                if let Some(storage) = &self.storage {
                    let selected = self
                        .manifest
                        .items
                        .get(self.selected_idx)
                        .map(|item| item.entry.id.clone());
                    match updater::unhide_photo(storage, &mut self.manifest, &id) {
                        Ok(msg) => self.status = msg,
                        Err(err) => self.status = trf("status.hide_failed", &[&err]),
                    }
                    // Keep the same photo selected; the list may have shifted.
                    self.selected_idx = selected
                        .and_then(|sel| self.manifest.items.iter().position(|i| i.entry.id == sel))
                        .unwrap_or(0);
                    if self.manifest.hidden.is_empty() && self.library_tab == LibraryTab::Hidden {
                        self.library_tab = LibraryTab::Themes;
                    }
                    self.warm_visible_handles();
                }
            }
            Message::TogglePause(paused) => {
                self.settings.pause_changes = paused;
                self.persist_settings();
                self.tray.set_paused(paused);
                self.status = if paused {
                    tr("status.paused").to_owned()
                } else {
                    tr("status.resumed").to_owned()
                };
            }
            Message::AddCollectionPhotos => match wally_platform::pick_image_files() {
                Ok(paths) if !paths.is_empty() => {
                    if let Some(storage) = &self.storage {
                        match updater::import_local_photos(storage, &mut self.manifest, &paths) {
                            Ok(count) => {
                                self.selected_idx = 0;
                                self.image_cache.clear();
                                self.warm_visible_handles();
                                self.library_tab = LibraryTab::Collections;
                                self.apply_index(0);
                                self.status = trf("status.imported", &[&count]);
                            }
                            Err(err) => {
                                self.status = trf("status.import_failed", &[&err]);
                            }
                        }
                    }
                }
                Ok(_) => {}
                Err(err) => {
                    self.status = trf("status.picker_failed", &[&err]);
                }
            },
            Message::RemoveCollectionPhoto(id) => {
                if let Some(storage) = &self.storage {
                    match updater::remove_local_photo(storage, &mut self.manifest, &id) {
                        Ok(()) => {
                            self.selected_idx = self
                                .selected_idx
                                .min(self.manifest.items.len().saturating_sub(1));
                            self.image_cache.clear();
                            self.warm_visible_handles();
                            self.status = tr("status.collection_removed").to_owned();
                        }
                        Err(err) => self.status = trf("status.remove_failed", &[&err]),
                    }
                }
            }
            Message::TriggerUpdate => {
                if !self.updating {
                    self.updating = true;
                    self.status = tr("status.fetching").to_owned();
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
                            self.selected_idx = active_index(&manifest);
                            self.manifest = manifest;
                            self.image_cache.clear();
                            self.warm_visible_handles();
                        }
                        self.status = msg.unwrap_or_else(|| tr("status.up_to_date").to_owned());
                    }
                    Err(err) => {
                        self.status = trf("status.update_failed", &[&err]);
                    }
                }
            }
            Message::ThemeSelected(pref) => {
                self.settings.theme_mode = pref;
                self.persist_settings();
                self.status = trf("status.theme_set", &[&pref.localized()]);
            }
            Message::FitModeSelected(fit) => {
                self.settings.fit_mode = fit;
                self.persist_settings();
                self.status = trf("status.fit_set", &[&fit.localized()]);
            }
            Message::RetentionSelected(count) => {
                self.settings.retention_days = count;
                self.persist_settings();
                self.status = trf("status.keep_set", &[&count]);
            }
            Message::SourceSelected(source) => {
                self.settings.source = source;
                self.persist_settings();
                self.status = trf("status.source_set", &[&source.localized()]);
                if source == PhotoSourceId::Folder {
                    self.count_folder_photos();
                    self.show_next_folder_photo();
                }
            }
            Message::AddPhotoFolder => match wally_platform::pick_folder() {
                Ok(Some(folder)) => {
                    let folder = folder.to_string_lossy().into_owned();
                    if !self.settings.photo_folders.contains(&folder) {
                        self.settings.photo_folders.push(folder);
                        self.persist_settings();
                    }
                    self.count_folder_photos();
                    self.status = trf(
                        "status.folder_added",
                        &[&self.folder_photo_count.unwrap_or(0)],
                    );
                    if self.settings.source == PhotoSourceId::Folder {
                        self.show_next_folder_photo();
                    }
                }
                Ok(None) => {}
                Err(err) => self.status = trf("status.picker_failed", &[&err]),
            },
            Message::RemovePhotoFolder(idx) => {
                if idx < self.settings.photo_folders.len() {
                    self.settings.photo_folders.remove(idx);
                    self.persist_settings();
                    self.count_folder_photos();
                    self.status = tr("status.folder_removed").to_owned();
                }
            }
            Message::LanguageSelected(language) => {
                self.settings.language = language.code().to_owned();
                self.persist_settings();
                i18n::set_language(language);
                self.status = trf("status.language_set", &[&i18n::current().native_name()]);
            }
            Message::MarketSelected(market) => {
                self.settings.region = market.0.to_owned();
                self.persist_settings();
                self.status = trf("status.market_set", &[&market.localized()]);
            }
            Message::ToggleFillAllSources(enabled) => {
                self.settings.fill_library_from_all_sources = enabled;
                self.persist_settings();
                self.status = if enabled {
                    tr("status.fill_on").to_owned()
                } else {
                    tr("status.fill_off").to_owned()
                };
            }
            Message::NasaKeyChanged(key) => {
                self.settings.nasa_api_key = key.trim().to_owned();
                self.persist_settings();
            }
            Message::ToggleLockScreen(enabled) => {
                self.settings.set_lock_screen = enabled;
                self.persist_settings();
                self.status = if enabled {
                    tr("status.lock_on").to_owned()
                } else {
                    tr("status.lock_off").to_owned()
                };
            }
            Message::RotationSelected(interval) => {
                self.settings.rotation_interval = interval;
                if interval != RotationInterval::Daily && !self.settings.start_at_logon {
                    // Ensure Task Scheduler runs automatically even with window closed (0 MB idle).
                    self.settings.start_at_logon = true;
                }
                self.persist_settings();
                match updater::sync_task_schedule(self.settings.start_at_logon, interval.hours()) {
                    Ok(msg) => {
                        self.task_installed = self.settings.start_at_logon;
                        self.status = msg;
                    }
                    Err(err) => {
                        self.status = trf("status.scheduler_failed", &[&err]);
                    }
                }
            }
            Message::ToggleRotateFavorites(enabled) => {
                self.settings.rotate_favorites_only = enabled;
                self.persist_settings();
                let favorites = self.manifest.favorite_ids.len();
                self.status = match (enabled, favorites) {
                    (false, _) => tr("status.rotate_all").to_owned(),
                    (true, 0 | 1) => tr("status.rotate_fav_few").to_owned(),
                    (true, n) => trf("status.rotate_fav", &[&n]),
                };
            }
            Message::ToggleShuffleRotation(enabled) => {
                self.settings.shuffle_rotation = enabled;
                self.persist_settings();
                self.status = if enabled {
                    tr("status.shuffle_on").to_owned()
                } else {
                    tr("status.shuffle_off").to_owned()
                };
            }
            Message::RotationTick => {
                let hours = self.settings.rotation_interval.hours();
                if hours > 0
                    && !self.updating
                    && !self.settings.pause_changes
                    && let Some(storage) = &self.storage
                    && self
                        .manifest
                        .should_rotate(updater::current_unix_epoch_secs(), hours)
                {
                    match updater::rotate_next_wallpaper(
                        storage,
                        &mut self.manifest,
                        &self.settings,
                    ) {
                        Ok(Some(msg)) => {
                            self.selected_idx = active_index(&self.manifest);
                            self.warm_visible_handles();
                            self.status = msg;
                        }
                        Ok(None) => {}
                        Err(err) => {
                            self.status = trf("status.rotate_failed", &[&err]);
                        }
                    }
                }
            }
            Message::ToggleStartAtLogon(enabled) => {
                self.settings.start_at_logon = enabled;
                self.persist_settings();
                match updater::sync_task_schedule(enabled, self.settings.rotation_interval.hours())
                {
                    Ok(msg) => {
                        self.task_installed = enabled;
                        self.status = msg;
                    }
                    Err(err) => {
                        self.status = trf("status.scheduler_failed", &[&err]);
                    }
                }
            }
            Message::ToggleBackgroundTray(enabled) => {
                self.settings.background_tray_mode = enabled;
                self.persist_settings();
                match self.tray.set_enabled(enabled) {
                    Ok(()) => {
                        self.status = if enabled {
                            tr("status.tray_on").to_owned()
                        } else {
                            tr("status.tray_off").to_owned()
                        };
                    }
                    Err(err) => {
                        self.settings.background_tray_mode = false;
                        self.persist_settings();
                        self.status = trf("status.tray_failed", &[&err]);
                    }
                }
            }
            Message::FeedbackCategorySelected(cat) => {
                self.feedback_category = cat;
            }
            Message::FeedbackNoteChanged(note) => {
                self.feedback_note = note;
            }
            Message::SubmitFeedbackGitHub => {
                let url = self.build_github_issue_url();
                match wally_platform::open_external_url(&url) {
                    Ok(()) => {
                        self.status = tr("status.feedback_opened").to_owned();
                    }
                    Err(err) => {
                        self.status = trf("status.browser_failed", &[&err]);
                    }
                }
            }
            Message::CopyDiagnostics => {
                let diag = self.diagnostics_summary();
                self.status = tr("status.diag_copied").to_owned();
                return clipboard::write(diag);
            }
            Message::OpenUrl(url) => {
                if let Err(err) = wally_platform::open_external_url(&url) {
                    self.status = trf("status.browser_failed", &[&err]);
                }
            }
            Message::VersionChecked(check) => {
                self.version_check = check;
            }
            Message::DismissVersionNotice => {
                if let Some(version) = self.new_version() {
                    self.version_check.dismiss(version);
                    if let Some(storage) = &self.storage {
                        let _ = storage.save_version_check(&self.version_check);
                    }
                }
            }
            Message::ToggleVersionCheck(enabled) => {
                self.settings.check_for_new_versions = enabled;
                self.persist_settings();
                self.status = if enabled {
                    tr("status.version_check_on").to_owned()
                } else {
                    tr("status.version_check_off").to_owned()
                };
                if enabled
                    && let Some(storage) = &self.storage
                    && self
                        .version_check
                        .is_due(updater::current_unix_epoch_secs())
                {
                    let store = storage.clone();
                    let settings = self.settings.clone();
                    return Task::perform(
                        async move {
                            updater::check_for_new_version(
                                &store,
                                &settings,
                                updater::current_unix_epoch_secs(),
                            )
                        },
                        Message::VersionChecked,
                    );
                }
            }
        }
        Task::none()
    }

    /// The newer version to tell people about, if checks are on and they haven't said "Not now".
    fn new_version(&self) -> Option<wally_core::Version> {
        self.settings
            .check_for_new_versions
            .then(|| self.version_check.notice(env!("CARGO_PKG_VERSION")))
            .flatten()
    }

    fn view_version_notice(&self, p: WallyPalette) -> Option<Element<'_, Message>> {
        let version = self.new_version()?;
        let page = release::release_page_url(version);
        Some(card_box(
            p,
            10.0,
            10,
            row![
                column![
                    text(trf("notice.new_version", &[&version]))
                        .size(13)
                        .color(p.text),
                    text(trf("notice.you_have", &[&env!("CARGO_PKG_VERSION")]))
                        .size(11)
                        .color(p.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                button(text(tr("notice.later")).size(12))
                    .padding([6, 10])
                    .style(pill_button_style(p, false))
                    .on_press(Message::DismissVersionNotice),
                button(text(tr("notice.get")).size(12))
                    .padding([6, 10])
                    .style(pill_button_style(p, true))
                    .on_press(Message::OpenUrl(page)),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .into(),
        ))
    }

    fn apply_index(&mut self, idx: usize) {
        let Some(id) = self
            .manifest
            .items
            .get(idx)
            .map(|item| item.entry.id.clone())
        else {
            return;
        };
        self.selected_idx = idx;
        self.warm_visible_handles();
        if let Some(storage) = &self.storage {
            match updater::apply_cached_photo(storage, &mut self.manifest, &self.settings, &id) {
                Ok(msg) => self.status = msg,
                Err(err) => self.status = trf("status.apply_failed", &[&err]),
            }
        }
    }

    fn diagnostics_summary(&self) -> String {
        format!(
            "Wally v{}\nOS: {}\nPhotos: {} (Favorites: {})\nTray Mode: {}\n{}: {}\nTheme: {}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            self.manifest.items.len(),
            self.manifest.favorite_ids.len(),
            self.settings.background_tray_mode,
            SCHEDULER_NAME,
            self.task_installed,
            self.settings.theme_mode.label(),
        )
    }

    fn build_github_issue_url(&self) -> String {
        let title_prefix = match self.feedback_category {
            FeedbackCategory::Bug => "[Bug]",
            FeedbackCategory::Feature => "[Feature]",
            FeedbackCategory::Question => "[Feedback]",
        };
        let note_clean = self.feedback_note.trim();
        let summary = if note_clean.is_empty() {
            String::from("Feedback from Wally desktop app")
        } else {
            note_clean.lines().next().unwrap_or(note_clean).to_owned()
        };
        let title = format!("{title_prefix} {summary}");
        let body = format!(
            "### Feedback ({})\n{}\n\n---\n### App Details\n```\n{}\n```",
            self.feedback_category.label(),
            if note_clean.is_empty() {
                "(write details here)"
            } else {
                note_clean
            },
            self.diagnostics_summary()
        );
        format!(
            "{GITHUB_REPO_URL}/issues/new?title={}&body={}",
            percent_encode(&title),
            percent_encode(&body)
        )
    }

    fn view(&self) -> Element<'_, Message> {
        let p = self.palette_tokens();
        let body = match self.active_panel {
            ActivePanel::Home => self.view_home(p),
            ActivePanel::Library => self.view_library(p),
            ActivePanel::Settings => self.view_settings(p),
            ActivePanel::Feedback => self.view_feedback(p),
            ActivePanel::About => self.view_about(p),
        };

        let mut content = column![body].spacing(8).padding(12).height(Length::Fill);
        if !self.status.is_empty() {
            content = content.push(
                container(text(&self.status).size(12).color(p.text))
                    .width(Length::Fill)
                    .padding([7, 12])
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
        content = content.push(made_in_india_badge(p));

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
        let nav_item = |symbol: Symbol, label: &'static str, panel: ActivePanel| {
            let active = self.active_panel == panel;
            let icon_color = if active { p.accent } else { p.muted };
            let text_color = if active { p.text } else { p.muted };
            let indicator = container(row![].width(Length::Fixed(3.0)).height(Length::Fixed(22.0)))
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
                    column![
                        icons::view(symbol, 19.0, icon_color),
                        text(label).size(10).color(text_color),
                    ]
                    .spacing(3)
                    .width(Length::Fill)
                    .align_x(Alignment::Center),
                ]
                .spacing(2)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([8, 4])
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
                nav_item(Symbol::Home, tr("nav.home"), ActivePanel::Home),
                nav_item(Symbol::Library, tr("nav.library"), ActivePanel::Library),
                container(row![].height(Length::Fill)).height(Length::Fill),
                nav_item(Symbol::Settings, tr("nav.settings"), ActivePanel::Settings),
                nav_item(Symbol::Feedback, tr("nav.feedback"), ActivePanel::Feedback),
                nav_item(Symbol::About, tr("nav.about"), ActivePanel::About),
            ]
            .spacing(6)
            .padding(6)
            .align_x(Alignment::Center),
        )
        .width(Length::Fixed(70.0))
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
            tr("home.welcome_new")
        } else {
            tr("home.welcome_back")
        };

        let header = row![
            column![
                text(greeting).size(19).color(p.text),
                if self.settings.pause_changes {
                    Element::from(
                        row![
                            text(tr("home.paused")).size(11).color(p.accent),
                            button(text(tr("home.resume")).size(11))
                                .padding([1, 8])
                                .style(pill_button_style(p, false))
                                .on_press(Message::TogglePause(false)),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                } else {
                    text(trf("home.keeps", &[&self.settings.retention_days]))
                        .size(11)
                        .color(p.muted)
                        .into()
                },
            ]
            .spacing(2),
            container(row![].width(Length::Fill)).width(Length::Fill),
            button(
                row![
                    icons::view(Symbol::Refresh, 14.0, p.text),
                    text(if self.updating {
                        tr("home.syncing")
                    } else {
                        tr("home.refresh")
                    })
                    .size(12),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([6, 11])
            .style(pill_button_style(p, false))
            .on_press_maybe((!self.updating).then_some(Message::TriggerUpdate)),
        ]
        .align_y(Alignment::Center);

        let hero: Element<'_, Message> = if let Some(item) =
            self.manifest.items.get(self.selected_idx)
        {
            let is_active = self.manifest.active_id.as_deref() == Some(item.entry.id.as_str());
            let is_fav = self.manifest.is_favorite(&item.entry.id);
            // A photo from the user's folders is already theirs to keep.
            let can_favorite = item.entry.source != PhotoSourceId::Folder;
            let item_id = item.entry.id.clone();

            let img_view: Element<'_, Message> =
                if let Some(handle) = self.cached_preview_handle(item) {
                    iced_image(handle)
                        .width(Length::Fill)
                        .height(Length::Fixed(196.0))
                        .content_fit(ContentFit::Cover)
                        .border_radius(8.0)
                        .into()
                } else {
                    container(text(tr("home.preview_unavailable")).size(12).color(p.muted))
                        .width(Length::Fill)
                        .height(Length::Fixed(196.0))
                        .align_x(Alignment::Center)
                        .align_y(Alignment::Center)
                        .into()
                };

            let status_tag = if is_active { tr("home.active") } else { "" };

            let mut details = column![
                img_view,
                text(&item.entry.title).size(16).color(p.text),
                text(format!(
                    "{} · {} · {}{}",
                    long_date(&item.entry.date),
                    item.entry.source.localized(),
                    item.entry.credit,
                    status_tag
                ))
                .size(11)
                .color(p.muted),
            ]
            .spacing(8);
            if let Some(story) = about_line(p, &item.entry) {
                details = details.push(story);
            }

            card_box(
                p,
                12.0,
                10,
                details
                    .push(
                        row![
                            button(
                                row![
                                    icons::view(
                                        if is_fav {
                                            Symbol::HeartFilled
                                        } else {
                                            Symbol::HeartOutline
                                        },
                                        14.0,
                                        if is_fav { p.heart } else { p.text },
                                    ),
                                    text(if is_fav {
                                        tr("home.favorited")
                                    } else {
                                        tr("home.favorite")
                                    })
                                    .size(12),
                                ]
                                .spacing(6)
                                .align_y(Alignment::Center),
                            )
                            .padding([6, 12])
                            .style(pill_button_style(p, false))
                            .on_press_maybe(
                                can_favorite.then_some(Message::ToggleFavorite(item_id.clone()))
                            ),
                            button(text(tr("home.hide")).size(12))
                                .padding([6, 12])
                                .style(pill_button_style(p, false))
                                .on_press_maybe(
                                    can_favorite.then_some(Message::HidePhoto(item_id))
                                ),
                            container(row![].width(Length::Fill)).width(Length::Fill),
                            button(text("←").size(12))
                                .padding([6, 11])
                                .style(pill_button_style(p, false))
                                .on_press_maybe(
                                    (self.selected_idx + 1 < self.manifest.items.len())
                                        .then_some(Message::PrevDay),
                                ),
                            button(text("→").size(12))
                                .padding([6, 11])
                                .style(pill_button_style(p, false))
                                .on_press_maybe(
                                    (self.selected_idx > 0).then_some(Message::NextDay)
                                ),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .into(),
            )
        } else {
            card_box(
                p,
                12.0,
                18,
                column![
                    text(tr("home.empty_title")).size(16).color(p.text),
                    text(tr("home.empty_body")).size(12).color(p.muted),
                ]
                .spacing(6)
                .align_x(Alignment::Center)
                .into(),
            )
        };

        let notice = self.view_version_notice(p);
        let recent_header = row![
            text(tr("home.highlights")).size(12).color(p.muted),
            container(row![].width(Length::Fill)).width(Length::Fill),
            button(text(tr("home.open_library")).size(11).color(p.accent))
                .padding([2, 6])
                .style(link_button_style(p))
                .on_press(Message::SwitchPanel(ActivePanel::Library)),
        ]
        .align_y(Alignment::Center);

        let recent_indices: Vec<usize> = self
            .manifest
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| (!item.entry.source.is_users_own()).then_some(i))
            // One row fewer while the new-version notice is showing, so everything still fits.
            .take(if notice.is_some() { 3 } else { 6 })
            .collect();
        let recent_grid = self.build_photo_grid(p, &recent_indices, 106.0);

        let mut page = column![header].spacing(10).height(Length::Fill);
        if let Some(notice) = notice {
            page = page.push(notice);
        }
        page.push(hero).push(recent_header).push(recent_grid).into()
    }

    fn view_library(&self, p: WallyPalette) -> Element<'_, Message> {
        let visible_indices: Vec<usize> = self
            .manifest
            .items
            .iter()
            .enumerate()
            .filter_map(|(idx, item)| match self.library_tab {
                LibraryTab::Themes => (!item.entry.source.is_users_own()).then_some(idx),
                LibraryTab::Favorites => self.manifest.is_favorite(&item.entry.id).then_some(idx),
                LibraryTab::Collections => {
                    (item.entry.source == PhotoSourceId::Local).then_some(idx)
                }
                LibraryTab::Hidden => None,
            })
            .collect();

        let header = row![
            text(tr("nav.library")).size(19).color(p.text),
            container(row![].width(Length::Fill)).width(Length::Fill),
            text(trf(
                "library.items",
                &[&if self.library_tab == LibraryTab::Hidden {
                    self.manifest.hidden.len()
                } else {
                    visible_indices.len()
                }]
            ))
            .size(12)
            .color(p.muted),
        ]
        .align_y(Alignment::Center);

        let mut tab_bar = row![
            tab_button(
                p,
                tr("library.themes"),
                self.library_tab == LibraryTab::Themes,
                Message::SwitchLibraryTab(LibraryTab::Themes),
            ),
            tab_button(
                p,
                tr("library.favorites"),
                self.library_tab == LibraryTab::Favorites,
                Message::SwitchLibraryTab(LibraryTab::Favorites),
            ),
            tab_button(
                p,
                tr("library.collections"),
                self.library_tab == LibraryTab::Collections,
                Message::SwitchLibraryTab(LibraryTab::Collections),
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        // The Hidden tab shows up once something is hidden; that's where Unhide is.
        if !self.manifest.hidden.is_empty() || self.library_tab == LibraryTab::Hidden {
            tab_bar = tab_bar.push(tab_button(
                p,
                tr("library.hidden"),
                self.library_tab == LibraryTab::Hidden,
                Message::SwitchLibraryTab(LibraryTab::Hidden),
            ));
        }
        tab_bar = tab_bar.push(container(row![].width(Length::Fill)).width(Length::Fill));

        if self.library_tab == LibraryTab::Collections {
            tab_bar = tab_bar.push(
                button(
                    row![
                        icons::view(Symbol::Plus, 13.0, Color::WHITE),
                        text(tr("library.add")).size(12),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .padding([5, 10])
                .style(pill_button_style(p, true))
                .on_press(Message::AddCollectionPhotos),
            );
        }

        let grid_section: Element<'_, Message> = if self.library_tab == LibraryTab::Hidden {
            self.view_hidden_list(p)
        } else if visible_indices.is_empty() {
            card_box(
                p,
                10.0,
                18,
                column![
                    text(match self.library_tab {
                        LibraryTab::Themes => tr("library.empty_themes"),
                        LibraryTab::Favorites => tr("library.empty_favorites"),
                        LibraryTab::Collections => tr("library.empty_collections"),
                        LibraryTab::Hidden => tr("library.empty_hidden"),
                    })
                    .size(14)
                    .color(p.text),
                    text(match self.library_tab {
                        LibraryTab::Themes => tr("library.empty_themes_hint"),
                        LibraryTab::Favorites => tr("library.empty_favorites_hint"),
                        LibraryTab::Collections => tr("library.empty_collections_hint"),
                        LibraryTab::Hidden => tr("library.empty_hidden_hint"),
                    })
                    .size(11)
                    .color(p.muted),
                ]
                .spacing(4)
                .align_x(Alignment::Center)
                .into(),
            )
        } else {
            scrollable(
                container(self.build_photo_grid(p, &visible_indices, 102.0)).padding(Padding {
                    right: 2.0,
                    ..Padding::ZERO
                }),
            )
            .width(Length::Fill)
            .direction(scrollable::Direction::Vertical(slim_scrollbar()))
            .style(slim_scrollbar_style(p))
            .height(Length::Fill)
            .into()
        };

        let mut col = column![header, tab_bar, grid_section]
            .spacing(10)
            .height(Length::Fill);

        if let Some(selected) = self
            .manifest
            .items
            .get(self.selected_idx)
            .filter(|_| self.library_tab != LibraryTab::Hidden)
        {
            let sel_id = selected.entry.id.clone();
            let is_fav = self.manifest.is_favorite(&sel_id);
            let is_local = selected.entry.source == PhotoSourceId::Local;
            let mut selected_info = column![
                text(&selected.entry.title).size(13).color(p.text),
                text(format!(
                    "{} · {}",
                    long_date(&selected.entry.date),
                    selected.entry.credit
                ))
                .size(11)
                .color(p.muted),
            ]
            .spacing(2)
            .width(Length::Fill);
            if let Some(url) = selected.entry.learn_more_url() {
                selected_info = selected_info.push(learn_more_button(p, url));
            }
            let mut action_row = row![
                selected_info,
                button(icons::view(
                    if is_fav {
                        Symbol::HeartFilled
                    } else {
                        Symbol::HeartOutline
                    },
                    16.0,
                    if is_fav { p.heart } else { p.text },
                ))
                .padding([7, 9])
                .style(pill_button_style(p, false))
                .on_press_maybe(
                    (selected.entry.source != PhotoSourceId::Folder)
                        .then(|| Message::ToggleFavorite(sel_id.clone())),
                ),
                button(text(tr("library.hide")).size(12))
                    .padding([7, 10])
                    .style(pill_button_style(p, false))
                    .on_press_maybe(
                        (selected.entry.source != PhotoSourceId::Folder)
                            .then(|| Message::HidePhoto(sel_id.clone())),
                    ),
            ]
            .spacing(6)
            .align_y(Alignment::Center);

            if is_local {
                action_row = action_row.push(
                    button(icons::view(Symbol::Trash, 15.0, p.muted))
                        .padding([7, 9])
                        .style(pill_button_style(p, false))
                        .on_press(Message::RemoveCollectionPhoto(sel_id)),
                );
            }

            col = col.push(card_box(p, 10.0, 10, action_row.into()));
        }

        col.into()
    }

    /// Photos the user hid, each with an Unhide button.
    fn view_hidden_list(&self, p: WallyPalette) -> Element<'_, Message> {
        if self.manifest.hidden.is_empty() {
            return card_box(
                p,
                10.0,
                18,
                column![
                    text(tr("library.empty_hidden")).size(14).color(p.text),
                    text(tr("library.empty_hidden_hint"))
                        .size(11)
                        .color(p.muted),
                ]
                .spacing(4)
                .align_x(Alignment::Center)
                .into(),
            );
        }
        let mut list = column![text(tr("library.hidden_hint")).size(11).color(p.muted)].spacing(8);
        for item in &self.manifest.hidden {
            let thumb: Element<'_, Message> = match self.cached_thumb_handle(item) {
                Some(handle) => iced_image(handle)
                    .width(Length::Fixed(72.0))
                    .height(Length::Fixed(40.0))
                    .content_fit(ContentFit::Cover)
                    .border_radius(4.0)
                    .into(),
                None => container(row![])
                    .width(Length::Fixed(72.0))
                    .height(Length::Fixed(40.0))
                    .into(),
            };
            list = list.push(card_box(
                p,
                8.0,
                8,
                row![
                    thumb,
                    column![
                        text(&item.entry.title).size(12).color(p.text),
                        text(long_date(&item.entry.date)).size(10).color(p.muted),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    button(text(tr("library.unhide")).size(12))
                        .padding([6, 10])
                        .style(pill_button_style(p, false))
                        .on_press(Message::UnhidePhoto(item.entry.id.clone())),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
            ));
        }
        scrollable(container(list).padding(Padding {
            right: 2.0,
            ..Padding::ZERO
        }))
        .width(Length::Fill)
        .direction(scrollable::Direction::Vertical(slim_scrollbar()))
        .height(Length::Fill)
        .into()
    }

    fn build_photo_grid(
        &self,
        p: WallyPalette,
        indices: &[usize],
        tile_width: f32,
    ) -> Element<'_, Message> {
        let tile_height = (tile_width * 0.5625).round();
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
                            .width(Length::Fixed(tile_width))
                            .height(Length::Fixed(tile_height))
                            .content_fit(ContentFit::Cover)
                            .border_radius(6.0)
                            .into()
                    } else {
                        container(text(long_date(&item.entry.date)).size(10).color(p.muted))
                            .width(Length::Fixed(tile_width))
                            .height(Length::Fixed(tile_height))
                            .align_x(Alignment::Center)
                            .align_y(Alignment::Center)
                            .into()
                    };

                let card = button(thumb_el)
                    .padding(2)
                    .style(photo_tile_style(p, is_selected, is_active))
                    .on_press(Message::SelectAndApply(idx));

                row_cards = row_cards.push(card);
            }
            grid = grid.push(row_cards);
        }
        grid.into()
    }

    fn view_settings(&self, p: WallyPalette) -> Element<'_, Message> {
        let retentions: Vec<usize> = Settings::RETENTION_PRESETS.to_vec();
        let schedule_badge = if self.task_installed {
            match self.settings.rotation_interval {
                RotationInterval::Daily => trf("settings.badge_daily", &[&tr(SCHEDULER_NAME)]),
                other => trf(
                    "settings.badge_rotating",
                    &[&tr(SCHEDULER_NAME), &other.localized()],
                ),
            }
        } else {
            trf("settings.badge_off", &[&tr(SCHEDULER_NAME)])
        };

        let primary = match self.settings.source {
            PhotoSourceId::Local => PhotoSourceId::Bing,
            other => other,
        };
        // `None` rather than an empty column: an empty child still gets the column's spacing,
        // which left a double gap between cards.
        let rotation_options: Option<Element<'_, Message>> =
            if self.settings.rotation_interval == RotationInterval::Daily {
                None
            } else {
                Some(
                    column![
                        setting_toggle_card(
                            p,
                            tr("settings.rotate_fav"),
                            tr("settings.rotate_fav_hint"),
                            self.settings.rotate_favorites_only,
                            Message::ToggleRotateFavorites,
                        ),
                        setting_toggle_card(
                            p,
                            tr("settings.shuffle"),
                            tr("settings.shuffle_hint"),
                            self.settings.shuffle_rotation,
                            Message::ToggleShuffleRotation,
                        ),
                    ]
                    .spacing(8)
                    .into(),
                )
            };
        let fill_hint = match primary {
            PhotoSourceId::WikimediaPotd => tr("settings.fill_hint_wikimedia"),
            PhotoSourceId::NasaApod => tr("settings.fill_hint_nasa"),
            _ => tr("settings.fill_hint_bing"),
        };
        let folders_card =
            (self.settings.source == PhotoSourceId::Folder).then(|| self.view_photo_folders(p));
        let uses_nasa =
            primary == PhotoSourceId::NasaApod || self.settings.fill_library_from_all_sources;
        let nasa_key: Option<Element<'_, Message>> = if uses_nasa {
            Some(card_box(
                p,
                10.0,
                10,
                column![
                    text(tr("settings.nasa_key")).size(13).color(p.text),
                    text(tr("settings.nasa_key_hint")).size(11).color(p.muted),
                    text_input("DEMO_KEY", &self.settings.nasa_api_key)
                        .on_input(Message::NasaKeyChanged)
                        .size(12)
                        .padding([6, 10])
                        .style(fluent_text_input_style(p)),
                ]
                .spacing(4)
                .into(),
            ))
        } else {
            None
        };

        let list = column![
            text(tr("nav.settings")).size(19).color(p.text),
            text(tr("settings.photos")).size(13).color(p.muted),
            with_optional(
                setting_picker_card(
                    p,
                    tr("settings.source"),
                    tr("settings.source_hint"),
                    fluent_picker(
                        p,
                        shown(&PhotoSourceId::WALLPAPER),
                        Some(Shown(primary)),
                        |choice| Message::SourceSelected(choice.0)
                    ),
                ),
                folders_card,
            ),
            setting_picker_card(
                p,
                tr("settings.market"),
                tr("settings.market_hint"),
                fluent_picker(
                    p,
                    shown(&BingMarket::all()),
                    Some(Shown(BingMarket::from_code(&self.settings.region))),
                    |choice| Message::MarketSelected(choice.0)
                ),
            ),
            with_optional(
                setting_toggle_card(
                    p,
                    tr("settings.fill"),
                    fill_hint,
                    self.settings.fill_library_from_all_sources,
                    Message::ToggleFillAllSources,
                ),
                nasa_key,
            ),
            text(tr("settings.appearance")).size(13).color(p.muted),
            setting_picker_card(
                p,
                tr("settings.theme"),
                tr(THEME_HINT),
                fluent_picker(
                    p,
                    shown(&ThemePreference::ALL),
                    Some(Shown(self.settings.theme_mode)),
                    |choice| Message::ThemeSelected(choice.0)
                ),
            ),
            setting_picker_card(
                p,
                tr("settings.language"),
                tr("settings.language_hint"),
                fluent_picker(
                    p,
                    shown(&Language::ALL),
                    Some(Shown(Language::from_code(&self.settings.language))),
                    |choice| Message::LanguageSelected(choice.0)
                ),
            ),
            text(tr("settings.general")).size(13).color(p.muted),
            setting_toggle_card(
                p,
                tr("settings.daily"),
                tr("settings.daily_hint"),
                self.settings.start_at_logon,
                Message::ToggleStartAtLogon,
            ),
            setting_toggle_card(
                p,
                tr("settings.pause"),
                tr("settings.pause_hint"),
                self.settings.pause_changes,
                Message::TogglePause,
            ),
            with_optional(
                setting_picker_card(
                    p,
                    tr("settings.rotate"),
                    tr("settings.rotate_hint"),
                    fluent_picker(
                        p,
                        shown(&RotationInterval::ALL),
                        Some(Shown(self.settings.rotation_interval)),
                        |choice| Message::RotationSelected(choice.0)
                    ),
                ),
                rotation_options,
            ),
            setting_toggle_card(
                p,
                tr(LOCK_SCREEN_LABEL),
                tr("settings.lock_hint"),
                self.settings.set_lock_screen,
                Message::ToggleLockScreen,
            ),
            setting_toggle_card(
                p,
                tr("settings.tray"),
                tr("settings.tray_hint"),
                self.settings.background_tray_mode,
                Message::ToggleBackgroundTray,
            ),
            setting_toggle_card(
                p,
                tr("settings.version_check"),
                tr("settings.version_check_hint"),
                self.settings.check_for_new_versions,
                Message::ToggleVersionCheck,
            ),
            text(tr("settings.display")).size(13).color(p.muted),
            setting_picker_card(
                p,
                tr("settings.fit"),
                tr("settings.fit_hint"),
                fluent_picker(
                    p,
                    shown(&FitMode::ALL),
                    Some(Shown(self.settings.fit_mode)),
                    |choice| Message::FitModeSelected(choice.0)
                ),
            ),
            setting_picker_card(
                p,
                tr("settings.keep"),
                tr("settings.keep_hint"),
                fluent_picker(
                    p,
                    retentions,
                    Some(self.settings.retention_days),
                    Message::RetentionSelected
                ),
            ),
            text(schedule_badge).size(11).color(p.muted),
        ]
        .spacing(8)
        .padding(Padding {
            right: 2.0,
            ..Padding::ZERO
        })
        .width(Length::Fill);
        // Windows closes an open dropdown when you scroll. iced has no call for that, so a scroll
        // while one is open flips an extra wrapper around the list. That gives its widgets fresh
        // state and closes the dropdown, instead of leaving its list floating over the header.
        // (A `container` would not do: it shares its content's state.)
        let list: Element<'_, Message> = if self.settings_scroll_flip {
            column![list].into()
        } else {
            list.into()
        };

        scrollable(list)
            .direction(scrollable::Direction::Vertical(slim_scrollbar()))
            .style(slim_scrollbar_style(p))
            .on_scroll(|_| Message::SettingsScrolled)
            .height(Length::Fill)
            .into()
    }

    fn view_feedback(&self, p: WallyPalette) -> Element<'_, Message> {
        let cat_row = FeedbackCategory::ALL
            .into_iter()
            .fold(row![].spacing(6), |r, cat| {
                r.push(
                    button(text(cat.shown()).size(12))
                        .padding([5, 10])
                        .style(pill_button_style(p, self.feedback_category == cat))
                        .on_press(Message::FeedbackCategorySelected(cat)),
                )
            });

        column![
            text(tr("nav.feedback")).size(19).color(p.text),
            card_box(
                p,
                10.0,
                12,
                column![
                    text(tr("feedback.privacy")).size(13).color(p.text),
                    text(tr("feedback.privacy_body")).size(11).color(p.muted),
                ]
                .spacing(4)
                .into(),
            ),
            text(tr("feedback.category")).size(12).color(p.muted),
            cat_row,
            text(tr("feedback.note")).size(12).color(p.muted),
            text_input(tr("feedback.note_placeholder"), &self.feedback_note,)
                .on_input(Message::FeedbackNoteChanged)
                .padding([8, 10])
                .style(fluent_text_input_style(p))
                .size(13),
            row![
                button(text(tr("feedback.submit")).size(12))
                    .padding([7, 14])
                    .style(pill_button_style(p, true))
                    .on_press(Message::SubmitFeedbackGitHub),
                button(text(tr("feedback.copy")).size(12))
                    .padding([7, 12])
                    .style(pill_button_style(p, false))
                    .on_press(Message::CopyDiagnostics),
            ]
            .spacing(8),
        ]
        .spacing(10)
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
                    text(tr("about.title")).size(18).color(p.text),
                    text(trf("about.version", &[&env!("CARGO_PKG_VERSION")]))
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
                    text(tr("about.card1_title")).size(13).color(p.text),
                    text(tr("about.card1_body")).size(11).color(p.muted),
                ]
                .spacing(4)
                .into(),
            ),
            card_box(
                p,
                10.0,
                12,
                column![
                    text(tr("about.card2_title")).size(13).color(p.text),
                    text(tr("about.card2_body")).size(11).color(p.muted),
                ]
                .spacing(4)
                .into(),
            ),
            card_box(
                p,
                10.0,
                12,
                column![
                    text(tr("about.card3_title")).size(13).color(p.text),
                    text(tr("about.card3_body")).size(11).color(p.muted),
                ]
                .spacing(4)
                .into(),
            ),
            row![
                button(text(tr("about.repo")).size(12))
                    .padding([6, 12])
                    .style(pill_button_style(p, false))
                    .on_press(Message::OpenUrl(String::from(GITHUB_REPO_URL))),
            ],
            text(tr("about.license")).size(11).color(p.muted),
            // Shown only for the machine-made translations, inviting corrections.
            text(if i18n::current() == Language::En {
                ""
            } else {
                tr("about.translations")
            })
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

    /// Counts the photos in the chosen folders, for the Settings card.
    fn count_folder_photos(&mut self) {
        self.folder_photo_count = (!self.settings.photo_folders.is_empty())
            .then(|| crate::folders::scan(&self.settings.photo_folders).len());
    }

    /// Sets the next photo from the chosen folders now, so a change shows straight away.
    fn show_next_folder_photo(&mut self) {
        let Some(storage) = &self.storage else {
            return;
        };
        match updater::apply_next_folder_photo(storage, &mut self.manifest, &self.settings) {
            Ok(Some(msg)) => {
                self.selected_idx = active_index(&self.manifest);
                self.warm_visible_handles();
                self.status = msg;
            }
            Ok(None) => {}
            Err(err) => self.status = trf("status.folder_failed", &[&err]),
        }
    }

    /// The list of photo folders, with Add and Remove buttons.
    fn view_photo_folders(&self, p: WallyPalette) -> Element<'_, Message> {
        let mut list = column![
            row![
                column![
                    text(tr("settings.folders")).size(13).color(p.text),
                    text(match self.folder_photo_count {
                        Some(count) => trf("settings.folders_count", &[&count]),
                        None => tr("settings.folders_hint").to_owned(),
                    })
                    .size(11)
                    .color(p.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                button(
                    row![
                        icons::view(Symbol::Plus, 13.0, Color::WHITE),
                        text(tr("settings.folders_add")).size(12),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .padding([5, 10])
                .style(pill_button_style(p, true))
                .on_press(Message::AddPhotoFolder),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        ]
        .spacing(6);
        for (idx, folder) in self.settings.photo_folders.iter().enumerate() {
            list = list.push(
                row![
                    text(folder.as_str())
                        .size(11)
                        .color(p.text)
                        .width(Length::Fill),
                    button(icons::view(Symbol::Trash, 13.0, p.muted))
                        .padding([4, 7])
                        .style(pill_button_style(p, false))
                        .on_press(Message::RemovePhotoFolder(idx)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        card_box(p, 10.0, 10, list.into())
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

fn slim_scrollbar() -> scrollable::Scrollbar {
    scrollable::Scrollbar::new()
        .width(4.0)
        .scroller_width(4.0)
        .spacing(6.0)
        .margin(1.0)
}

fn tab_button<'a>(
    p: WallyPalette,
    label: &'a str,
    active: bool,
    msg: Message,
) -> Element<'a, Message> {
    let underline =
        container(row![].width(Length::Fixed(24.0)).height(Length::Fixed(2.5))).style(move |_| {
            container::Style {
                background: if active {
                    Some(Background::Color(p.active_ring))
                } else {
                    None
                },
                border: Border {
                    radius: 2.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        });
    button(
        column![
            text(label)
                .size(13)
                .color(if active { p.text } else { p.muted }),
            underline,
        ]
        .spacing(3)
        .align_x(Alignment::Center),
    )
    .padding([4, 2])
    .style(link_button_style(p))
    .on_press(msg)
    .into()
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
            toggler(value)
                .size(20)
                .on_toggle(on_toggle)
                .style(fluent_toggle_style(p)),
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

/// Every dropdown on the Settings screen has this width, so they line up in one column.
const PICKER_WIDTH: f32 = 150.0;

/// `first`, with `extra` under it when there is one. Unlike an empty placeholder, a missing
/// `extra` adds no spacing.
fn with_optional<'a>(
    first: Element<'a, Message>,
    extra: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    match extra {
        Some(extra) => column![first, extra].spacing(8).into(),
        None => first,
    }
}

/// A dropdown in the Windows 11 (Fluent) style: a light control with a thin outline, a small
/// chevron, and a rounded outlined list. The chevron is drawn as a vector on
/// top of the list so it looks the same on every system font.
fn fluent_picker<'a, T, L, V>(
    p: WallyPalette,
    options: L,
    selected: Option<V>,
    on_select: impl Fn(T) -> Message + 'a,
) -> Element<'a, Message>
where
    T: ToString + PartialEq + Clone + 'a,
    L: Borrow<[T]> + 'a,
    V: Borrow<T> + 'a,
{
    let list = pick_list(options, selected, on_select)
        .text_size(12)
        .padding(Padding {
            top: 7.0,
            bottom: 7.0,
            left: 11.0,
            right: 30.0,
        })
        .width(Length::Fill)
        .handle(pick_list::Handle::None)
        .on_open(Message::PickerOpened)
        .on_close(Message::PickerClosed)
        .style(fluent_picker_style(p))
        .menu_style(fluent_menu_style(p));
    // The chevron layer reports no mouse interaction, so clicks fall through to the list.
    let chevron = container(icons::view(Symbol::ChevronDown, 12.0, p.muted))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::End)
        .align_y(Alignment::Center)
        .padding(Padding {
            right: 11.0,
            ..Padding::ZERO
        });
    stack![list, chevron]
        .width(Length::Fixed(PICKER_WIDTH))
        .into()
}

fn fluent_picker_style(p: WallyPalette) -> impl Fn(&Theme, pick_list::Status) -> pick_list::Style {
    move |_theme, status| {
        let (background, border_color) = match status {
            pick_list::Status::Active => (p.control, p.control_border),
            pick_list::Status::Hovered => (p.control_hover, p.control_border),
            pick_list::Status::Opened { .. } => (p.control_pressed, p.accent),
        };
        pick_list::Style {
            text_color: p.text,
            placeholder_color: p.muted,
            handle_color: p.muted,
            background: Background::Color(background),
            border: Border {
                radius: 5.0.into(),
                width: 1.0,
                color: border_color,
            },
        }
    }
}

fn fluent_menu_style(p: WallyPalette) -> impl Fn(&Theme) -> menu::Style {
    move |_theme| menu::Style {
        background: Background::Color(p.menu),
        border: Border {
            radius: 7.0.into(),
            width: 1.0,
            color: p.control_border,
        },
        text_color: p.text,
        // Windows highlights the row under the pointer with a quiet tint, not a solid accent bar.
        selected_text_color: p.text,
        selected_background: Background::Color(p.menu_hover),
        // No drop shadow: tiny-skia redraws a blurred shadow in patches, which left dim bands
        // across long lists. A clear outline reads as a floating list just as well.
        shadow: Shadow::default(),
    }
}

/// Windows 11 toggle: off is an outlined track with a dark knob; on is an accent track with a
/// white knob.
fn fluent_toggle_style(p: WallyPalette) -> impl Fn(&Theme, toggler::Status) -> toggler::Style {
    move |_theme, status| {
        let (on, hovered, disabled) = match status {
            toggler::Status::Active { is_toggled } => (is_toggled, false, false),
            toggler::Status::Hovered { is_toggled } => (is_toggled, true, false),
            toggler::Status::Disabled { is_toggled } => (is_toggled, false, true),
        };
        let accent = if hovered {
            darken(p.accent, 0.92)
        } else {
            p.accent
        };
        let (background, border_width, border_color, knob) = if on {
            (accent, 0.0, Color::TRANSPARENT, Color::WHITE)
        } else {
            let track = if hovered { p.control_hover } else { p.control };
            (track, 1.0, p.toggle_off, p.toggle_off)
        };
        let fade = |c: Color| {
            if disabled {
                Color { a: c.a * 0.45, ..c }
            } else {
                c
            }
        };
        toggler::Style {
            background: Background::Color(fade(background)),
            background_border_width: border_width,
            background_border_color: fade(border_color),
            foreground: Background::Color(fade(knob)),
            foreground_border_width: 0.0,
            foreground_border_color: Color::TRANSPARENT,
            text_color: None,
            border_radius: None,
            padding_ratio: 0.25,
        }
    }
}

/// Windows 11 text box: light fill, thin outline, accent outline while typing.
fn fluent_text_input_style(
    p: WallyPalette,
) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_theme, status| {
        let (background, border_color) = match status {
            text_input::Status::Active | text_input::Status::Disabled => {
                (p.control, p.control_border)
            }
            text_input::Status::Hovered => (p.control_hover, p.control_border),
            text_input::Status::Focused { .. } => (p.card, p.accent),
        };
        text_input::Style {
            background: Background::Color(background),
            border: Border {
                radius: 5.0.into(),
                width: 1.0,
                color: border_color,
            },
            icon: p.muted,
            placeholder: p.muted,
            value: p.text,
            selection: Color {
                a: 0.30,
                ..p.accent
            },
        }
    }
}

/// A neutral grey scrollbar thumb instead of the theme's blue-grey one.
fn slim_scrollbar_style(
    p: WallyPalette,
) -> impl Fn(&Theme, scrollable::Status) -> scrollable::Style {
    move |theme, status| {
        let mut style = scrollable::default(theme, status);
        let dragging = matches!(status, scrollable::Status::Dragged { .. });
        for rail in [&mut style.vertical_rail, &mut style.horizontal_rail] {
            rail.background = None;
            rail.border = Border::default();
            rail.scroller.background =
                Background::Color(if dragging { p.muted } else { p.scroller });
            rail.scroller.border = Border {
                radius: 2.0.into(),
                ..Border::default()
            };
        }
        style
    }
}

fn darken(c: Color, factor: f32) -> Color {
    Color {
        r: (c.r * factor).max(0.0),
        g: (c.g * factor).max(0.0),
        b: (c.b * factor).max(0.0),
        a: c.a,
    }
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

/// The "About this photo" lines on Home: the photo's story, cut to fit, and a
/// "Learn more" link. `None` when the photo has neither.
fn about_line<'a>(p: WallyPalette, entry: &wally_core::PhotoEntry) -> Option<Element<'a, Message>> {
    let summary = entry.about_summary(ABOUT_SUMMARY_CHARS);
    let url = entry.learn_more_url();
    if summary.is_none() && url.is_none() {
        return None;
    }
    let mut lines = column![].spacing(2);
    if let Some(summary) = summary {
        lines = lines.push(text(summary).size(12).color(p.text));
    }
    if let Some(url) = url {
        lines = lines.push(learn_more_button(p, url));
    }
    Some(lines.into())
}

/// A small text link that opens `url` in the browser.
fn learn_more_button<'a>(p: WallyPalette, url: &str) -> Element<'a, Message> {
    button(text(tr("home.learn_more")).size(11).color(p.accent))
        .padding(0)
        .style(link_button_style(p))
        .on_press(Message::OpenUrl(url.to_owned()))
        .into()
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

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(*byte));
            }
            b' ' => out.push_str("%20"),
            other => {
                let _ = write!(out, "%{other:02X}");
            }
        }
    }
    out
}

/// Centered bottom attribution footer shown across every view.
fn made_in_india_badge<'a>(p: WallyPalette) -> Element<'a, Message> {
    container(
        row![
            text(tr("footer.made_with")).size(11).color(p.muted),
            icons::view(Symbol::HeartFilled, 11.0, p.heart),
            text(tr("footer.in_india")).size(11).color(p.muted),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .align_x(Alignment::Center)
    .into()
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

/// Emits a lightweight check tick every 60 seconds for intra-day auto-rotation while the UI or tray is open.
fn rotation_tick_stream() -> impl iced::futures::Stream<Item = ()> {
    use iced::futures::{StreamExt, channel::mpsc};

    iced::stream::channel(4, |mut sender: mpsc::Sender<()>| async move {
        let (tx, mut rx) = mpsc::unbounded();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(60));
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

/// Position of the photo that is the desktop wallpaper, so the home card shows it (with every
/// market in the library, the newest photo is often another country's). Falls back to the
/// newest photo.
fn active_index(manifest: &CacheManifest) -> usize {
    manifest
        .active_id
        .as_deref()
        .and_then(|active| {
            manifest
                .items
                .iter()
                .position(|item| item.entry.id == active)
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn home_card_opens_on_the_current_wallpaper() {
        let photo = |id: &str| CachedPhoto {
            entry: wally_core::PhotoEntry {
                id: id.to_owned(),
                date: String::from("2026-12-12"),
                source: PhotoSourceId::Bing,
                title: String::new(),
                location: None,
                credit: String::new(),
                image_url: format!("https://www.bing.com/th?id=OHR.{id}.jpg"),
                license: wally_core::PhotoLicense {
                    label: String::from("test"),
                    source_url: None,
                },
                markets: Vec::new(),
                description: None,
            },
            full_path: format!("{id}.jpg"),
            preview_path: None,
            thumb_path: None,
        };
        let mut manifest = CacheManifest {
            items: vec![photo("ja"), photo("us"), photo("de")],
            ..CacheManifest::default()
        };
        assert_eq!(active_index(&manifest), 0);
        manifest.active_id = Some(String::from("us"));
        assert_eq!(active_index(&manifest), 1);
        manifest.active_id = Some(String::from("gone"));
        assert_eq!(active_index(&manifest), 0);
    }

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
