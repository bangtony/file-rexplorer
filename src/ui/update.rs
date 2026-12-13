//! Update state shared by all windows (a GPUI global): Options → Updates, and the update prompt
//! shown once per launch when GitHub has a newer release (Later = ask again after 5 hours,
//! Cancel = not for a day; setting `updateSnoozeUntil`, ms since the Unix epoch).

use futures::channel::mpsc::unbounded;
use futures::StreamExt;
use gpui::{App, Global};

use super::explorer::Explorer;
use crate::win32::update::{self as up, Release};

pub const LATER_MS: u64 = 5 * 60 * 60 * 1000;
pub const CANCEL_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Clone)]
pub enum State {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading { version: String, pct: u32 },
    Installing { version: String },
    Failed(String),
}

pub struct Updater {
    pub state: State,
}

impl Global for Updater {}

pub fn init(cx: &mut App) {
    cx.set_global(Updater { state: State::Idle });
}

pub fn state(cx: &App) -> State {
    cx.try_global::<Updater>().map(|u| u.state.clone()).unwrap_or(State::Idle)
}

fn set(cx: &mut App, state: State) {
    if cx.has_global::<Updater>() {
        cx.global_mut::<Updater>().state = state;
    }
}

pub fn busy(state: &State) -> bool {
    matches!(state, State::Checking | State::Downloading { .. } | State::Installing { .. })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Don't offer the update again for `ms`.
pub fn snooze(ms: u64) {
    super::prefs::set_raw("updateSnoozeUntil", (now_ms() + ms).to_string());
}

/// Once per launch, a moment after the first window: clean up after the last update and look
/// for a new one (unless snoozed). Test instances only check with `FILE_REXPLORER_UPDATE_TEST`.
pub fn startup(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(2500)).await;
        cx.background_executor().spawn(async { up::cleanup_old() }).await;
        let test = !crate::win32::instance::instance_suffix().is_empty();
        let looping = up::test_mode();
        if test && !looping && std::env::var_os("FILE_REXPLORER_UPDATE_TEST").is_none() {
            return;
        }
        let until = super::prefs::raw("updateSnoozeUntil").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        if until > now_ms() && !looping {
            return;
        }
        let _ = cx.update(|cx| check(cx, false));
    })
    .detach();
}

/// Looks for a newer release. `manual` (Options) reports "up to date" and errors; the automatic
/// check stays silent unless there is an update, which it offers in a dialog.
pub fn check(cx: &mut App, manual: bool) {
    if busy(&state(cx)) {
        return;
    }
    if manual {
        set(cx, State::Checking);
    }
    let task = cx.background_executor().spawn(async { up::check() });
    cx.spawn(async move |cx| {
        let result = task.await;
        let _ = cx.update(|cx| match result {
            Ok(Some(release)) => {
                set(cx, State::Available(release));
                if !manual {
                    prompt(cx);
                }
            }
            Ok(None) => set(cx, if manual { State::UpToDate } else { State::Idle }),
            Err(e) => set(cx, if manual { State::Failed(e) } else { State::Idle }),
        });
    })
    .detach();
}

fn explorer_windows(cx: &App) -> Vec<gpui::WindowHandle<Explorer>> {
    let mut list: Vec<_> = cx.active_window().and_then(|w| w.downcast::<Explorer>()).into_iter().collect();
    list.extend(cx.windows().iter().filter_map(|w| w.downcast::<Explorer>()));
    list
}

fn prompt(cx: &mut App) {
    for handle in explorer_windows(cx) {
        if handle.update(cx, |this, window, cx| this.open_update_dialog(window, cx)).unwrap_or(false) {
            return;
        }
    }
}

enum Msg {
    Progress(u32),
    Done(Result<(), String>),
}

/// Downloads and installs the available release, then restarts File Rexplorer.
pub fn install(cx: &mut App) {
    let State::Available(release) = state(cx) else { return };
    let version = release.version.clone();
    set(cx, State::Downloading { version: version.clone(), pct: 0 });
    let (tx, mut rx) = unbounded::<Msg>();
    cx.background_executor()
        .spawn(async move {
            let mut last = u32::MAX;
            let result = up::download(&release, |f| {
                let pct = (f * 100.0).floor() as u32;
                if pct != last {
                    last = pct;
                    let _ = tx.unbounded_send(Msg::Progress(pct));
                }
            })
            .and_then(|_| up::install(&release));
            let _ = tx.unbounded_send(Msg::Done(result));
        })
        .detach();
    cx.spawn(async move |cx| {
        while let Some(msg) = rx.next().await {
            let version = version.clone();
            let _ = cx.update(|cx| match msg {
                Msg::Progress(pct) => set(cx, State::Downloading { version, pct }),
                Msg::Done(Ok(())) => {
                    set(cx, State::Installing { version });
                    let open = explorer_windows(cx).first().and_then(|h| h.read(cx).ok().map(|e| e.tab().path.clone()));
                    match up::relaunch(open.as_deref()) {
                        Ok(()) => cx.quit(),
                        Err(e) => set(cx, State::Failed(format!("Installed, but could not restart: {e}"))),
                    }
                }
                Msg::Done(Err(e)) => set(cx, State::Failed(e)),
            });
        }
    })
    .detach();
}
