use crate::install::Staged;
use crate::updates::{self, Error, Release};
use crate::{AppWindow, Desktop, UpdateState, Updater, update};
use slint::ComponentHandle;
use std::sync::{Arc, Mutex};

#[derive(Default)]
enum Pending {
    #[default]
    None,
    Found(Release),
    Ready(Release, Staged),
}

impl From<Error> for UpdateState {
    fn from(error: Error) -> Self {
        match error {
            Error::Network => Self::Network,
            Error::InvalidRelease => Self::Invalid,
            Error::Integrity => Self::Integrity,
            Error::Io => Self::Storage,
        }
    }
}

type Selection = Arc<Mutex<Pending>>;

fn reset(window: &AppWindow, selection: &Selection) {
    *selection.lock().unwrap() = Pending::None;
    let ui = window.global::<Updater>();
    ui.set_candidate(Default::default());
    ui.set_preview(false);
    ui.set_state(UpdateState::Idle);
}

fn proceed(window: &AppWindow, selection: Selection) {
    let ui = window.global::<Updater>();
    // Keep the verified download. Never launch a replacement while a local
    // proxy is starting, listening or draining, even via a stale action.
    if ui.get_busy() || ui.get_install_blocked() {
        return;
    }
    let pending = std::mem::take(&mut *selection.lock().unwrap());
    let request = match pending {
        Pending::Ready(release, stage) => {
            // Only the explicit Install action reaches the local transaction.
            // Do not let application shutdown interrupt the swap or its rollback.
            match stage.install(&release) {
                Ok(()) => window.global::<Desktop>().invoke_exit(),
                Err(error) => ui.set_state(error.into()),
            }
            return;
        }
        Pending::Found(release) => {
            ui.set_state(UpdateState::Downloading);
            Some(release)
        }
        Pending::None => {
            ui.set_state(UpdateState::Checking);
            None
        }
    };
    let previews = ui.get_include_previews();
    let weak = window.as_weak();
    let worker = std::thread::Builder::new()
        .name("velora-update".into())
        .spawn(move || {
            let result = match request {
                Some(release) => {
                    Staged::download(&release).map(|stage| Pending::Ready(release, stage))
                }
                None => updates::check(previews)
                    .map(|release| release.map_or(Pending::None, Pending::Found)),
            };
            let _ = weak.upgrade_in_event_loop(move |window| {
                let ui = window.global::<Updater>();
                let state = match &result {
                    Err(error) => (*error).into(),
                    Ok(Pending::None) => UpdateState::Current,
                    Ok(Pending::Found(release)) => {
                        ui.set_candidate(release.version.as_str().into());
                        ui.set_preview(release.preview);
                        UpdateState::Available
                    }
                    Ok(Pending::Ready(..)) => UpdateState::Ready,
                };
                *selection.lock().unwrap() = result.unwrap_or_default();
                ui.set_state(state);
            });
        });
    if worker.is_err() {
        ui.set_state(UpdateState::Storage);
    }
}

pub fn setup(window: &AppWindow) {
    let ui = window.global::<Updater>();
    ui.set_core_version(
        option_env!("VELORA_MIHOMO_VERSION")
            .unwrap_or_default()
            .into(),
    );
    let selection = Selection::default();
    let weak = window.as_weak();
    ui.on_toggle_check(move || {
        if let Some(window) = weak.upgrade() {
            update(&window, |p| p.check_on_launch = !p.check_on_launch);
        }
    });
    let weak = window.as_weak();
    let channel = selection.clone();
    ui.on_toggle_previews(move || {
        if let Some(window) = weak.upgrade()
            && !window.global::<Updater>().get_busy()
        {
            reset(&window, &channel);
            update(&window, |p| p.include_previews = !p.include_previews);
        }
    });
    let weak = window.as_weak();
    let dismissed = selection.clone();
    ui.on_dismiss(move || {
        if let Some(window) = weak.upgrade()
            && !window.global::<Updater>().get_busy()
        {
            reset(&window, &dismissed);
        }
    });
    let weak = window.as_weak();
    ui.on_proceed(move || {
        if let Some(window) = weak.upgrade() {
            proceed(&window, selection.clone());
        }
    });
    if ui.get_check_on_launch() {
        ui.invoke_proceed();
    }
}

#[cfg(all(test, feature = "local-proxy"))]
#[test]
fn require_a_stopped_listener_and_fresh_confirmation_before_installation() {
    use crate::{Relay, RelayState, preview_tests::Headless};
    slint::platform::set_platform(Box::new(Headless)).unwrap();
    let window = AppWindow::new().unwrap();
    let relay = window.global::<Relay>();
    let ui = window.global::<Updater>();
    relay.set_enabled(true);
    ui.on_proceed(|| panic!("stopping must not install automatically"));
    for (locale, appearance) in [("en", 1), ("zh-CN", 2)] {
        slint::select_bundled_translation(locale).unwrap();
        window.set_appearance(appearance);
        ui.set_state(UpdateState::Ready);
        let confirmation = ui.get_status();
        for state in [
            RelayState::Starting,
            RelayState::Listening,
            RelayState::Stopping,
        ] {
            relay.set_state(state);
            assert!(ui.get_install_blocked());
            assert_ne!(ui.get_status(), confirmation);
            ui.set_state(UpdateState::Available);
            assert!(!ui.get_install_blocked());
            ui.set_state(UpdateState::Ready);
        }
        relay.set_state(RelayState::Idle);
        slint::platform::update_timers_and_animations();
        assert!(!ui.get_install_blocked());
        assert_eq!(ui.get_state(), UpdateState::Ready);
        assert_eq!(ui.get_status(), confirmation);
    }
}
