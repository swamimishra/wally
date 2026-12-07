//! Optional system tray icon lifecycle and event forwarding (`tray-icon`).

use std::sync::{Arc, Mutex, OnceLock};

use iced::futures::{Stream, channel::mpsc};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem},
};

/// Actions emitted when the user interacts with the system tray icon or menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    /// Restore and focus the main Wally window.
    OpenWindow,
    /// Trigger an immediate background photo refresh.
    UpdateNow,
    /// Apply the next cached wallpaper in the strip.
    NextWallpaper,
    /// Terminate the application cleanly.
    Quit,
}

#[derive(Debug, Clone)]
struct TrayMenuIds {
    open: MenuId,
    update: MenuId,
    next: MenuId,
    quit: MenuId,
}

static TRAY_SENDER: OnceLock<Mutex<Option<mpsc::UnboundedSender<TrayAction>>>> = OnceLock::new();
static ACTIVE_MENU_IDS: OnceLock<Mutex<Option<TrayMenuIds>>> = OnceLock::new();
static HANDLERS_INSTALLED: OnceLock<()> = OnceLock::new();

/// Owns the optional Windows/desktop [`TrayIcon`] while tray mode is enabled.
pub struct TrayController {
    tray_icon: Option<TrayIcon>,
}

impl TrayController {
    /// Creates an inactive tray controller (`0 MB` idle mode default).
    #[must_use]
    pub const fn new() -> Self {
        Self { tray_icon: None }
    }

    /// Ensures the OS tray icon matches `enabled`.
    ///
    /// Dropping `tray_icon` removes it immediately from the Windows notification area.
    pub fn set_enabled(&mut self, enabled: bool) -> Result<(), String> {
        if !enabled {
            self.tray_icon = None;
            return Ok(());
        }
        if self.tray_icon.is_some() {
            return Ok(());
        }

        ensure_event_handlers_installed();

        let open_item = MenuItem::new("Open Wally", true, None);
        let update_item = MenuItem::new("Update Today's Photo", true, None);
        let next_item = MenuItem::new("Next Cached Photo", true, None);
        let quit_item = MenuItem::new("Quit Wally", true, None);

        let ids = TrayMenuIds {
            open: open_item.id().clone(),
            update: update_item.id().clone(),
            next: next_item.id().clone(),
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
            &PredefinedMenuItem::separator(),
            &quit_item,
        ])
        .map_err(|err| format!("failed to build tray menu: {err}"))?;

        let icon = build_tray_icon()?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Wally — Daily Wallpaper")
            .with_icon(icon)
            .build()
            .map_err(|err| format!("failed to create tray icon: {err}"))?;

        self.tray_icon = Some(tray);
        Ok(())
    }

    /// Immediately removes the tray icon from the taskbar before process exit.
    pub fn shutdown(&mut self) {
        self.tray_icon = None;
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
    // Crisp 32x32 minimalist slate-and-horizon frame icon with zero external asset overhead.
    const SIZE: usize = 32;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let idx = (y * SIZE + x) * 4;
            let border = !(2..SIZE - 2).contains(&x) || !(2..SIZE - 2).contains(&y);
            let outer_cut = !(1..SIZE - 1).contains(&x) && !(1..SIZE - 1).contains(&y);
            if outer_cut {
                continue;
            }
            let (r, g, b, a) = if border {
                (235, 240, 248, 255)
            } else {
                // Simple stylized mountain ridge silhouette over deep twilight blue.
                let ridge_left = y as isize >= (22 - (x as isize - 10).abs());
                let ridge_right = y as isize >= (20 - (x as isize - 21).abs());
                let sun = ((x as isize - 11).pow(2) + (y as isize - 10).pow(2)) <= 9;
                if ridge_left || ridge_right {
                    (28, 37, 54, 255)
                } else if sun {
                    (250, 204, 21, 255)
                } else {
                    (59, 130, 246, 255)
                }
            };
            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = a;
        }
    }
    Icon::from_rgba(rgba, SIZE as u32, SIZE as u32)
        .map_err(|err| format!("invalid generated tray icon: {err}"))
}
