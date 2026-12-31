use super::{AppWindow, Core, CoreState, Preview, UpdateState, Updater};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, Model, PlatformError};
use std::rc::Rc;

pub(crate) struct Headless;

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

#[test]
fn preview_selection_follows_the_subscription_and_survives_translation() {
    slint::platform::set_platform(Box::new(Headless)).unwrap();
    let window = AppWindow::new().unwrap();
    super::setup_preview(&window);
    super::apply(
        &window,
        super::Preferences {
            auto_start_core: false,
            ..Default::default()
        },
    );
    super::setup_core(&window);
    super::update_ui::setup(&window);
    check_update_labels(&window.global::<Updater>());
    let core = window.global::<Core>();
    let demo = window.global::<Preview>();
    slint::select_bundled_translation("en").unwrap();
    let initial = if cfg!(feature = "mihomo") {
        assert_eq!(core.get_status(), "Stopped");
        assert!(core.get_can_start());
        CoreState::Stopped
    } else {
        assert_eq!(core.get_status(), "Unavailable");
        assert!(!core.get_can_start());
        core.invoke_start();
        CoreState::Unavailable
    };
    assert_eq!(core.get_state(), initial);
    assert!(!core.get_auto_start_core());
    assert!(core.get_auto_system_proxy());
    let selected_note = core.get_proxy_note();
    core.set_auto_system_proxy(false);
    assert_ne!(core.get_proxy_note(), selected_note);
    assert_eq!(core.get_state(), initial);
    assert_eq!(demo.get_titles().row_count(), 6);
    assert_eq!(demo.get_download().unit, "MB/s");
    assert_eq!(demo.get_upload().unit, "kB/s");
    super::set_rates(&demo, 1_000_000_000, 999);
    assert_eq!(demo.get_download().unit, "GB/s");
    assert_eq!(demo.get_upload().unit, "B/s");
    assert_eq!(demo.invoke_format_bytes(820_000), "820 kB");
    assert_eq!(demo.invoke_format_quota(42, 100), "42 GB  /  100 GB");
    assert_eq!(demo.get_node().code, "TYO");
    demo.set_node_index(2);
    demo.invoke_select_plan(0);
    assert_eq!(demo.get_node().code, "SEL");
    demo.invoke_select_plan(1);
    assert_eq!(demo.get_node().code, "SEA");
    demo.set_node_index(1);
    assert_eq!(demo.get_node().name, "San Francisco");
    assert_eq!(core.get_state(), initial);
    check_core_labels(&core);
    slint::select_bundled_translation("zh-CN").unwrap();
    assert_ne!(demo.get_node().name, "San Francisco");
    assert_eq!(demo.get_node().code, "SFO");
    assert_eq!(demo.get_plan().name, "Horizon");

    let fresh = AppWindow::new().unwrap();
    super::apply(&fresh, super::Preferences::default());
    assert!(fresh.global::<Core>().get_auto_start_core());
    assert!(fresh.global::<Core>().get_auto_system_proxy());
    assert_eq!(fresh.global::<Preview>().get_node().code, "TYO");
    let catalog = fresh.global::<super::Profiles>();
    assert!(!catalog.get_active() && !catalog.get_available());
    for status in [
        super::ProfileStatus::Reading,
        super::ProfileStatus::Read,
        super::ProfileStatus::Limit,
        super::ProfileStatus::Invalid,
        super::ProfileStatus::Unsupported,
        super::ProfileStatus::Storage,
        super::ProfileStatus::Locked,
        super::ProfileStatus::Fetching,
        super::ProfileStatus::InvalidLink,
        super::ProfileStatus::Network,
        super::ProfileStatus::Refused,
        super::ProfileStatus::Redirect,
        super::ProfileStatus::Current,
        super::ProfileStatus::InvalidName,
        super::ProfileStatus::Full,
        super::ProfileStatus::DuplicateLink,
    ] {
        catalog.set_status(status);
        slint::select_bundled_translation("en").unwrap();
        let message = catalog.get_message();
        assert!(!message.is_empty());
        slint::select_bundled_translation("zh-CN").unwrap();
        assert_ne!(catalog.get_message(), message);
    }
    #[cfg(feature = "mihomo")]
    super::profiles::tests::check_subscription_flow();
}

fn check_update_labels(ui: &Updater<'_>) {
    assert_eq!(ui.get_state(), UpdateState::Idle);
    assert!(!ui.get_check_on_launch() && !ui.get_include_previews());
    assert_eq!(!ui.get_core_version().is_empty(), cfg!(feature = "mihomo"));
    for state in [
        UpdateState::Idle,
        UpdateState::Checking,
        UpdateState::Current,
        UpdateState::Available,
        UpdateState::Downloading,
        UpdateState::Ready,
        UpdateState::Network,
        UpdateState::Invalid,
        UpdateState::Integrity,
        UpdateState::Storage,
    ] {
        ui.set_state(state);
        slint::select_bundled_translation("en").unwrap();
        let english = ui.get_status();
        assert!(!english.is_empty());
        slint::select_bundled_translation("zh-CN").unwrap();
        assert_ne!(ui.get_status(), english);
        assert_eq!(
            ui.get_busy(),
            matches!(state, UpdateState::Checking | UpdateState::Downloading)
        );
        assert_eq!(
            ui.get_has_update(),
            matches!(
                state,
                UpdateState::Available | UpdateState::Downloading | UpdateState::Ready
            )
        );
    }
    ui.invoke_dismiss();
    assert_eq!(ui.get_state(), UpdateState::Idle);
}

fn check_core_labels(core: &Core<'_>) {
    for state in [
        CoreState::Unavailable,
        CoreState::Stopped,
        CoreState::Starting,
        CoreState::Running,
        CoreState::Stopping,
        CoreState::Failed,
        CoreState::InvalidConfig,
        CoreState::UnexpectedExit,
        CoreState::Blocked,
    ] {
        slint::select_bundled_translation("en").unwrap();
        core.set_state(state);
        let label = core.get_status();
        let detail = core.get_detail();
        assert!(!label.is_empty() && !detail.is_empty());
        assert_eq!(
            core.get_active(),
            matches!(state, CoreState::Starting | CoreState::Running)
        );
        assert_eq!(
            core.get_can_start(),
            matches!(
                state,
                CoreState::Stopped
                    | CoreState::Failed
                    | CoreState::InvalidConfig
                    | CoreState::UnexpectedExit
            )
        );
        slint::select_bundled_translation("zh-CN").unwrap();
        assert_eq!(core.get_state(), state);
        assert_ne!(core.get_status(), label);
        assert_ne!(core.get_detail(), detail);
    }
}
