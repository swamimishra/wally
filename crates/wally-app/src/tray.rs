//! Optional system tray icon lifecycle and event forwarding (`tray-icon`).

use std::sync::{Arc, Mutex, OnceLock};

use iced::futures::{Stream, channel::mpsc};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem},
};

use crate::{i18n::tr, icon};

/// Actions emitted when the user interacts with the system tray icon or menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    /// Restore and focus the main Wally window.
    OpenWindow,
    /// Trigger an immediate background photo refresh.
    UpdateNow,
    /// Apply the next cached wallpaper in the strip.
    NextWallpaper,
    /// Open the web page about the photo on the desktop now.
    AboutPhoto,
    /// Pause or resume wallpaper changes (the menu shows a check mark while paused).
    TogglePause,
    /// Terminate the application cleanly.
    Quit,
}

#[derive(Debug, Clone)]
struct TrayMenuIds {
    open: MenuId,
    update: MenuId,
    next: MenuId,
    about: MenuId,
    pause: MenuId,
    quit: MenuId,
}

static TRAY_SENDER: OnceLock<Mutex<Option<mpsc::UnboundedSender<TrayAction>>>> = OnceLock::new();
static ACTIVE_MENU_IDS: OnceLock<Mutex<Option<TrayMenuIds>>> = OnceLock::new();
static HANDLERS_INSTALLED: OnceLock<()> = OnceLock::new();

/// Owns the optional Windows/desktop [`TrayIcon`] while tray mode is enabled.
pub struct TrayController {
    tray_icon: Option<TrayIcon>,
    pause_item: Option<CheckMenuItem>,
    paused: bool,
}

impl TrayController {
    /// Creates an inactive tray controller (`0 MB` idle mode default).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            tray_icon: None,
            pause_item: None,
            paused: false,
        }
    }

    /// Shows whether wallpaper changes are paused, with a check mark on the menu item.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if let Some(item) = &self.pause_item {
            item.set_checked(paused);
        }
    }

    /// Ensures the OS tray icon matches `enabled`.
    ///
    /// Dropping `tray_icon` removes it immediately from the Windows notification area.
    pub fn set_enabled(&mut self, enabled: bool) -> Result<(), String> {
        if !enabled {
            self.tray_icon = None;
            self.pause_item = None;
            return Ok(());
        }
        if self.tray_icon.is_some() {
            return Ok(());
        }

        ensure_event_handlers_installed();

        let open_item = MenuItem::new(tr("tray.open"), true, None);
        let update_item = MenuItem::new(tr("tray.update"), true, None);
        let next_item = MenuItem::new(tr("tray.next"), true, None);
        let about_item = MenuItem::new(tr("tray.about"), true, None);
        let pause_item = CheckMenuItem::new(tr("tray.pause"), true, self.paused, None);
        let quit_item = MenuItem::new(tr("tray.quit"), true, None);

        let ids = TrayMenuIds {
            open: open_item.id().clone(),
            update: update_item.id().clone(),
            next: next_item.id().clone(),
            about: about_item.id().clone(),
            pause: pause_item.id().clone(),
            quit: quit_item.id().clone(),
        };
        if let Ok(mut guard) = ACTIVE_MENU_IDS.get_or_init(|| Mutex::new(None)).lock() {
            *guard = Some(ids);
        }

        let menu = Menu::new();
        menu.append_items(&[
            &open_item,
            &update_item,
            &next_item,
            &about_item,
            &PredefinedMenuItem::separator(),
            &pause_item,
            &PredefinedMenuItem::separator(),
            &quit_item,
        ])
        .map_err(|err| format!("failed to build tray menu: {err}"))?;

        let icon = build_tray_icon()?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(tr("tray.tooltip"))
            .with_icon(icon)
            .build()
            .map_err(|err| format!("failed to create tray icon: {err}"))?;

        self.tray_icon = Some(tray);
        self.pause_item = Some(pause_item);
        Ok(())
    }

    /// Immediately removes the tray icon from the taskbar before process exit.
    pub fn shutdown(&mut self) {
        self.tray_icon = None;
        self.pause_item = None;
    }
}

/// Returns an `iced` stream yielding [`TrayAction`] events whenever the tray is clicked.
pub fn tray_subscription_stream() -> impl Stream<Item = TrayAction> {
    iced::stream::channel(32, |mut sender: mpsc::Sender<TrayAction>| async move {
        let (tx, mut rx) = mpsc::unbounded();
        if let Ok(mut guard) = TRAY_SENDER.get_or_init(|| Mutex::new(None)).lock() {
            *guard = Some(tx);
        }
        ensure_event_handlers_installed();

        use iced::futures::StreamExt;
        while let Some(action) = rx.next().await {
            if sender.try_send(action).is_err() {
                break;
            }
        }
    })
}

fn ensure_event_handlers_installed() {
    HANDLERS_INSTALLED.get_or_init(|| {
        MenuEvent::set_event_handler(Some(Arc::new(|event: MenuEvent| {
            let action = ACTIVE_MENU_IDS
                .get()
                .and_then(|lock| lock.lock().ok())
                .and_then(|guard| {
                    guard.as_ref().and_then(|ids| {
                        if event.id == ids.open {
                            Some(TrayAction::OpenWindow)
                        } else if event.id == ids.update {
                            Some(TrayAction::UpdateNow)
                        } else if event.id == ids.next {
                            Some(TrayAction::NextWallpaper)
                        } else if event.id == ids.about {
                            Some(TrayAction::AboutPhoto)
                        } else if event.id == ids.pause {
                            Some(TrayAction::TogglePause)
                        } else if event.id == ids.quit {
                            Some(TrayAction::Quit)
                        } else {
                            None
                        }
                    })
                });
            if let Some(act) = action {
                emit_action(act);
            }
        })));

        TrayIconEvent::set_event_handler(Some(|event: TrayIconEvent| {
            let should_open = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            );
            if should_open {
                emit_action(TrayAction::OpenWindow);
            }
        }));
    });
}

fn emit_action(action: TrayAction) {
    if let Some(lock) = TRAY_SENDER.get()
        && let Ok(guard) = lock.lock()
        && let Some(tx) = guard.as_ref()
    {
        let _ = tx.unbounded_send(action);
    }
}

fn build_tray_icon() -> Result<Icon, String> {
    let (rgba, width, height) = icon::load_rgba()
        .ok_or_else(|| String::from("failed to decode embedded Wally tray icon"))?;
    Icon::from_rgba(rgba, width, height).map_err(|err| format!("invalid embedded tray icon: {err}"))
}
