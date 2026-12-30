//! Comprehensive binding tests matching Python binding_test.py
//!
//! Test coverage:
//! - Resource: loading, inference settings, custom registration, event sinks
//! - Controller: DbgController, connection, input operations, screenshots
//! - Tasker: task execution, status queries, detail retrieval, event sinks
//! - CustomController: custom controller implementation
//! - Toolkit: device discovery

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use maa_framework::context::Context;
use maa_framework::controller::Controller;
use maa_framework::custom::{CustomAction, CustomRecognition};
use maa_framework::custom_controller::CustomControllerCallback;
use maa_framework::resource::Resource;
use maa_framework::tasker::Tasker;
use maa_framework::toolkit::Toolkit;
use maa_framework::{self, sys};

use common::{XdbFakeServer, get_test_resources_dir, init_test_env};

// ============================================================================
// Custom Recognition/Action for testing
// ============================================================================

static ANALYZED: AtomicBool = AtomicBool::new(false);
static RUNNED: AtomicBool = AtomicBool::new(false);

struct MyRecognition;

impl CustomRecognition for MyRecognition {
    fn analyze(
        &self,
        context: &Context,
        _task_id: sys::MaaTaskId,
        node_name: &str,
        custom_recognition_name: &str,
        _custom_recognition_param: &str,
        _image: &maa_framework::buffer::MaaImageBuffer,
        _roi: &maa_framework::common::Rect,
    ) -> Option<(maa_framework::common::Rect, String)> {
        println!(
            "on MyRecognition.analyze, context: {:?}, node: {}, reco: {}",
            context.raw(),
            node_name,
            custom_recognition_name
        );

        // Verify methods related to task context, including running tasks, recognition, and actions.
        // ================================================================

        // Verify run_task functionality
        let ppover = r#"{
            "ColorMatch": {
                "recognition": "ColorMatch",
                "lower": [100, 100, 100],
                "upper": [255, 255, 255],
                "action": "Click"
            }
        }"#;
        let run_result = context.run_task("ColorMatch", ppover);
        println!("  run_task result: {:?}", run_result);

        // Verify direct action and recognition execution
        let rect = maa_framework::common::Rect {
            x: 114,
            y: 514,
            width: 191,
            height: 810,
        };
        let action_detail = context.run_action("ColorMatch", ppover, &rect, "RunAction Detail");
        println!("  run_action result: {:?}", action_detail);

        // Use a dummy buffer for testing API calls (content irrelevant for this test)
        let dummy_img = maa_framework::buffer::MaaImageBuffer::new();
        if let Ok(img) = dummy_img {
            let reco_detail = context.run_recognition("ColorMatch", ppover, &img);
            println!("  run_recognition result: {:?}", reco_detail);

            // Verify run_recognition_direct
            let reco_direct =
                context.run_recognition_direct("OCR", "{\"expected\": \"test\"}", &img);
            println!("  run_recognition_direct result: {:?}", reco_direct);

            // Verify run_action_direct
            let action_direct = context.run_action_direct("Click", "{}", &rect, "");
            println!("  run_action_direct result: {:?}", action_direct);

            // A failed action must still carry its action_id and action type,
            // so it can be correlated with failure events.
            let failed_action_detail = context
                .run_action_direct("Click", r#"{"target": "__missing_target__"}"#, &rect, "")
                .expect("run_action_direct MUST not error")
                .expect("failed action detail MUST exist");
            println!(
                "  failed run_action_direct result: {:?}",
                failed_action_detail
            );
            assert_ne!(
                failed_action_detail.action_id, 0,
                "failed action MUST keep action_id"
            );
            assert_eq!(
                failed_action_detail.action,
                maa_framework::common::ActionEnum::Click,
                "failed action MUST keep action type"
            );
            assert!(
                !failed_action_detail.success,
                "action on missing target MUST fail"
            );
        }

        // Verify context cloning and dynamic pipeline overrides
        if let Ok(new_ctx) = context.clone_context() {
            println!("  clone_context: OK");

            // Verify pipeline overriding within cloned context
            let override_result = new_ctx.override_pipeline(r#"{"TaskA": {}, "TaskB": {}}"#);
            println!("  override_pipeline result: {:?}", override_result);

            // Verify next-node overriding within cloned context
            let override_next = new_ctx.override_next(node_name, &["TaskA", "TaskB"]);
            println!("  override_next result: {:?}", override_next);

            // Verify retrieval of node data from context
            let node_data = new_ctx.get_node_data(node_name);
            println!(
                "  get_node_data({}) is_some: {}",
                node_name,
                node_data.as_ref().map_or(false, |o| o.is_some())
            );

            // Verify anchor setting and retrieval
            let set_result = new_ctx.set_anchor("test_anchor", "TaskA");
            println!("  set_anchor result: {:?}", set_result);

            let anchor = new_ctx.get_anchor("test_anchor");
            println!("  get_anchor result: {:?}", anchor);

            // Verify hit count tracking
            let hit_count = new_ctx.get_hit_count(node_name);
            println!("  get_hit_count({}) = {:?}", node_name, hit_count);

            let clear_result = new_ctx.clear_hit_count(node_name);
            println!("  clear_hit_count result: {:?}", clear_result);

            // Test wait_freezes API (parameter validation: both time and wait_freezes_param.time being zero should fail)
            use maa_framework::pipeline::WaitFreezes;
            let wait_params = WaitFreezes {
                time: 0,
                ..Default::default()
            };
            let wait_result = new_ctx.wait_freezes(0, None, Some(&wait_params));
            println!("  wait_freezes (both zero): {:?}", wait_result);
            assert!(
                wait_result.is_err(),
                "wait_freezes should fail when both time are zero"
            );

            // Verify runtime image overriding in context
            let mut test_image_buf = maa_framework::buffer::MaaImageBuffer::new()
                .expect("Failed to create image buffer");
            let raw_data = vec![0u8; 100 * 100 * 3];
            let _ = test_image_buf.set_raw_data(&raw_data, 100, 100, 16); // 16 = CV_8UC3
            let override_img = new_ctx.override_image("test_image", &test_image_buf);
            println!("  override_image result: {:?}", override_img);

            // Verify access to the underlying tasker handle from the context
            let tasker_handle = new_ctx.tasker_handle();
            println!("  context.tasker_handle: {:?}", tasker_handle);
            if !tasker_handle.is_null() {
                println!("  PASS: context.tasker_handle() is valid");
            }
            // Verify independent task job status query from context
            let task_job = new_ctx.get_task_job();
            match task_job.get(false) {
                Ok(Some(task_detail)) => {
                    println!("  get_task_job entry: {}", task_detail.entry);
                }
                Ok(None) => {
                    println!("  get_task_job returned None");
                }
                Err(e) => {
                    println!("  get_task_job failed: {}", e);
                }
            }
        }

        // Verify task ID retrieval
        let task_id = context.task_id();
        println!("  context.task_id: {}", task_id);

        ANALYZED.store(true, Ordering::SeqCst);

        // $all keeps the callback's order; the framework does not sort it
        Some((
            maa_framework::common::Rect {
                x: 11,
                y: 4,
                width: 5,
                height: 14,
            },
            r#"{
                "message": "Hello World!",
                "$all": [
                    {"box": [11, 4, 5, 14], "detail": {"message": "first"}},
                    {"box": [21, 24, 25, 34], "detail": {"message": "second"}}
                ]
            }"#
            .to_string(),
        ))
    }
}

struct MyAction;

impl CustomAction for MyAction {
    fn run(
        &self,
        context: &Context,
        _task_id: sys::MaaTaskId,
        node_name: &str,
        custom_action_name: &str,
        _custom_action_param: &str,
        _reco_id: sys::MaaRecoId,
        _box_rect: &maa_framework::common::Rect,
    ) -> bool {
        println!(
            "on MyAction.run, context: {:?}, node: {}, action: {}",
            context.raw(),
            node_name,
            custom_action_name
        );

        RUNNED.store(true, Ordering::SeqCst);

        true
    }
}

// ============================================================================
// Custom Controller for testing
// ============================================================================

struct MyController {
    count: Arc<AtomicUsize>,
    image: Vec<u8>,
}

impl MyController {
    fn new(count: Arc<AtomicUsize>) -> Self {
        let test_res_dir = common::get_test_resources_dir();
        let screenshot_dir = test_res_dir.join("Screenshot");

        let mut image = Vec::new();
        if let Ok(entries) = std::fs::read_dir(screenshot_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().map_or(false, |e| e == "png") {
                    if let Ok(data) = std::fs::read(path) {
                        image = data;
                        break;
                    }
                }
            }
        }

        if image.is_empty() {
            println!("WARNING: No PNG found in Screenshot dir, using empty vec (will fail task)");
        }

        Self { count, image }
    }
}

impl CustomControllerCallback for MyController {
    fn connect(&self) -> bool {
        println!("  on MyController.connect");
        self.count.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn request_uuid(&self) -> Option<String> {
        println!("  on MyController.request_uuid");
        Some("12345678".to_string())
    }

    fn start_app(&self, intent: &str) -> bool {
        println!("  on MyController.start_app: {}", intent);
        self.count.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn stop_app(&self, intent: &str) -> bool {
        println!("  on MyController.stop_app: {}", intent);
        self.count.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn screencap(&self) -> Option<Vec<u8>> {
        println!("  on MyController.screencap");
        self.count.fetch_add(1, Ordering::SeqCst);
        if self.image.is_empty() {
            Some(Vec::new())
        } else {
            Some(self.image.clone())
        }
    }

    fn click(&self, x: i32, y: i32) -> bool {
        println!("  on MyController.click: {}, {}", x, y);
        self.count.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn swipe(&self, x1: i32, y1: i32, x2: i32, y2: i32, duration: i32) -> bool {
        println!(
            "  on MyController.swipe: {}, {} -> {}, {}, {}",
            x1, y1, x2, y2, duration
        );
        self.count.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn touch_down(&self, contact: i32, x: i32, y: i32, pressure: i32) -> bool {
        println!(
            "  on MyController.touch_down: {}, {}, {}, {}",
            contact, x, y, pressure
        );
        self.count.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn touch_move(&self, contact: i32, x: i32, y: i32, pressure: i32) -> bool {
        println!(
            "  on MyController.touch_move: {}, {}, {}, {}",
            contact, x, y, pressure
        );
        self.count.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn touch_up(&self, contact: i32) -> bool {
        println!("  on MyController.touch_up: {}", contact);
        self.count.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn click_key(&self, keycode: i32) -> bool {
        println!("  on MyController.click_key: {}", keycode);
        self.count.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn input_text(&self, text: &str) -> bool {
        println!("  on MyController.input_text: {}", text);
        self.count.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn key_down(&self, keycode: i32) -> bool {
        println!("  on MyController.key_down: {}", keycode);
        self.count.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn key_up(&self, keycode: i32) -> bool {
        println!("  on MyController.key_up: {}", keycode);
        self.count.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn scroll(&self, dx: i32, dy: i32) -> bool {
        println!("  on MyController.scroll: {}, {}", dx, dy);
        self.count.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn inactive(&self) -> bool {
        println!("  on MyController.inactive");
        self.count.fetch_add(1, Ordering::SeqCst);
        true
    }
}

// ============================================================================
// Resource API Tests
// ============================================================================

#[test]
fn test_resource_inference_settings() {
    println!("\n=== test_resource_inference_settings ===");

    let r1 = Resource::new().expect("Failed to create resource");
    // Test inference device settings (should not panic)
    let _ = r1.use_directml(0);
    let _ = r1.use_webgpu(0);
    let _ = r1.use_auto_ep();
    let _ = r1.use_cpu();
    // NCNN is only shipped in Android builds, so desktop builds must reject it
    assert!(
        r1.use_ncnn().is_err(),
        "use_ncnn should fail on desktop builds"
    );

    let r2 = Resource::new().expect("Failed to create resource");
    let _ = r2.use_directml(0);
    let _ = r2.use_webgpu(0);
    let _ = r2.use_cpu();
    r2.post_bundle("C:/_maafw_testing_/aaabbbccc")
        .expect("post_bundle failed")
        .wait();
    // Switching between onnxruntime EPs still works after loading starts
    r2.use_cpu()
        .expect("use_cpu should succeed after loading starts");
    r2.use_auto_ep()
        .expect("use_auto_ep should succeed after loading starts");

    println!("  PASS: inference settings");
}

#[test]
fn test_resource_loading() {
    println!("\n=== test_resource_loading ===");

    let _ = init_test_env();

    let resource = Resource::new().expect("Failed to create resource");

    // Test invalid path - wait for task completion to verify no crash
    if let Ok(job) = resource.post_bundle("C:/_maafw_testing_/aaabbbccc") {
        let status = job.wait();
        println!("  invalid path status: {:?} (expected failure)", status);
    }
    println!(
        "  resource.loaded (after invalid path): {}",
        resource.loaded()
    );

    // Verify loading valid resources (requires git submodule to be initialized)
    let test_res_dir = get_test_resources_dir();
    let resource_path = test_res_dir.join("resource");

    assert!(
        resource_path.exists(),
        "Test resources MUST exist at {:?}. Run: git submodule update --init",
        resource_path
    );

    let job = resource
        .post_bundle(resource_path.to_str().unwrap())
        .expect("post_bundle MUST succeed");
    let status = job.wait();
    assert!(status.done(), "Resource loading MUST complete");
    assert!(resource.loaded(), "Resource MUST be loaded");
    println!(
        "  resource.loaded: {}, status: {:?}",
        resource.loaded(),
        status
    );

    println!("  PASS: resource loading (STRICT)");
}

#[test]
fn test_resource_custom_registration() {
    println!("\n=== test_resource_custom_registration ===");

    let resource = Resource::new().expect("Failed to create resource");

    // Register custom recognition and action
    resource
        .register_custom_recognition("MyRec", Box::new(MyRecognition))
        .expect("Failed to register recognition");
    resource
        .register_custom_action("MyAct", Box::new(MyAction))
        .expect("Failed to register action");

    // Test custom lists
    let reco_list = resource
        .custom_recognition_list()
        .expect("Failed to get reco list");
    let action_list = resource
        .custom_action_list()
        .expect("Failed to get action list");
    println!("  custom_recognition_list: {:?}", reco_list);
    println!("  custom_action_list: {:?}", action_list);

    assert!(
        reco_list.contains(&"MyRec".to_string()),
        "MyRec should be registered"
    );
    assert!(
        action_list.contains(&"MyAct".to_string()),
        "MyAct should be registered"
    );

    // Duplicate names are rejected by the framework; the first registration stays.
    assert!(
        resource
            .register_custom_recognition("MyRec", Box::new(MyRecognition))
            .is_err(),
        "duplicate recognition name should be rejected"
    );
    assert!(
        resource
            .register_custom_action("MyAct", Box::new(MyAction))
            .is_err(),
        "duplicate action name should be rejected"
    );
    assert!(
        resource
            .register_custom_action("MyRec", Box::new(MyAction))
            .is_err(),
        "action name clashing with a recognition should be rejected"
    );
    assert!(
        resource
            .register_custom_recognition("MyAct", Box::new(MyRecognition))
            .is_err(),
        "recognition name clashing with an action should be rejected"
    );
    assert!(
        resource
            .register_custom_recognition("", Box::new(MyRecognition))
            .is_err(),
        "empty recognition name should be rejected"
    );
    assert!(
        resource
            .register_custom_action("", Box::new(MyAction))
            .is_err(),
        "empty action name should be rejected"
    );
    resource
        .register_custom_recognition("CaseSensitive", Box::new(MyRecognition))
        .expect("names are case sensitive");
    resource
        .register_custom_action("casesensitive", Box::new(MyAction))
        .expect("names are case sensitive");
    let reco_list = resource
        .custom_recognition_list()
        .expect("Failed to get reco list");
    let action_list = resource
        .custom_action_list()
        .expect("Failed to get action list");
    assert_eq!(
        reco_list.iter().filter(|n| *n == "MyRec").count(),
        1,
        "MyRec should be registered exactly once"
    );
    assert_eq!(
        action_list.iter().filter(|n| *n == "MyAct").count(),
        1,
        "MyAct should be registered exactly once"
    );
    resource
        .unregister_custom_recognition("CaseSensitive")
        .expect("Failed to unregister recognition");
    resource
        .unregister_custom_action("casesensitive")
        .expect("Failed to unregister action");

    // Test unregister
    resource
        .unregister_custom_recognition("MyRec")
        .expect("Failed to unregister recognition");
    resource
        .unregister_custom_action("MyAct")
        .expect("Failed to unregister action");

    let reco_list_after = resource
        .custom_recognition_list()
        .expect("Failed to get reco list");
    let action_list_after = resource
        .custom_action_list()
        .expect("Failed to get action list");
    assert!(
        !reco_list_after.contains(&"MyRec".to_string()),
        "MyRec should be unregistered"
    );
    assert!(
        !action_list_after.contains(&"MyAct".to_string()),
        "MyAct should be unregistered"
    );

    // Test clear
    resource
        .register_custom_recognition("MyRec2", Box::new(MyRecognition))
        .expect("Failed to register recognition");
    resource
        .clear_custom_recognition()
        .expect("Failed to clear");
    let reco_list_cleared = resource
        .custom_recognition_list()
        .expect("Failed to get reco list");
    assert!(reco_list_cleared.is_empty(), "Should be empty after clear");

    println!("  PASS: custom registration");
}

#[test]
fn test_resource_sink_operations() {
    println!("\n=== test_resource_sink_operations ===");

    let resource = Resource::new().expect("Failed to create resource");

    // Add sink
    let sink_id = resource
        .add_sink(|msg, details| {
            println!("  [ResourceSink] msg: {}, details: {}", msg, details);
        })
        .expect("Failed to add sink");
    println!("  sink_id: {:?}", sink_id);

    // Remove sink
    resource.remove_sink(sink_id);

    // Clear sinks
    let _ = resource.add_sink(|_, _| {});
    resource.clear_sinks();

    println!("  PASS: sink operations");
}

#[test]
fn test_resource_event_sink_structured() {
    println!("\n=== test_resource_event_sink_structured ===");

    use maa_framework::event_sink::EventSink;
    use maa_framework::notification::MaaEvent;
    use std::sync::{Arc, Mutex};

    struct TestSink {
        events: Arc<Mutex<Vec<String>>>,
    }

    impl EventSink for TestSink {
        fn on_event(&self, _handle: maa_framework::common::MaaId, event: &MaaEvent) {
            let mut events = self.events.lock().unwrap();
            match event {
                MaaEvent::ResourceLoadingStarting(detail) => {
                    println!("  [StructuredSink] Loading Starting: {}", detail.path);
                    events.push("Starting".to_string());
                }
                MaaEvent::ResourceLoadingSucceeded(detail) => {
                    println!("  [StructuredSink] Loading Succeeded: {}", detail.path);
                    events.push("Succeeded".to_string());
                }
                MaaEvent::ResourceLoadingFailed(detail) => {
                    println!("  [StructuredSink] Loading Failed: {}", detail.path);
                    events.push("Failed".to_string());
                }
                _ => {}
            }
        }
    }

    let resource = Resource::new().expect("Failed to create resource");
    let received_events = Arc::new(Mutex::new(Vec::new()));

    // Register typed sink
    resource
        .add_event_sink(Box::new(TestSink {
            events: received_events.clone(),
        }))
        .expect("Failed to add event sink");

    // Load resources to trigger events
    let test_res_dir = get_test_resources_dir();
    let resource_path = test_res_dir.join("resource");

    resource
        .post_bundle(resource_path.to_str().unwrap())
        .expect("post_bundle")
        .wait();

    // Verify events received
    let events = received_events.lock().unwrap();
    println!("  Received events: {:?}", *events);
    assert!(!events.is_empty(), "Should receive resource events");
    assert!(events.contains(&"Starting".to_string()));
    assert!(events.contains(&"Succeeded".to_string()));

    println!("  PASS: resource event sink structured");
}

#[test]
fn test_resource_node_operations() {
    println!("\n=== test_resource_node_operations ===");

    let _ = init_test_env();

    let resource = Resource::new().expect("Failed to create resource");

    // Load test resources (requires git submodule to be initialized)
    let test_res_dir = get_test_resources_dir();
    let resource_path = test_res_dir.join("resource");

    assert!(
        resource_path.exists(),
        "Test resources MUST exist at {:?}. Run: git submodule update --init",
        resource_path
    );

    resource
        .post_bundle(resource_path.to_str().unwrap())
        .expect("post_bundle MUST succeed")
        .wait();

    assert!(resource.loaded(), "Resource MUST be loaded");

    // Verify retrieval of the full node list
    let node_list = resource.node_list().expect("node_list MUST work");
    println!("  node_list count: {}", node_list.len());
    assert!(!node_list.is_empty(), "node_list MUST NOT be empty");

    // Verify retrieval of node property data
    let first_node = node_list
        .first()
        .expect("Node list MUST have at least one node");
    let node_data = resource
        .get_node_data(first_node)
        .expect("get_node_data MUST NOT error")
        .expect("get_node_data MUST return Some");
    assert!(
        node_data.contains("recognition"),
        "node_data MUST contain 'recognition'"
    );
    println!(
        "  get_node_data({}) verified: {} bytes",
        first_node,
        node_data.len()
    );

    // Verify resource hash availability
    let hash = resource.hash().expect("hash MUST work");
    assert!(!hash.is_empty(), "Hash MUST NOT be empty");
    println!("  resource.hash: {}", hash);

    // Verify dynamic pipeline override functionality
    let pipeline_override = r#"{"TestOverride": {"action": "DoNothing"}}"#;
    resource
        .override_pipeline(pipeline_override)
        .expect("override_pipeline MUST succeed");
    println!("  override_pipeline: OK");

    // Verify dynamic next-node list override
    resource
        .override_next("TestOverride", &["SomeNode"])
        .expect("override_next MUST succeed");
    println!("  override_next: OK");

    // Verify dynamic resource image override
    let mut image_buf =
        maa_framework::buffer::MaaImageBuffer::new().expect("Failed to create image buffer");
    // Create a simple 10x10 black image
    let img_data = vec![0u8; 10 * 10 * 3];
    image_buf
        .set_raw_data(&img_data, 10, 10, 16) // 16 = CV_8UC3
        .expect("set_raw_data MUST succeed");

    resource
        .override_image("TestImage", &image_buf)
        .expect("override_image MUST succeed");
    println!("  override_image: OK");

    // Verify getting default parameters
    let ocr_default = resource
        .get_default_recognition_param("OCR")
        .expect("get_default_recognition_param failed");
    println!("  ocr_default: {:?}", ocr_default);
    assert!(ocr_default.is_some(), "OCR default parameters should exist");

    let click_default = resource
        .get_default_action_param("Click")
        .expect("get_default_action_param failed");
    println!("  click_default: {:?}", click_default);
    assert!(
        click_default.is_some(),
        "Click default parameters should exist"
    );

    println!("  PASS: node operations (STRICT)");
}

// ============================================================================
// Controller API Tests
// ============================================================================

#[test]
fn test_dbg_controller_creation() {
    println!("\n=== test_dbg_controller_creation ===");

    let test_res_dir = get_test_resources_dir();
    let screenshot_dir = test_res_dir.join("Screenshot");

    if !screenshot_dir.exists() {
        panic!(
            "Screenshot directory not found at {:?}. Run: git submodule update --init",
            screenshot_dir
        );
    }

    let controller = Controller::new_dbg(screenshot_dir.to_str().unwrap());

    match controller {
        Ok(_) => println!("  PASS: DbgController creation"),
        Err(e) => {
            panic!("Failed to create dbg controller: {}", e);
        }
    }
}

#[test]
fn test_ios_management() {
    println!("\n=== test_ios_management ===");

    let _ = init_test_env();

    let controller = Controller::new_ios(
        "",
        maa_framework::IosScreencapMethod::DEFAULT,
        maa_framework::IosConnectionMethod::Auto,
        &serde_json::json!({}),
    );
    assert!(
        matches!(controller, Err(maa_framework::MaaError::InvalidArgument(_))),
        "empty UDID should be rejected"
    );

    let server = XdbFakeServer::start();

    let devices = Toolkit::find_ios_devices_with_options(
        maa_framework::IosConnectionMethod::Auto,
        &serde_json::json!({"timeout_ms": 0, "server_port": server.port}),
        None,
    )
    .expect("iOS discovery should succeed");
    let udids: Vec<_> = devices.iter().map(|device| device.udid.as_str()).collect();
    assert_eq!(udids, ["mock-iphone"]);
    assert_eq!(devices[0].state, "paired");
    assert_eq!(devices[0].connections[0]["address"], "127.0.0.2");

    let cancelled = AtomicBool::new(true);
    let cancelled_devices = Toolkit::find_ios_devices_with_options(
        maa_framework::IosConnectionMethod::Auto,
        &serde_json::json!({"server_port": server.port}),
        Some(&cancelled),
    );
    assert!(
        matches!(
            cancelled_devices,
            Err(maa_framework::MaaError::IosDiscoveryFailed { .. })
        ),
        "cancelled iOS discovery should fail"
    );

    let controller = Controller::new_ios(
        "mock-iphone",
        maa_framework::IosScreencapMethod::DEFAULT,
        maa_framework::IosConnectionMethod::Auto,
        &serde_json::json!({"server_port": server.port, "wifi_address": "auto"}),
    )
    .expect("iOS controller should be created");
    let connection = controller.post_connection().expect("post_connection");
    assert!(
        controller.wait(connection).succeeded(),
        "iOS controller should connect"
    );
    let screencap = controller.post_screencap().expect("post_screencap");
    assert!(
        controller.wait(screencap).succeeded(),
        "iOS screencap should succeed"
    );

    println!("  PASS: iOS management");
}

#[test]
fn test_controller_connection() {
    println!("\n=== test_controller_connection ===");

    let _ = init_test_env();

    let test_res_dir = get_test_resources_dir();
    let screenshot_dir = test_res_dir.join("Screenshot");

    if !screenshot_dir.exists() {
        panic!(
            "Screenshot directory not found at {:?}. Run: git submodule update --init",
            screenshot_dir
        );
    }

    let controller = match Controller::new_dbg(screenshot_dir.to_str().unwrap()) {
        Ok(c) => c,
        Err(e) => panic!("Failed to create dbg controller: {}", e),
    };

    // Test connection
    let conn_id = controller
        .post_connection()
        .expect("Failed to post connection");
    let status = controller.wait(conn_id);
    println!("  connection status: {:?}", status);
    println!("  connected: {}", controller.connected());

    // Test UUID
    let uuid = controller.uuid();
    println!("  uuid: {:?}", uuid);

    let info = controller.info().expect("controller info should succeed");
    println!("  info: {:?}", info);
    assert_eq!(
        info.get("type").and_then(|v| v.as_str()),
        Some("dbg"),
        "dbg controller type should be 'dbg'"
    );

    println!("  PASS: controller connection");
}

#[test]
fn test_controller_screenshot_target_expand() {
    init_test_env().unwrap();

    let mut image = maa_framework::buffer::MaaImageBuffer::new().unwrap();
    image
        .set_raw_data(&vec![0; 320 * 180 * 3], 320, 180, 16)
        .unwrap();
    let controller = Controller::new_custom(MyController {
        count: Arc::new(AtomicUsize::new(0)),
        image: image.to_vec().unwrap(),
    })
    .unwrap();
    assert!(
        controller
            .wait(controller.post_connection().unwrap())
            .succeeded()
    );

    let capture_size = || {
        assert!(
            controller
                .wait(controller.post_screencap().unwrap())
                .succeeded()
        );
        let image = controller.cached_image().unwrap();
        (image.width(), image.height())
    };

    controller.set_screenshot_target_long_side(160).unwrap();
    for (reference, expected) in [
        ((160, 90), (160, 90)),
        ((100, 100), (178, 100)),
        ((400, 100), (400, 225)),
    ] {
        controller
            .set_screenshot_target_expand(reference.0, reference.1)
            .unwrap();
        assert_eq!(capture_size(), expected);
    }

    controller.set_screenshot_target_expand(100, 100).unwrap();
    for (width, height) in [(0, 100), (100, 0), (-1, 100), (100, -1)] {
        assert!(
            controller
                .set_screenshot_target_expand(width, height)
                .is_err()
        );
    }
    assert_eq!(capture_size(), (178, 100));

    controller.set_screenshot_use_raw_size(true).unwrap();
    assert_eq!(capture_size(), (320, 180));
    controller.set_screenshot_use_raw_size(false).unwrap();
    assert_eq!(capture_size(), (178, 100));

    controller.set_screenshot_target_long_side(160).unwrap();
    assert_eq!(capture_size(), (160, 90));
    controller.set_screenshot_target_expand(100, 100).unwrap();
    controller.set_screenshot_target_short_side(90).unwrap();
    assert_eq!(capture_size(), (160, 90));
}

#[test]
fn test_resource_wechat_ocr_config() {
    init_test_env().unwrap();
    let resource = Resource::new().unwrap();
    let cwd = std::env::current_dir().unwrap().canonicalize().unwrap();
    for config in [
        serde_json::json!({"runtime_dir": cwd}),
        serde_json::json!({"sdk_path": "relative.dll", "runtime_dir": "relative", "ocr_path": "relative.exe"}),
        serde_json::json!({
            "sdk_path": "/test/WeChatOCR.dll",
            "runtime_dir": "/test/runtime",
            "ocr_path": "/test/runtime/WeChatOCR.exe",
        }),
    ] {
        assert!(
            resource.configure_wechat_ocr(&config).is_err(),
            "{config} MUST be rejected"
        );
    }
}

#[test]
fn test_resource_load_detail() {
    use maa_framework::notification::ResourceLoadingDetail;

    init_test_env().unwrap();
    let bundle = std::env::temp_dir().join(format!("maa_load_detail_{}", std::process::id()));
    std::fs::create_dir_all(bundle.join("pipeline")).unwrap();
    std::fs::write(
        bundle.join("pipeline").join("nodes.json"),
        r#"{"Entry": {}}"#,
    )
    .unwrap();

    let resource = Resource::new().unwrap();
    let snapshots = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (sink_resource, sink_snapshots) = (resource.clone(), snapshots.clone());
    resource
        .add_sink(move |msg, details| {
            if msg.ends_with(".Succeeded") || msg.ends_with(".Failed") {
                let event: ResourceLoadingDetail = serde_json::from_str(details).unwrap();
                let snapshot = sink_resource.get_load_detail(event.res_id).unwrap();
                sink_snapshots.lock().unwrap().push((event, snapshot));
            }
        })
        .unwrap();

    let missing = resource
        .post_pipeline(bundle.join("missing.json").to_str().unwrap())
        .unwrap();
    assert!(missing.wait().failed());
    let first = resource.get_load_detail(missing.id).unwrap().unwrap();
    assert_eq!(first.errors.as_ref().unwrap()[0].code, "path_not_found");

    let success = resource.post_bundle(bundle.to_str().unwrap()).unwrap();
    assert!(success.wait().succeeded());
    let detail = resource.get_load_detail(success.id).unwrap().unwrap();
    assert_eq!(detail.errors, Some(Vec::new()));
    assert_eq!(detail.status, Some(maa_framework::MaaStatus::SUCCEEDED));
    assert_eq!(resource.get_load_detail(missing.id).unwrap(), Some(first));

    resource.clear_sinks();
    let snapshots = snapshots.lock().unwrap();
    assert_eq!(snapshots.len(), 2);
    for (event, snapshot) in snapshots.iter() {
        assert_eq!(Some(event), snapshot.as_ref());
    }
    assert!(resource.get_load_detail(0).unwrap().is_none());
    resource.clear().unwrap();
    assert!(resource.get_load_detail(missing.id).unwrap().is_none());
    let _ = std::fs::remove_dir_all(bundle);
}

struct PanicController;

impl CustomControllerCallback for PanicController {
    fn connect(&self) -> bool {
        true
    }

    fn screencap(&self) -> Option<Vec<u8>> {
        panic!("expected screencap panic");
    }
}

#[test]
fn test_custom_callback_lifetime_through_recording_and_rebinding() {
    use std::sync::Arc;
    struct Probe {
        _lifetime: Arc<()>,
    }
    impl CustomControllerCallback for Probe {
        fn connect(&self) -> bool {
            true
        }
        fn request_uuid(&self) -> Option<String> {
            Some("recorded".to_owned())
        }
    }
    let lifetime = Arc::new(());
    let inner = Controller::new_custom(Probe {
        _lifetime: lifetime.clone(),
    })
    .unwrap();
    let path = std::env::temp_dir().join(format!("maa-rs-record-{}.jsonl", std::process::id()));
    let record = Controller::new_record(&inner, path.to_str().unwrap()).unwrap();
    let tasker = Tasker::new().unwrap();
    tasker.bind_controller(&record).unwrap();
    let view = tasker.controller().unwrap();
    assert!(record.wait(record.post_connection().unwrap()).succeeded());
    drop(record);
    drop(inner);
    let replacement = Controller::new_custom(Probe {
        _lifetime: Arc::new(()),
    })
    .unwrap();
    tasker.bind_controller(&replacement).unwrap();
    assert_eq!(Arc::strong_count(&lifetime), 2);
    assert!(view.connected());
    assert_eq!(view.uuid().unwrap(), "recorded");
    drop(view);
    assert_eq!(Arc::strong_count(&lifetime), 1);
    let _ = std::fs::remove_file(path);
}

#[test]
fn test_custom_controller_library_invalid_path() {
    let config = serde_json::Map::new();
    // Neither path can identify a native library.
    assert!(matches!(
        unsafe { Controller::new_custom_from_library("bad\0path", &config) },
        Err(maa_framework::MaaError::NulError(_))
    ));
    assert!(unsafe { Controller::new_custom_from_library("", &config) }.is_err());
}

#[test]
fn test_custom_controller_screencap_failure() {
    init_test_env().unwrap();

    let invalid = Controller::new_custom(MyController {
        count: Arc::new(AtomicUsize::new(0)),
        image: b"not an image".to_vec(),
    })
    .unwrap();
    assert!(invalid.wait(invalid.post_connection().unwrap()).succeeded());
    assert!(!invalid.wait(invalid.post_screencap().unwrap()).succeeded());

    let panicking = Controller::new_custom(PanicController).unwrap();
    assert!(
        panicking
            .wait(panicking.post_connection().unwrap())
            .succeeded()
    );
    assert!(
        !panicking
            .wait(panicking.post_screencap().unwrap())
            .succeeded()
    );
}

#[derive(Default)]
struct Signal(std::sync::Mutex<bool>, std::sync::Condvar);

impl Signal {
    fn set(&self) {
        *self.0.lock().unwrap() = true;
        self.1.notify_all();
    }

    fn clear(&self) {
        *self.0.lock().unwrap() = false;
    }

    fn is_set(&self) -> bool {
        *self.0.lock().unwrap()
    }

    fn wait(&self, timeout: std::time::Duration) -> bool {
        let guard = self.0.lock().unwrap();
        *self
            .1
            .wait_timeout_while(guard, timeout, |set| !*set)
            .unwrap()
            .0
    }
}

#[derive(Default)]
struct ClearCacheState {
    entered: std::collections::HashMap<&'static str, Signal>,
    release: std::collections::HashMap<&'static str, Signal>,
    calls: std::sync::Mutex<Vec<String>>,
    errors: std::sync::Mutex<Vec<String>>,
    nested_task_ids: std::sync::Mutex<std::collections::HashMap<String, i64>>,
}

fn record_errors(state: &ClearCacheState, check: impl FnOnce() -> Result<(), String>) -> bool {
    check()
        .map_err(|error| state.errors.lock().unwrap().push(error))
        .is_ok()
}

#[test]
fn test_tasker_clear_cache() {
    use maa_framework::common::{MaaStatus, Rect};
    use maa_framework::custom::{FnAction, FnRecognition};
    use std::time::Duration;

    init_test_env().unwrap();
    let mut state = ClearCacheState::default();
    for name in ["Gate", "Pending"] {
        state.entered.insert(name, Signal::default());
        state.release.insert(name, Signal::default());
    }
    let state = Arc::new(state);
    let context_tasker =
        |context: &Context| unsafe { Tasker::from_raw(context.tasker_handle(), false) }.unwrap();

    let bundle = std::env::temp_dir().join(format!("maa_clear_cache_{}", std::process::id()));
    std::fs::create_dir_all(bundle.join("pipeline")).unwrap();
    std::fs::write(bundle.join("pipeline").join("empty.json"), "{}").unwrap();
    let resource = Resource::new().unwrap();
    resource.use_cpu().unwrap();
    assert!(
        resource
            .post_bundle(bundle.to_str().unwrap())
            .unwrap()
            .wait()
            .succeeded()
    );

    let s = state.clone();
    let gate = FnAction::new(move |_: &Context, args| {
        s.entered[args.node_name].set();
        s.release[args.node_name].wait(Duration::from_secs(10))
    });
    let s = state.clone();
    let finish = FnAction::new(move |context: &Context, _| {
        s.calls.lock().unwrap().push("action".to_string());
        context
            .get_task_job()
            .get(false)
            .unwrap()
            .is_some_and(|detail| detail.status.running())
    });
    let s = state.clone();
    let clear_subtask = FnAction::new(move |context: &Context, _| {
        record_errors(&s, || {
            let tasker = context_tasker(context);
            tasker.clear_cache().map_err(|e| e.to_string())?;
            let task_id = s.nested_task_ids.lock().unwrap()["NestedTask"];
            let detail = tasker
                .get_task_detail(task_id)
                .unwrap()
                .ok_or("no subtask")?;
            (detail.status.running()
                && detail.entry == "NestedTask"
                && detail.node_id_list.is_empty())
            .then_some(())
            .ok_or_else(|| format!("subtask after clear: {detail:?}"))
        })
    });
    let s = state.clone();
    let clear = FnRecognition::new(move |context: &Context, args| {
        let ok = record_errors(&s, || {
            let tasker = context_tasker(context);
            tasker.clear_cache().map_err(|e| e.to_string())?;
            let detail = tasker
                .get_task_detail(args.task_id)
                .unwrap()
                .ok_or("no task")?;
            if !(detail.status.running()
                && detail.entry == "Entry"
                && detail.node_id_list.is_empty())
            {
                return Err(format!("task after clear: {detail:?}"));
            }
            let nested = context
                .clone_context()
                .unwrap()
                .run_recognition("Nested", "{}", args.image)
                .unwrap();
            if !tasker
                .get_recognition_detail(nested)
                .unwrap()
                .is_some_and(|d| d.hit)
            {
                return Err("nested recognition missed".to_string());
            }
            let subtask = context.run_task("NestedTask", "{}").unwrap();
            if !tasker
                .get_task_detail(subtask)
                .unwrap()
                .is_some_and(|d| d.status.succeeded())
            {
                return Err("nested task failed".to_string());
            }
            tasker.clear_cache().map_err(|e| e.to_string())?;
            for (name, task_id) in s.nested_task_ids.lock().unwrap().iter() {
                if tasker.get_task_detail(*task_id).unwrap().is_some() {
                    return Err(format!("{name} detail leaked"));
                }
            }
            Ok(())
        });
        if ok {
            s.calls.lock().unwrap().push("clear".to_string());
        }
        None
    });
    let s = state.clone();
    let hit = FnRecognition::new(move |_: &Context, args| {
        s.calls.lock().unwrap().push(args.node_name.to_string());
        Some((
            Rect {
                x: 0,
                y: 0,
                width: 1,
                height: 1,
            },
            String::new(),
        ))
    });
    resource
        .register_custom_action("Gate", Box::new(gate))
        .unwrap();
    resource
        .register_custom_action("Finish", Box::new(finish))
        .unwrap();
    resource
        .register_custom_action("ClearSubtask", Box::new(clear_subtask))
        .unwrap();
    resource
        .register_custom_recognition("Clear", Box::new(clear))
        .unwrap();
    resource
        .register_custom_recognition("Hit", Box::new(hit))
        .unwrap();

    let mut image = maa_framework::buffer::MaaImageBuffer::new().unwrap();
    image.set_raw_data(&[0; 32 * 32 * 3], 32, 32, 16).unwrap();
    let controller = Controller::new_custom(MyController {
        count: Arc::new(AtomicUsize::new(0)),
        image: image.to_vec().unwrap(),
    })
    .unwrap();
    assert!(
        controller
            .wait(controller.post_connection().unwrap())
            .succeeded()
    );
    let tasker = Tasker::new().unwrap();
    tasker.bind(&resource, &controller).unwrap();
    let s = state.clone();
    tasker
        .add_context_sink(move |msg, details| {
            if msg == "Node.PipelineNode.Starting" || msg == "Node.RecognitionNode.Succeeded" {
                let details: serde_json::Value = serde_json::from_str(details).unwrap();
                let name = details["name"].as_str().unwrap_or_default();
                if name == "NestedTask" || name == "Nested" {
                    let task_id = details["task_id"].as_i64().unwrap();
                    s.nested_task_ids
                        .lock()
                        .unwrap()
                        .insert(name.to_string(), task_id);
                }
            }
        })
        .unwrap();

    let mut pipeline = serde_json::json!({
        "Finished": {},
        "Entry": {"next": ["Gate"]},
        "Gate": {"action": "Custom", "custom_action": "Gate", "next": ["Clear", "Hit"]},
        "Pending": {"action": "Custom", "custom_action": "Gate"},
        "Clear": {"recognition": "Custom", "custom_recognition": "Clear"},
        "Hit": {"recognition": "Custom", "custom_recognition": "Hit", "action": "Custom", "custom_action": "Finish"},
        "Nested": {"recognition": "Custom", "custom_recognition": "Hit"},
        "NestedTask": {"action": "Custom", "custom_action": "ClearSubtask"},
    });
    for node in pipeline.as_object_mut().unwrap().values_mut() {
        let node = node.as_object_mut().unwrap();
        for (key, value) in [
            ("pre_delay", 0),
            ("post_delay", 0),
            ("rate_limit", 0),
            ("timeout", 2000),
        ] {
            node.insert(key.to_string(), value.into());
        }
    }
    let pipeline_json = pipeline.to_string();

    let finished = tasker.post_task("Finished", &pipeline_json).unwrap();
    assert!(finished.wait().succeeded());
    let old_node_id = finished.get(false).unwrap().unwrap().node_id_list[0];
    let old_reco_id = tasker
        .get_node_detail(old_node_id)
        .unwrap()
        .unwrap()
        .reco_id;
    let running = tasker.post_task("Entry", &pipeline_json).unwrap();
    assert!(state.entered["Gate"].wait(Duration::from_secs(5)));
    let pending = tasker.post_task("Pending", &pipeline_json).unwrap();
    assert!(running.running() && pending.pending());
    assert!(!running.get(false).unwrap().unwrap().node_id_list.is_empty());

    let mut waiters = Vec::new();
    let mut start_waiter = |name: &'static str, job_id: i64| {
        let started = Arc::new(Signal::default());
        let done = Arc::new(Signal::default());
        let (tasker, started_in, done_in) = (tasker.clone(), started.clone(), done.clone());
        let handle = std::thread::spawn(move || {
            started_in.set();
            let status = unsafe { sys::MaaTaskerWait(tasker.raw(), job_id) };
            done_in.set();
            (name, status)
        });
        assert!(started.wait(Duration::from_secs(5)));
        assert!(
            !done.wait(Duration::from_millis(50)),
            "{name}: wait returned before the job ran"
        );
        waiters.push((handle, done.clone()));
        done
    };
    start_waiter("before_clear", running.id);

    for _ in 0..2 {
        tasker.clear_cache().unwrap();
        assert!(running.running(), "clear_cache invalidated the running job");
        assert!(pending.pending(), "clear_cache invalidated the queued job");
        for (job, entry) in [(&running, "Entry"), (&pending, "Pending")] {
            let detail = job.get(false).unwrap().unwrap();
            assert_eq!(detail.entry, entry);
            assert!(detail.node_id_list.is_empty());
        }
        assert!(finished.get(false).unwrap().is_none());
        assert!(tasker.get_node_detail(old_node_id).unwrap().is_none());
        assert!(
            tasker
                .get_recognition_detail(old_reco_id)
                .unwrap()
                .is_none()
        );
        assert!(tasker.get_latest_node("Finished").unwrap().is_none());
    }

    assert!(
        running
            .override_pipeline(r#"{"Hit": {"focus": "after-clear"}}"#)
            .unwrap()
    );
    assert!(
        pending
            .override_pipeline(r#"{"Pending": {"focus": "after-clear"}}"#)
            .unwrap()
    );
    start_waiter("after_clear", running.id);
    let pending_done = start_waiter("pending", pending.id);
    state.release["Gate"].set();
    assert!(state.entered["Pending"].wait(Duration::from_secs(5)));
    assert!(!pending_done.is_set());
    state.release["Pending"].set();
    for (handle, done) in waiters {
        assert!(done.wait(Duration::from_secs(5)), "wait did not finish");
        let (name, status) = handle.join().unwrap();
        assert_eq!(MaaStatus(status), MaaStatus::SUCCEEDED, "{name}");
    }
    assert!(running.succeeded() && pending.succeeded());
    assert!(
        state.errors.lock().unwrap().is_empty(),
        "{:?}",
        state.errors.lock().unwrap()
    );
    assert_eq!(
        *state.calls.lock().unwrap(),
        ["Nested", "clear", "Hit", "action"]
    );
    assert!(running.get(false).unwrap().unwrap().status.succeeded());
    assert!(pending.get(false).unwrap().unwrap().status.succeeded());

    tasker.clear_cache().unwrap();
    for job in [&running, &pending] {
        assert!(job.get(false).unwrap().is_none());
        assert_eq!(job.status(), MaaStatus::INVALID);
    }

    // post_stop cancels queued work without running its completion path.
    state.entered["Gate"].clear();
    state.release["Gate"].clear();
    pipeline["Gate"]["next"] = serde_json::json!([]);
    let pipeline_json = pipeline.to_string();
    let stopped = tasker.post_task("Gate", &pipeline_json).unwrap();
    assert!(state.entered["Gate"].wait(Duration::from_secs(5)));
    let cancelled = tasker.post_task("Pending", &pipeline_json).unwrap();
    let stop = tasker.post_stop().unwrap();
    state.release["Gate"].set();
    maa_framework::job::Job::for_tasker(&tasker, stop).wait();
    for job in [&stopped, &cancelled] {
        assert_eq!(job.wait(), MaaStatus::CANCELLED);
        assert!(job.cancelled() && job.done());
        assert!(!job.succeeded() && !job.failed());
        assert_eq!(
            job.get(false).unwrap().unwrap().status,
            MaaStatus::CANCELLED
        );
    }
    tasker.clear_cache().unwrap();
    assert!(
        cancelled.get(false).unwrap().is_none(),
        "cancelled pending details must be reclaimable"
    );
    let _ = std::fs::remove_dir_all(bundle);
}

#[test]
fn test_controller_screencap() {
    println!("\n=== test_controller_screencap ===");

    let _ = init_test_env();

    let test_res_dir = get_test_resources_dir();
    let screenshot_dir = test_res_dir.join("Screenshot");

    if !screenshot_dir.exists() {
        panic!(
            "Screenshot directory not found at {:?}. Run: git submodule update --init",
            screenshot_dir
        );
    }

    let controller = match Controller::new_dbg(screenshot_dir.to_str().unwrap()) {
        Ok(c) => c,
        Err(e) => panic!("Failed to create dbg controller: {}", e),
    };

    // Connect first
    let conn_id = controller
        .post_connection()
        .expect("Failed to post connection");
    controller.wait(conn_id);

    // Verify setting screenshot parameters
    controller
        .set_screenshot_target_long_side(1920)
        .expect("set_screenshot_target_long_side failed");
    controller
        .set_screenshot_target_short_side(1080)
        .expect("set_screenshot_target_short_side failed");
    controller
        .set_screenshot_use_raw_size(false)
        .expect("set_screenshot_use_raw_size failed");
    controller
        .set_screenshot_resize_method(3)
        .expect("set_screenshot_resize_method failed");
    println!("  screenshot options set: OK");

    // Test screencap
    let cap_id = controller
        .post_screencap()
        .expect("Failed to post screencap");
    let status = controller.wait(cap_id);
    println!("  screencap status: {:?}", status);

    // Test resolution
    let resolution = controller.resolution();
    println!("  resolution: {:?}", resolution);

    println!("  PASS: controller screencap");
}

#[test]
fn test_controller_sink_operations() {
    println!("\n=== test_controller_sink_operations ===");

    let test_res_dir = get_test_resources_dir();
    let screenshot_dir = test_res_dir.join("Screenshot");

    if !screenshot_dir.exists() {
        panic!(
            "Screenshot directory not found at {:?}. Run: git submodule update --init",
            screenshot_dir
        );
    }

    let controller = match Controller::new_dbg(screenshot_dir.to_str().unwrap()) {
        Ok(c) => c,
        Err(e) => panic!("Failed to create dbg controller: {}", e),
    };

    // Add sink
    let sink_id = controller
        .add_sink(|msg, details| {
            println!("  [ControllerSink] msg: {}, details: {}", msg, details);
        })
        .expect("Failed to add sink");
    println!("  sink_id: {:?}", sink_id);

    // Remove and clear
    controller.remove_sink(sink_id);
    let _ = controller.add_sink(|_, _| {});
    controller.clear_sinks();

    println!("  PASS: controller sink operations");
}

#[test]
fn test_controller_background_managed_keys() {
    println!("\n=== test_controller_background_managed_keys ===");

    let _ = init_test_env();

    let test_res_dir = get_test_resources_dir();
    let screenshot_dir = test_res_dir.join("Screenshot");

    if !screenshot_dir.exists() {
        panic!(
            "Screenshot directory not found at {:?}. Run: git submodule update --init",
            screenshot_dir
        );
    }

    // Test with DbgController (non-Win32, should fail)
    let controller = Controller::new_dbg(screenshot_dir.to_str().unwrap())
        .expect("Failed to create dbg controller");
    let result = controller.set_background_managed_keys(&[0x57, 0x41]);
    println!("  dbg_controller set_background_managed_keys: {:?}", result);
    assert!(
        result.is_err(),
        "DbgController should not support BackgroundManagedKeys"
    );

    // Test with Win32 controller if available
    if cfg!(all(target_os = "windows", feature = "win32")) {
        match Toolkit::find_desktop_windows() {
            Ok(desktop_windows) if !desktop_windows.is_empty() => {
                let mut win32_ctrl = None;
                for window in desktop_windows {
                    if let Ok(ctrl) = Controller::new_win32(
                        window.hwnd as *mut std::os::raw::c_void,
                        maa_framework::sys::MaaWin32ScreencapMethod_GDI
                            as maa_framework::sys::MaaWin32ScreencapMethod,
                        maa_framework::sys::MaaWin32InputMethod_Seize
                            as maa_framework::sys::MaaWin32InputMethod,
                        maa_framework::sys::MaaWin32InputMethod_Seize
                            as maa_framework::sys::MaaWin32InputMethod,
                    ) {
                        win32_ctrl = Some(ctrl);
                        break;
                    }
                }

                if let Some(ctrl) = win32_ctrl {
                    // Set option before connection (should succeed)
                    let ret = ctrl.set_background_managed_keys(&[0x57, 0x41]);
                    println!(
                        "  win32_controller set_background_managed_keys (before connection): {:?}",
                        ret
                    );
                    assert!(
                        ret.is_ok(),
                        "Win32Controller should support BackgroundManagedKeys before connection"
                    );

                    // After connection, setting non-empty array should succeed
                    let conn_id = ctrl.post_connection().expect("Failed to post connection");
                    ctrl.wait(conn_id);
                    let ret_post = ctrl.set_background_managed_keys(&[0x57, 0x41]);
                    println!(
                        "  win32_controller set_background_managed_keys (after connection): {:?}",
                        ret_post
                    );
                    assert!(
                        ret_post.is_ok(),
                        "Win32Controller should support BackgroundManagedKeys after connection"
                    );

                    // Empty array should clear managed keys
                    let ret_clear = ctrl.set_background_managed_keys(&[]);
                    println!(
                        "  win32_controller set_background_managed_keys (clear with empty): {:?}",
                        ret_clear
                    );
                    assert!(
                        ret_clear.is_ok(),
                        "Win32Controller should support clearing BackgroundManagedKeys with empty array"
                    );
                } else {
                    println!("  SKIP: failed to create Win32 controller");
                }
            }
            _ => {
                println!("  SKIP: no desktop windows found for Win32 test");
            }
        }
    } else {
        println!("  SKIP: Win32 test requires Windows target with win32 feature");
    }

    println!("  PASS: background managed keys API");
}

// ============================================================================
// Tasker API Tests
// ============================================================================

#[test]
fn test_tasker_global_options() {
    println!("\n=== test_tasker_global_options ===");

    // Test global options (static methods equivalent)
    maa_framework::set_save_draw(true).expect("Failed to set save_draw");
    maa_framework::set_stdout_level(sys::MaaLoggingLevelEnum_MaaLoggingLevel_All as i32)
        .expect("Failed to set stdout level");
    maa_framework::configure_logging(".").expect("Failed to configure logging");
    maa_framework::set_debug_mode(true).expect("Failed to set debug mode");
    maa_framework::set_save_on_error(true).expect("Failed to set save on error");
    maa_framework::set_draw_quality(85).expect("Failed to set draw quality");
    maa_framework::set_reco_image_cache_limit(4096).expect("Failed to set reco cache limit");

    println!("  PASS: global options");
}

#[test]
fn test_tasker_direct_job_results() {
    init_test_env().unwrap();
    let tasker = Tasker::new().unwrap();
    let resource = Resource::new().unwrap();
    tasker.bind_resource(&resource).unwrap();

    let mut image = maa_framework::buffer::MaaImageBuffer::new().unwrap();
    image.set(&[0; 32 * 24 * 3], 32, 24).unwrap();
    let recognition = tasker.post_recognition("DirectHit", "{}", &image).unwrap();
    let hit = recognition.get(true).unwrap().unwrap();
    assert!(hit.hit);

    let action = tasker
        .post_action("DoNothing", "{}", &hit.box_rect, "{}")
        .unwrap();
    assert!(action.wait().succeeded());
    assert!(action.get(false).unwrap().unwrap().success);
}

#[test]
fn test_tasker_api() {
    println!("\n=== test_tasker_api ===");

    let _ = init_test_env();

    // Create tasker
    let tasker = Tasker::new().expect("Failed to create tasker");
    println!("  tasker created");

    // Create resource
    let resource = Resource::new().expect("Failed to create resource");

    // Load test resources
    let test_res_dir = get_test_resources_dir();
    let resource_path = test_res_dir.join("resource");
    assert!(
        resource_path.exists(),
        "Test resources MUST exist at {:?}. Run: git submodule update --init",
        resource_path
    );

    let job = resource
        .post_bundle(resource_path.to_str().unwrap())
        .expect("post_bundle MUST succeed");
    let status = job.wait();
    assert!(status.succeeded(), "Resource loading failed");

    // Register custom components
    resource
        .register_custom_recognition("MyRec", Box::new(MyRecognition))
        .expect("Failed to register MyRec");
    resource
        .register_custom_action("MyAct", Box::new(MyAction))
        .expect("Failed to register MyAct");

    // Create controller (Use MyController for reliable testing without external DLLs)
    let count = Arc::new(AtomicUsize::new(0));
    let my_ctrl = MyController::new(count.clone());
    let controller = Controller::new_custom(my_ctrl).expect("Failed to create custom controller");

    // Connect
    let conn_id = controller.post_connection().unwrap();
    controller.wait(conn_id);

    // Bind
    tasker
        .bind_resource(&resource)
        .expect("Failed to bind resource");
    tasker
        .bind_controller(&controller)
        .expect("Failed to bind controller");

    println!("  inited: {}", tasker.inited());

    // Execute Task to trigger callbacks
    let ppover = r#"{
        "Entry": {"next": "Rec"},
        "Rec": {
            "recognition": "Custom",
            "custom_recognition": "MyRec",
            "action": "Custom",
            "custom_action": "MyAct",
            "custom_action_param": "Test111222333",
            "index": -1
        }
    }"#;
    // Post task
    let task_job = tasker
        .post_task("Entry", ppover)
        .expect("Failed to post task");

    // Verify task execution status and detailed results
    let status = task_job.wait();
    assert!(status.succeeded(), "Task execution failed");
    println!("  task status: {:?}", status);

    // Validate the complete task detail structure, including nodes, recognitions, and actions
    let detail = task_job
        .get(false)
        .expect("Should get details")
        .expect("Detail should be Some");
    println!("  task detail entry: {}", detail.entry);
    println!("  task detail status: {:?}", detail.status);
    println!("  nodes count: {}", detail.nodes.len());

    assert!(!detail.nodes.is_empty(), "Task should execute nodes");

    for node_opt in &detail.nodes {
        let node_detail = node_opt.as_ref().expect("Node detail should exist");

        println!(
            "    Node: {} (id: not exposed), completed: {}, reco_id: {}, act_id: {}",
            node_detail.node_name, node_detail.completed, node_detail.reco_id, node_detail.act_id
        );

        // Verify Recognition Detail
        if let Some(reco_detail) = &node_detail.recognition {
            println!(
                "      Reco: {} (algo: {:?}, hit: {})",
                reco_detail.node_name, reco_detail.algorithm, reco_detail.hit
            );
        }

        // Verify Action Detail
        if let Some(act_detail) = &node_detail.action {
            println!(
                "      Action: {} (method: {:?}, success: {})",
                act_detail.node_name, act_detail.action, act_detail.success
            );
        }
    }

    assert!(
        ANALYZED.load(Ordering::SeqCst),
        "MyRecognition.analyze should be called"
    );
    assert!(
        RUNNED.load(Ordering::SeqCst),
        "MyAction.run should be called"
    );

    // index picks from the custom recognition's own result order
    let rec_reco_id = detail
        .nodes
        .iter()
        .flatten()
        .find(|node| node.node_name == "Rec")
        .expect("Rec node should be executed")
        .reco_id;
    let multi_detail = tasker
        .get_recognition_detail(rec_reco_id)
        .expect("get_recognition_detail should not error")
        .expect("get_recognition_detail should return value");
    assert!(multi_detail.hit, "multi result recognition should hit");
    assert_eq!(
        multi_detail.detail["all"].as_array().map(Vec::len),
        Some(2),
        "all should have 2 results"
    );
    assert_eq!(
        multi_detail.detail["filtered"].as_array().map(Vec::len),
        Some(2),
        "filtered should have 2 results"
    );
    assert_eq!(
        multi_detail.detail["best"]["box"],
        serde_json::json!([21, 24, 25, 34]),
        "index -1 should select the last result"
    );
    assert_eq!(
        multi_detail.detail["best"]["detail"],
        serde_json::json!({"message": "second"}),
        "per result detail should be kept"
    );
    println!("  multi results: {}", multi_detail.detail["filtered"]);

    // Test clear_cache
    tasker.clear_cache().expect("Failed to clear cache");

    // Test override_pipeline (via job object)
    let override_result = task_job
        .override_pipeline(r#"{"Entry": {"next": []}}"#)
        .expect("Failed to override pipeline");
    println!("  task_job.override_pipeline result: {}", override_result);

    println!("  PASS: tasker api (STRICT)");
}

#[test]
fn test_tasker_sink_operations() {
    println!("\n=== test_tasker_sink_operations ===");

    use maa_framework::event_sink::EventSink;
    use maa_framework::notification::MaaEvent;

    struct TestSink;
    impl EventSink for TestSink {
        fn on_event(&self, _handle: maa_framework::common::MaaId, event: &MaaEvent) {
            println!("  [ContextEventSink] event: {:?}", event);
        }
    }

    let tasker = Tasker::new().expect("Failed to create tasker");

    // Add tasker sink
    let tasker_sink_id = tasker
        .add_sink(|msg, details| {
            println!("  [TaskerSink] msg: {}, details: {}", msg, details);
        })
        .expect("Failed to add tasker sink");

    // Add context sink
    let context_sink_id = tasker
        .add_context_sink(|msg, details| {
            println!("  [ContextSink] msg: {}, details: {}", msg, details);
        })
        .expect("Failed to add context sink");

    // Add typed context event sink
    let typed_sink_id = tasker
        .add_context_event_sink(Box::new(TestSink))
        .expect("Failed to add context event sink");

    println!(
        "  tasker_sink_id: {:?}, context_sink_id: {:?}, typed_sink_id: {:?}",
        tasker_sink_id, context_sink_id, typed_sink_id
    );

    // Remove sinks
    tasker.remove_sink(tasker_sink_id);
    tasker.remove_context_sink(context_sink_id);
    tasker.remove_context_sink(typed_sink_id);

    // Clear sinks
    let _ = tasker.add_sink(|_, _| {});
    let _ = tasker.add_context_sink(|_, _| {});
    tasker.clear_sinks();
    tasker.clear_context_sinks();

    println!("  PASS: tasker sink operations");
}

#[test]
fn test_tasker_context_sinks_survive_tasker_sink_removal() {
    let tasker = Tasker::new().unwrap();
    let probe = Arc::new(());
    let sink = || {
        let held = probe.clone();
        move |_: &str, _: &str| {
            let _ = Arc::strong_count(&held);
        }
    };

    tasker.add_sink(sink()).unwrap();
    tasker.add_context_sink(sink()).unwrap();
    tasker.clear_sinks();
    assert_eq!(Arc::strong_count(&probe), 2);
    tasker.clear_context_sinks();
    assert_eq!(Arc::strong_count(&probe), 1);

    let id = tasker.add_context_sink(sink()).unwrap();
    tasker.remove_sink(id);
    assert_eq!(Arc::strong_count(&probe), 2);
    tasker.remove_context_sink(id);
    assert_eq!(Arc::strong_count(&probe), 1);

    tasker.add_sink(sink()).unwrap();
    tasker.add_context_sink(sink()).unwrap();
    drop(tasker);
    assert_eq!(Arc::strong_count(&probe), 1);
}

#[test]
fn test_tasker_state_queries() {
    println!("\n=== test_tasker_state_queries ===");

    let tasker = Tasker::new().expect("Failed to create tasker");

    println!("  running: {}", tasker.running());
    println!("  stopping: {}", tasker.stopping());

    // Test clear cache
    tasker.clear_cache().expect("Failed to clear cache");

    println!("  PASS: tasker state queries");
}

// ============================================================================
// CustomController Tests
// ============================================================================

#[test]
fn test_custom_controller_operations() {
    println!("\n=== test_custom_controller_operations ===");

    let count = Arc::new(AtomicUsize::new(0));
    let my_ctrl = MyController::new(count.clone());

    let controller = Controller::new_custom(my_ctrl).expect("Failed to create custom controller");

    // Test connection
    let conn_id = controller
        .post_connection()
        .expect("Failed to post connection");
    let status = controller.wait(conn_id);
    println!("  connection status: {:?}", status);

    // Test UUID
    let uuid = controller.uuid();
    println!("  uuid: {:?}", uuid);

    // Test various operations - wait for each to complete
    if let Ok(id) = controller.post_click(100, 200) {
        controller.wait(id);
    }
    if let Ok(id) = controller.post_swipe(100, 200, 300, 400, 200) {
        controller.wait(id);
    }
    if let Ok(id) = controller.post_touch_down(1, 100, 100, 0) {
        controller.wait(id);
    }
    if let Ok(id) = controller.post_touch_move(1, 200, 200, 0) {
        controller.wait(id);
    }
    if let Ok(id) = controller.post_touch_up(1) {
        controller.wait(id);
    }
    if let Ok(id) = controller.post_click_key(32) {
        controller.wait(id);
    }
    if let Ok(id) = controller.post_input_text("Hello World!") {
        controller.wait(id);
    }

    // Verify callbacks are executed
    let executed_count = count.load(Ordering::SeqCst);
    println!("  total callbacks executed: {}", executed_count);
    assert!(
        executed_count > 0,
        "Custom controller callbacks executed: {}",
        executed_count
    );

    println!("  PASS: custom controller operations");
}

#[cfg(all(target_os = "windows", feature = "win32"))]
#[test]
fn test_win32_relative_move() {
    use std::os::raw::c_void;

    println!("\n=== test_win32_relative_move ===");

    let desktop_windows = match Toolkit::find_desktop_windows() {
        Ok(windows) => windows,
        Err(e) => {
            println!("  SKIP: failed to enumerate desktop windows ({:?})", e);
            return;
        }
    };

    if desktop_windows.is_empty() {
        println!("  SKIP: no desktop windows found");
        return;
    }

    let mut preferred_windows = desktop_windows;
    preferred_windows.sort_by_key(|window| window.window_name.is_empty());

    let mut target_window_name = None;
    let mut ret = false;

    for window in preferred_windows {
        let controller = match Controller::new_win32(
            window.hwnd as *mut c_void,
            sys::MaaWin32ScreencapMethod_GDI as sys::MaaWin32ScreencapMethod,
            sys::MaaWin32InputMethod_Seize as sys::MaaWin32InputMethod,
            sys::MaaWin32InputMethod_Seize as sys::MaaWin32InputMethod,
        ) {
            Ok(ctrl) => ctrl,
            Err(_) => continue,
        };

        let current_ret = controller
            .post_connection()
            .map(|id| controller.wait(id).succeeded())
            .unwrap_or(false)
            && controller
                .post_relative_move(0, 0)
                .map(|id| controller.wait(id).succeeded())
                .unwrap_or(false);

        let window_name = if window.window_name.is_empty() {
            "(no name)".to_string()
        } else if window.window_name.len() > 30 {
            window.window_name[..30].to_string()
        } else {
            window.window_name.clone()
        };

        println!("  try target window: {} -> {}", window_name, current_ret);

        if current_ret {
            target_window_name = Some(window_name);
            ret = true;
            break;
        }
    }

    println!(
        "  target window: {}",
        target_window_name.as_deref().unwrap_or("(none)")
    );
    println!("  ret: {}", ret);
    assert!(ret, "win32 relative_move should succeed with Seize input");
    println!("  PASS: win32 relative_move");
}

#[cfg(not(all(target_os = "windows", feature = "win32")))]
#[test]
fn test_win32_relative_move() {
    println!("\n=== test_win32_relative_move ===");
    println!("  SKIP: requires Windows target with win32 feature");
}

// ============================================================================
// Toolkit Tests
// ============================================================================

#[test]
fn test_toolkit_find_devices() {
    println!("\n=== test_toolkit_find_devices ===");

    let _ = init_test_env();

    // Find ADB devices - may return empty or error, both are acceptable
    match Toolkit::find_adb_devices() {
        Ok(devices) => println!("  adb devices: {}", devices.len()),
        Err(e) => println!("  adb devices: error ({:?})", e),
    }

    // Find desktop windows - may not be implemented on all platforms
    // CI environments often don't have a desktop, so we just verify no crash
    match Toolkit::find_desktop_windows() {
        Ok(list) => {
            println!("  desktop windows: {}", list.len());
            for win in list.iter().take(3) {
                let name = if win.window_name.len() > 30 {
                    &win.window_name[..30]
                } else {
                    &win.window_name
                };
                println!("    - {}", name);
            }
        }
        Err(e) => {
            // Not implemented or no access to desktop - acceptable in CI
            println!("  desktop windows: unavailable ({:?})", e);
        }
    }

    println!("  PASS: toolkit API calls completed without crash");
}

// ============================================================================
// Version Test
// ============================================================================

#[test]
fn test_maa_version() {
    println!("\n=== test_maa_version ===");

    let version = maa_framework::maa_version();
    println!("  MaaFw Version: {}", version);
    assert!(!version.is_empty(), "Version should not be empty");

    println!("  PASS: version");
}

// ============================================================================
// Native Controller Integration Test
// ============================================================================

/// Test Tasker with native DbgController to verify C++ integration.
///
/// This complements test_tasker_api (which uses CustomController) by testing
/// the path where Rust drives a C++ native controller component.
#[test]
fn test_tasker_with_native_dbg_controller() {
    println!("\n=== test_tasker_with_native_dbg_controller ===");

    let _ = init_test_env();

    let test_res_dir = get_test_resources_dir();
    let screenshot_dir = test_res_dir.join("Screenshot");
    let resource_path = test_res_dir.join("resource");
    assert!(
        screenshot_dir.exists(),
        "Screenshot dir MUST exist at {:?}",
        screenshot_dir
    );

    // Create native DbgController
    let controller = match Controller::new_dbg(screenshot_dir.to_str().unwrap()) {
        Ok(c) => c,
        Err(e) => panic!("Failed to create native dbg controller: {}", e),
    };

    // Connect
    let conn_id = controller.post_connection().unwrap();
    let conn_status = controller.wait(conn_id);
    assert!(conn_status.succeeded(), "DbgController connection failed");
    println!("  DbgController connected");

    // Prepare Resource
    let resource = Resource::new().unwrap();
    let res_job = resource
        .post_bundle(resource_path.to_str().unwrap())
        .expect("post_bundle MUST succeed");
    let res_status = res_job.wait();
    assert!(res_status.succeeded(), "Resource loading failed");

    // Create and bind Tasker
    let tasker = Tasker::new().unwrap();
    tasker.bind_resource(&resource).unwrap();
    tasker.bind_controller(&controller).unwrap();

    assert!(tasker.inited(), "Tasker must be initialized");
    println!("  Tasker initialized with native DbgController");

    // DirectHit must resolve explicit coordinates without a cached screenshot.
    let ppover = r#"{"TestEntry": {"recognition": "DirectHit", "action": "Click", "target": [10, 10, 20, 20]}}"#;
    let job = tasker.post_task("TestEntry", ppover).unwrap();
    let status = job.wait();

    println!("  Task status: {:?}", status);
    assert!(
        status.succeeded(),
        "Task with native DbgController should succeed"
    );

    println!("  PASS: tasker with native DbgController");
}

// ============================================================================
// Buffer API Tests
// ============================================================================

#[test]
fn test_buffer_api() {
    println!("\n=== test_buffer_api ===");

    let mut buf = maa_framework::buffer::MaaImageBuffer::new().expect("Failed to create buffer");

    let width = 200;
    let height = 100;
    let channels = 3;
    let data = vec![128u8; (width * height * channels) as usize];

    // set expects BGR/RGB? CV_8UC3 (16).
    buf.set_raw_data(&data, width as i32, height as i32, 16)
        .expect("set_raw_data failed");

    // Resize: width=50, height=0 (auto)
    buf.resize(50, 0).expect("resize failed");

    let resized_width = buf.width();
    let resized_height = buf.height();

    println!("  resized shape: ({}, {})", resized_width, resized_height);
    assert_eq!(resized_width, 50, "width should be 50");
    assert_eq!(resized_height, 25, "height should keep aspect ratio");

    let expected_size = (resized_width * resized_height * 3) as usize;

    if let Some(raw) = buf.raw_data() {
        println!("  raw data length: {}", raw.len());
        assert_eq!(
            raw.len(),
            expected_size,
            "Buffer size should match new dimensions"
        );

        assert!(raw.len() > 0, "Buffer should not be empty");
        assert_eq!(raw[0], 128, "First pixel should be gray (128)");
        assert_eq!(raw[raw.len() - 1], 128, "Last pixel should be gray (128)");
    } else {
        panic!("Failed to get raw data after resize");
    }

    println!("  PASS: buffer API");
}

#[test]
fn test_raw_data_length_checked() {
    let mut buf = maa_framework::buffer::MaaImageBuffer::new().unwrap();
    assert!(buf.set_raw_data(&[0u8; 11], 2, 2, 16).is_err());
    assert!(buf.set_raw_data(&[0u8; 12], 2, 2, 18).is_err());
    assert!(buf.set_raw_data(&[0u8; 12], -2, 2, 16).is_err());
    assert!(buf.set_raw_data(&[], 0, 0, 16).is_err());
    buf.set_raw_data(&[0u8; 12], 2, 2, 16).unwrap();
    buf.set_raw_data(&[0u8; 24], 2, 2, 18).unwrap();
}

#[test]
fn test_list_buffers() {
    use maa_framework::buffer::{MaaImageBuffer, MaaImageListBuffer, MaaStringListBuffer};

    let mut strings = MaaStringListBuffer::new().unwrap();
    strings.set(&["a", "b", "c"]).unwrap();
    strings.remove(1).unwrap();
    strings.append("d").unwrap();
    assert_eq!(strings.to_vec(), ["a", "c", "d"]);
    strings.clear().unwrap();
    assert!(strings.is_empty());

    let mut image = MaaImageBuffer::new().unwrap();
    image.set(&[7u8; 12], 2, 2).unwrap();
    let mut images = MaaImageListBuffer::new().unwrap();
    images.set(&[&image, &image]).unwrap();
    let first = images.at(0).unwrap();
    assert_eq!(first.raw_data(), Some(&[7u8; 12][..]));
    assert_eq!(images.to_vec().len(), 2);
    drop(first);
    images.remove(0).unwrap();
    assert_eq!(images.len(), 1);
    images.clear().unwrap();
    assert!(images.is_empty());
}

#[test]
fn browser_controller_modes() {
    use maa_framework::{
        BrowserConnection, BrowserInputMethod, controller::Controller, toolkit::Toolkit,
    };
    init_test_env().unwrap();
    let mut launch = BrowserConnection::Launch {
        url: "https://example.org".into(),
        executable: None,
        user_data_dir: None,
        headless: true,
        width: Some(1024),
        height: Some(768),
    };
    assert!(Toolkit::find_browser_pages(&launch).is_err());
    assert!(Controller::new_browser("tab", &launch, Default::default()).is_err());
    assert!(
        Controller::new_browser("", &BrowserConnection::default(), Default::default()).is_err()
    );
    let browser = Controller::new_browser("", &launch, BrowserInputMethod::Touch).unwrap();
    assert!(!browser.connected());
    if let BrowserConnection::Launch { height, .. } = &mut launch {
        *height = None;
    }
    assert!(Controller::new_browser("", &launch, Default::default()).is_err());
    assert!(Toolkit::find_harmonyos_devices(Some("/nonexistent/hdc")).is_err());
}

#[test]
fn harmonyos_controller_builder() {
    use maa_framework::controller::HarmonyOSControllerBuilder;
    use maa_framework::{HarmonyOSInputMethod, HarmonyOSScreencapMethod};

    init_test_env().unwrap();
    let hdc = HarmonyOSControllerBuilder::new("hdc").build().unwrap();
    assert!(!hdc.connected());
    let info = hdc.info().unwrap();
    assert_eq!(info["hdc_serial"], "");
    assert_eq!(
        info["screencap_methods"],
        HarmonyOSScreencapMethod::DEFAULT.bits()
    );
    assert_eq!(info["input_methods"], HarmonyOSInputMethod::DEFAULT.bits());
    assert_eq!(info["config"], serde_json::json!({}));
    assert_eq!(info["agent_path"], "");

    let hdc = HarmonyOSControllerBuilder::new("hdc")
        .serial("test-device")
        .screencap_methods(HarmonyOSScreencapMethod::SCREEN_CAP)
        .input_methods(HarmonyOSInputMethod::NONE)
        .build()
        .unwrap();
    let info = hdc.info().unwrap();
    assert_eq!(info["hdc_serial"], "test-device");
    assert_eq!(
        info["screencap_methods"],
        HarmonyOSScreencapMethod::SCREEN_CAP.bits()
    );
    assert_eq!(info["input_methods"], HarmonyOSInputMethod::NONE.bits());
}

#[test]
fn framework_61_controllers() {
    init_test_env().unwrap();
    let hdc = Controller::new_harmonyos(
        "hdc",
        "",
        Default::default(),
        Default::default(),
        r#"{"example":true}"#,
        "example-agent",
    )
    .unwrap();
    assert!(!hdc.connected());
    let info = hdc.info().unwrap();
    assert_eq!(info["config"], serde_json::json!({"example": true}));
    assert_eq!(info["agent_path"], "example-agent");
    assert!(matches!(
        Controller::new_harmonyos("hdc", "", Default::default(), Default::default(), "[]", ""),
        Err(maa_framework::MaaError::InvalidConfig(_))
    ));
    assert!(Controller::new_ipc("{}").is_err());
    let error = Controller::new_ipc("test-token\0").unwrap_err();
    assert!(matches!(error, maa_framework::MaaError::InvalidArgument(_)));
    assert!(!format!("{error:?}").contains("test-token"));
    let ipc =
        Controller::new_ipc(r#"{"endpoint":"tcp://127.0.0.1:12345","token":"test"}"#).unwrap();
    assert!(!ipc.connected());
    #[cfg(not(windows))]
    assert!(maa_framework::toolkit::Win32ChildSession::start().is_err());
}
