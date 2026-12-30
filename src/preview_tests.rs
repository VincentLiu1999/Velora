use super::{AppWindow, Core, CoreState, Preview};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, Model, PlatformError};
use std::rc::Rc;

struct Headless;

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
