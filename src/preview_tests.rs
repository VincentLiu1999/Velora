use super::{AppWindow, Preview};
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
    let demo = window.global::<Preview>();
    slint::select_bundled_translation("en").unwrap();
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
    slint::select_bundled_translation("zh-CN").unwrap();
    assert_ne!(demo.get_node().name, "San Francisco");
    assert_eq!(demo.get_node().code, "SFO");
    assert_eq!(demo.get_plan().name, "Horizon");

    let fresh = AppWindow::new().unwrap();
    assert_eq!(fresh.global::<Preview>().get_node().code, "TYO");
}
