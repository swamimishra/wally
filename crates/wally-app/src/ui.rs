//! Offline-first `iced` 0.14 desktop UI for browsing cached wallpapers and settings.

use std::path::PathBuf;

use iced::{
    Alignment, Element, Length, Task,
    widget::{
        button, checkbox, column, container, image as iced_image, pick_list, row, scrollable, text,
    },
};
use wally_core::{CacheManifest, FitMode, PinState, Settings};

use crate::{storage::AppStorage, updater};

/// Launches the Wally desktop window.
///
/// # Errors
/// Returns an [`iced::Error`] if window initialization fails.
pub fn run() -> iced::Result {
    iced::application(WallyApp::new, WallyApp::update, WallyApp::view)
        .title(WallyApp::title)
        .window(iced::window::Settings {
            size: (920.0, 640.0).into(),
            min_size: Some((700.0, 480.0).into()),
            ..Default::default()
        })
        .run()
}

struct WallyApp {
    storage: Option<AppStorage>,
    settings: Settings,
    manifest: CacheManifest,
    selected_idx: usize,
    status: String,
    updating: bool,
}

#[derive(Debug, Clone)]
enum Message {
    SelectDay(usize),
    PrevDay,
    NextDay,
    TogglePin,
    ApplySelected,
    TriggerUpdate,
    UpdateFinished(Result<Option<String>, String>),
    FitModeSelected(FitMode),
    ToggleBackgroundTray(bool),
}

impl WallyApp {
    fn new() -> (Self, Task<Message>) {
        let storage = AppStorage::open_default().ok();
        let settings = storage
            .as_ref()
            .and_then(|s| s.load_settings().ok())
            .unwrap_or_default();
        let manifest = storage
            .as_ref()
            .and_then(|s| s.load_manifest().ok())
            .unwrap_or_default();

        let status = if manifest.items.is_empty() {
            String::from("No cached photos yet — click Update Now to fetch today's Bing photo.")
        } else {
            format!("Loaded {} cached day(s) offline.", manifest.items.len())
        };

        (
            Self {
                storage,
                settings,
                manifest,
                selected_idx: 0,
                status,
                updating: false,
            },
            Task::none(),
        )
    }

    fn title(&self) -> String {
        if self.settings.background_tray_mode {
            String::from("Wally — Daily Wallpaper (Tray Mode Enabled)")
        } else {
            String::from("Wally — Daily Wallpaper (0 MB Idle Mode)")
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SelectDay(idx) => {
                if idx < self.manifest.items.len() {
                    self.selected_idx = idx;
                }
            }
            Message::PrevDay => {
                if self.selected_idx + 1 < self.manifest.items.len() {
                    self.selected_idx += 1;
                }
            }
            Message::NextDay => {
                self.selected_idx = self.selected_idx.saturating_sub(1);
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
                    match updater::apply_cached_photo(storage, &mut self.manifest, &id) {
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
                        async { updater::run_update(false).map_err(|err| err.to_string()) },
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
                        }
                        self.status = msg.unwrap_or_else(|| String::from("Updated."));
                    }
                    Err(err) => {
                        self.status = format!("Update failed: {err}");
                    }
                }
            }
            Message::FitModeSelected(fit) => {
                self.settings.fit_mode = fit;
                self.persist_settings();
                self.status = format!("Fit mode set to {}.", fit.label());
            }
            Message::ToggleBackgroundTray(enabled) => {
                self.settings.background_tray_mode = enabled;
                self.persist_settings();
                self.status = if enabled {
                    String::from(
                        "Tray mode preference saved (tray icon integration scheduled for v0.3).",
                    )
                } else {
                    String::from("0 MB idle mode active: closing window exits completely.")
                };
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let header = row![
            text("Wally").size(26),
            text(format!("Source: {}", self.settings.source.display_name())).size(14),
            button(if self.updating {
                "Updating..."
            } else {
                "Update Now"
            })
            .on_press_maybe((!self.updating).then_some(Message::TriggerUpdate)),
        ]
        .spacing(16)
        .align_y(Alignment::Center);

        let preview_section: Element<'_, Message> =
            if let Some(item) = self.manifest.items.get(self.selected_idx) {
                let preview_path = self.resolve_preview_path(item);
                let is_pinned = self.manifest.pin_state == PinState::Pinned
                    && self.manifest.pinned_id.as_deref() == Some(item.entry.id.as_str());

                let img_view: Element<'_, Message> = match preview_path {
                    Some(path) if path.exists() => iced_image(path)
                        .width(Length::Fill)
                        .height(Length::Fixed(320.0))
                        .into(),
                    _ => container(text("Preview image not cached on disk."))
                        .width(Length::Fill)
                        .height(Length::Fixed(320.0))
                        .align_x(Alignment::Center)
                        .align_y(Alignment::Center)
                        .into(),
                };

                column![
                    img_view,
                    text(&item.entry.title).size(20),
                    text(format!("{} · {}", item.entry.date, item.entry.credit)).size(14),
                    row![
                        button("Previous").on_press(Message::PrevDay),
                        button("Next").on_press(Message::NextDay),
                        button("Apply to Desktop").on_press(Message::ApplySelected),
                        button(if is_pinned {
                            "Unpin"
                        } else {
                            "Keep This One (Pin)"
                        })
                        .on_press(Message::TogglePin),
                    ]
                    .spacing(10),
                ]
                .spacing(10)
                .into()
            } else {
                container(text(
                    "Your local wallpaper strip will appear here after the first update.",
                ))
                .width(Length::Fill)
                .height(Length::Fixed(320.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .into()
            };

        let strip_buttons =
            self.manifest
                .items
                .iter()
                .enumerate()
                .fold(row![].spacing(8), |r, (idx, item)| {
                    let label = if idx == self.selected_idx {
                        format!("[{}]", item.entry.date)
                    } else {
                        item.entry.date.clone()
                    };
                    r.push(button(text(label).size(12)).on_press(Message::SelectDay(idx)))
                });

        let settings_row = row![
            text("Fit:"),
            pick_list(
                FitMode::ALL.as_slice(),
                Some(self.settings.fit_mode),
                Message::FitModeSelected
            ),
            checkbox(self.settings.background_tray_mode)
                .label("Keep running in system tray on close (opt-in)")
                .on_toggle(Message::ToggleBackgroundTray),
        ]
        .spacing(16)
        .align_y(Alignment::Center);

        container(
            column![
                header,
                preview_section,
                scrollable(strip_buttons).direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::default(),
                )),
                settings_row,
                text(&self.status).size(13),
            ]
            .spacing(14)
            .padding(20),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn resolve_preview_path(&self, item: &wally_core::CachedPhoto) -> Option<PathBuf> {
        let storage = self.storage.as_ref()?;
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

    fn persist_manifest(&self) {
        if let Some(storage) = &self.storage {
            let _ = storage.save_manifest(&self.manifest);
        }
    }
}
