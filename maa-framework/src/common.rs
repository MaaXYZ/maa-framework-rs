//! Common types and data structures used throughout the SDK.

use crate::sys;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Status of an asynchronous operation.
///
/// Most SDK operations are asynchronous and return immediately with an ID.
/// Use this status to check completion state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct MaaStatus(pub i32);

/// Unique identifier for operations, tasks, and nodes.
pub type MaaId = i64;

impl MaaStatus {
    pub const INVALID: Self = Self(sys::MaaStatusEnum_MaaStatus_Invalid as i32);
    pub const PENDING: Self = Self(sys::MaaStatusEnum_MaaStatus_Pending as i32);
    pub const RUNNING: Self = Self(sys::MaaStatusEnum_MaaStatus_Running as i32);
    pub const SUCCEEDED: Self = Self(sys::MaaStatusEnum_MaaStatus_Succeeded as i32);
    pub const FAILED: Self = Self(sys::MaaStatusEnum_MaaStatus_Failed as i32);
    pub const CANCELLED: Self = Self(sys::MaaStatusEnum_MaaStatus_Cancelled as i32);

    /// Check if the operation succeeded.
    pub fn is_success(&self) -> bool {
        *self == Self::SUCCEEDED
    }

    /// Check if the operation succeeded (alias for is_success).
    pub fn succeeded(&self) -> bool {
        *self == Self::SUCCEEDED
    }

    /// Check if the operation failed.
    pub fn is_failed(&self) -> bool {
        *self == Self::FAILED
    }

    /// Check if the operation failed (alias for is_failed).
    pub fn failed(&self) -> bool {
        *self == Self::FAILED
    }

    /// Check if the task was cancelled by an external stop.
    pub fn cancelled(&self) -> bool {
        *self == Self::CANCELLED
    }

    /// Check if the operation reached a terminal status.
    pub fn done(&self) -> bool {
        matches!(*self, Self::SUCCEEDED | Self::FAILED | Self::CANCELLED)
    }

    /// Check if the operation is pending.
    pub fn pending(&self) -> bool {
        *self == Self::PENDING
    }

    /// Check if the operation is running.
    pub fn running(&self) -> bool {
        *self == Self::RUNNING
    }
}

impl fmt::Display for MaaStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::INVALID => write!(f, "Invalid"),
            Self::PENDING => write!(f, "Pending"),
            Self::RUNNING => write!(f, "Running"),
            Self::SUCCEEDED => write!(f, "Succeeded"),
            Self::FAILED => write!(f, "Failed"),
            Self::CANCELLED => write!(f, "Cancelled"),
            _ => write!(f, "Unknown({})", self.0),
        }
    }
}

pub fn check_bool(ret: sys::MaaBool) -> crate::MaaResult<()> {
    if ret != 0 {
        Ok(())
    } else {
        Err(crate::MaaError::FrameworkError(0))
    }
}

impl From<i32> for MaaStatus {
    fn from(value: i32) -> Self {
        Self(value)
    }
}

// ============================================================================
// Rect Implementation
// ============================================================================

/// A rectangle representing a region on screen.
/// Compatible with both array [x, y, w, h] and object {"x": 0, "y": 0, "w": 0, "h": 0} formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(from = "RectDef")]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Serialize for Rect {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        (self.x, self.y, self.width, self.height).serialize(serializer)
    }
}

/// Private proxy for deserialization
#[derive(Deserialize)]
#[serde(untagged)]
enum RectDef {
    Map {
        x: i32,
        y: i32,
        #[serde(alias = "w")]
        width: i32,
        #[serde(alias = "h")]
        height: i32,
    },
    Array(i32, i32, i32, i32),
}

impl From<RectDef> for Rect {
    fn from(def: RectDef) -> Self {
        match def {
            RectDef::Map {
                x,
                y,
                width,
                height,
            } => Rect {
                x,
                y,
                width,
                height,
            },
            RectDef::Array(x, y, w, h) => Rect {
                x,
                y,
                width: w,
                height: h,
            },
        }
    }
}

impl From<(i32, i32, i32, i32)> for Rect {
    fn from(tuple: (i32, i32, i32, i32)) -> Self {
        Self {
            x: tuple.0,
            y: tuple.1,
            width: tuple.2,
            height: tuple.3,
        }
    }
}

impl From<sys::MaaRect> for Rect {
    fn from(r: sys::MaaRect) -> Self {
        Self {
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
        }
    }
}

impl Rect {
    pub fn to_tuple(&self) -> (i32, i32, i32, i32) {
        (self.x, self.y, self.width, self.height)
    }
}

impl PartialEq<(i32, i32, i32, i32)> for Rect {
    fn eq(&self, other: &(i32, i32, i32, i32)) -> bool {
        self.x == other.0 && self.y == other.1 && self.width == other.2 && self.height == other.3
    }
}

impl PartialEq<Rect> for (i32, i32, i32, i32) {
    fn eq(&self, other: &Rect) -> bool {
        self.0 == other.x && self.1 == other.y && self.2 == other.width && self.3 == other.height
    }
}

/// A point representing a location on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

// ============================================================================
// Gamepad Types (Windows only, requires ViGEm Bus Driver)
// ============================================================================

/// Virtual gamepad type for GamepadController.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u64)]
#[non_exhaustive]
pub enum GamepadType {
    /// Microsoft Xbox 360 Controller (wired)
    Xbox360 = 0,
    /// Sony DualShock 4 Controller (wired)
    DualShock4 = 1,
}

/// Gamepad contact (analog stick or trigger) for touch mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
#[non_exhaustive]
pub enum GamepadContact {
    /// Left analog stick: x/y range -32768~32767
    LeftStick = 0,
    /// Right analog stick: x/y range -32768~32767
    RightStick = 1,
    /// Left trigger: pressure 0~255
    LeftTrigger = 2,
    /// Right trigger: pressure 0~255
    RightTrigger = 3,
}

bitflags::bitflags! {
    /// Gamepad button flags (XUSB protocol values).
    ///
    /// Use bitwise OR to combine multiple buttons.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct GamepadButton: u32 {
        // D-pad
        const DPAD_UP = 0x0001;
        const DPAD_DOWN = 0x0002;
        const DPAD_LEFT = 0x0004;
        const DPAD_RIGHT = 0x0008;

        // Control buttons
        const START = 0x0010;
        const BACK = 0x0020;
        const LEFT_THUMB = 0x0040;  // L3
        const RIGHT_THUMB = 0x0080; // R3

        // Shoulder buttons
        const LB = 0x0100; // Left Bumper / L1
        const RB = 0x0200; // Right Bumper / R1

        // Guide button
        const GUIDE = 0x0400;

        // Face buttons (Xbox layout)
        const A = 0x1000;
        const B = 0x2000;
        const X = 0x4000;
        const Y = 0x8000;

        // DS4 special buttons
        const PS = 0x10000;
        const TOUCHPAD = 0x20000;
    }
}

impl GamepadButton {
    // DS4 face button aliases
    pub const CROSS: Self = Self::A;
    pub const CIRCLE: Self = Self::B;
    pub const SQUARE: Self = Self::X;
    pub const TRIANGLE: Self = Self::Y;
    pub const L1: Self = Self::LB;
    pub const R1: Self = Self::RB;
    pub const L3: Self = Self::LEFT_THUMB;
    pub const R3: Self = Self::RIGHT_THUMB;
    pub const OPTIONS: Self = Self::START;
    pub const SHARE: Self = Self::BACK;
}

// ============================================================================
// Controller Feature Flags
// ============================================================================

bitflags::bitflags! {
    /// Controller feature flags for CustomController.
    ///
    /// These flags indicate which input methods the controller supports/prefers.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub struct ControllerFeature: u64 {
        /// Controller prefers touch_down/touch_move/touch_up instead of click/swipe.
        /// When set, ControllerAgent will use touch_down/touch_up to simulate click,
        /// and touch_down/touch_move/touch_up to simulate swipe.
        const USE_MOUSE_DOWN_UP_INSTEAD_OF_CLICK = 1;
        /// Controller prefers key_down/key_up instead of click_key.
        /// When set, ControllerAgent will use key_down + key_up to simulate click_key.
        const USE_KEY_DOWN_UP_INSTEAD_OF_CLICK = 1 << 1;
        /// Controller does not scale touch points automatically.
        /// When set, ControllerAgent will skip coordinate scaling for touch operations.
        const NO_SCALING_TOUCH_POINTS = 1 << 2;
    }
}

// ============================================================================
// ADB Controller Methods
// ============================================================================

/// Raw screen resolution used by Android native control units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AndroidScreenResolution {
    /// Raw screenshot width reported by the control unit.
    pub width: i32,
    /// Raw screenshot height reported by the control unit.
    pub height: i32,
}

/// Configuration for [`crate::controller::Controller::new_android_native`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AndroidNativeControllerConfig {
    /// Path to the Android native control unit shared library.
    pub library_path: String,
    /// Raw screenshot/touch coordinate resolution exposed by the control unit.
    pub screen_resolution: AndroidScreenResolution,
    /// Target Android display id. Defaults to `0` when omitted by MaaFramework.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_id: Option<u32>,
    /// Whether to force-stop before `start_app`. Defaults to `false` when omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force_stop: Option<bool>,
}

bitflags::bitflags! {
    /// ADB screencap method flags.
    ///
    /// Use bitwise OR to set the methods you need.
    /// MaaFramework will test all provided methods and use the fastest available one.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct AdbScreencapMethod: u64 {
        const ENCODE_TO_FILE_AND_PULL = 1;
        const ENCODE = 1 << 1;
        const RAW_WITH_GZIP = 1 << 2;
        const RAW_BY_NETCAT = 1 << 3;
        const MINICAP_DIRECT = 1 << 4;
        const MINICAP_STREAM = 1 << 5;
        /// Emulators only: MuMu 12, LDPlayer 9, AVD, Androws and ModAVD.
        const EMULATOR_EXTRAS = 1 << 6;
        const ALL = !0;
    }
}

impl AdbScreencapMethod {
    /// Default methods (all except RawByNetcat, MinicapDirect, MinicapStream)
    pub const DEFAULT: Self = Self::from_bits_truncate(
        Self::ALL.bits()
            & !Self::RAW_BY_NETCAT.bits()
            & !Self::MINICAP_DIRECT.bits()
            & !Self::MINICAP_STREAM.bits(),
    );
}

impl Default for AdbScreencapMethod {
    fn default() -> Self {
        Self::DEFAULT
    }
}

bitflags::bitflags! {
    /// ADB input method flags.
    ///
    /// Use bitwise OR to set the methods you need.
    /// MaaFramework will select the first available method according to priority.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct AdbInputMethod: u64 {
        const ADB_SHELL = 1;
        const MINITOUCH_AND_ADB_KEY = 1 << 1;
        const MAATOUCH = 1 << 2;
        /// Emulators only: MuMu 12, Androws and ModAVD.
        const EMULATOR_EXTRAS = 1 << 3;
        const ALL = !0;
    }
}

impl AdbInputMethod {
    /// Default methods (all except EmulatorExtras)
    pub const DEFAULT: Self =
        Self::from_bits_truncate(Self::ALL.bits() & !Self::EMULATOR_EXTRAS.bits());
}

impl Default for AdbInputMethod {
    fn default() -> Self {
        Self::DEFAULT
    }
}

// ============================================================================
// Linux Controller Methods
// ============================================================================

bitflags::bitflags! {
    /// Linux screencap method (select ONE only, no bitwise OR).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct LinuxScreencapMethod: u64 {
        const NONE = sys::MaaLinuxScreencapMethod_None as u64;
        /// Screencap using the `wlr-screencopy-unstable-v1` protocol.
        const WLR = sys::MaaLinuxScreencapMethod_Wlr as u64;
        /// Capture using the Wayland `ext-image-copy-capture-v1` protocol.
        const EXT_IMAGE = sys::MaaLinuxScreencapMethod_ExtImage as u64;
        /// Capture a Weston output using `weston_capture_v1`.
        const WESTON = sys::MaaLinuxScreencapMethod_Weston as u64;
        /// Screencap using PipeWire.
        const PIPEWIRE = sys::MaaLinuxScreencapMethod_PipeWire as u64;
    }
}

bitflags::bitflags! {
    /// Linux input method (select ONE only, no bitwise OR).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct LinuxInputMethod: u64 {
        const NONE = sys::MaaLinuxInputMethod_None as u64;
        /// Input using the Wayland virtual keyboard and pointer protocols.
        const WLR = sys::MaaLinuxInputMethod_Wlr as u64;
        /// Input using `/dev/uinput`.
        const UINPUT = sys::MaaLinuxInputMethod_UInput as u64;
        /// Input using libei (EIS socket, e.g. the one provided by gamescope).
        const LIBEI = sys::MaaLinuxInputMethod_Libei as u64;
    }
}

/// Configuration for [`crate::controller::Controller::new_linux`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinuxControllerConfig {
    /// Screencap method. Use [`LinuxScreencapMethod::bits`] to obtain the value.
    pub screencap_method: sys::MaaLinuxScreencapMethod,
    /// Input method. Use [`LinuxInputMethod::bits`] to obtain the value.
    pub input_method: sys::MaaLinuxInputMethod,
    /// Wayland socket for Wlr or ExtImage capture, or Wlr input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wlr_socket_path: Option<String>,
    /// Weston socket path. Relative names resolve under `XDG_RUNTIME_DIR`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weston_socket_path: Option<String>,
    /// PipeWire socket FD obtained from the ScreenCast portal.
    ///
    /// Only required for PipeWire monitor capture via `xdg-desktop-portal`
    /// (see [`crate::toolkit::PortalHelper`]). Ignored for PipeWire
    /// session-daemon node capture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pw_socket_fd: Option<i32>,
    /// PipeWire node ID.
    ///
    /// Used together with `pw_socket_fd` for portal monitor capture, or alone
    /// to attach to a session-daemon node directly (e.g. a gamescope instance
    /// found via [`crate::toolkit::Toolkit::find_gamescope_instances`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pw_node_id: Option<u32>,
    /// Screen width in pixels for the uinput absolute axis range.
    #[serde(
        default,
        alias = "pw_screen_width",
        skip_serializing_if = "Option::is_none"
    )]
    pub uinput_screen_width: Option<i32>,
    /// Screen height in pixels for the uinput absolute axis range.
    #[serde(
        default,
        alias = "pw_screen_height",
        skip_serializing_if = "Option::is_none"
    )]
    pub uinput_screen_height: Option<i32>,
    /// UInput device path. MaaFramework defaults to `/dev/uinput` when omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uinput_path: Option<String>,
    /// Libei (EIS) socket path, e.g. `/run/user/1000/gamescope-0-ei`.
    ///
    /// Required by the [`LinuxInputMethod::LIBEI`] input method. The socket is
    /// provided by the compositor (e.g. gamescope's `gamescope-<n>-ei`) and can
    /// be discovered via [`crate::toolkit::Toolkit::find_gamescope_instances`].
    ///
    /// Requires the system `libei` library at runtime; text input additionally
    /// needs `libei >= 1.6.0` (Ubuntu 24.04 ships 1.2.1 and needs an upgrade).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eis_socket_path: Option<String>,
    /// Interpret key codes as Win32 virtual-key codes instead of raw evdev codes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_win32_vk_code: Option<bool>,
}

// ============================================================================
/// Chrome connection options. Only Launch owns the browser process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "connection")]
pub enum BrowserConnection {
    Attach {
        user_data_dir: Option<String>,
    },
    Endpoint {
        endpoint: String,
    },
    Launch {
        url: String,
        executable: Option<String>,
        user_data_dir: Option<String>,
        #[serde(default)]
        headless: bool,
        width: Option<i32>,
        height: Option<i32>,
    },
}

impl Default for BrowserConnection {
    fn default() -> Self {
        Self::Attach {
            user_data_dir: None,
        }
    }
}

/// Input for a browser controller.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u64)]
pub enum BrowserInputMethod {
    #[default]
    Mouse = sys::MaaBrowserInputMethod_Mouse as u64,
    Touch = sys::MaaBrowserInputMethod_Touch as u64,
}

// HarmonyOS Controller Methods
// ============================================================================

bitflags::bitflags! {
    /// HarmonyOS HDC screencap methods. The default tries snapshot display
    /// first and falls back to screencap for each capture.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct HarmonyOSScreencapMethod: u64 {
        const NONE = sys::MaaHarmonyOSScreencapMethod_None as u64;
        const SNAPSHOT_DISPLAY_AND_RECV = sys::MaaHarmonyOSScreencapMethod_SnapshotDisplayAndRecv as u64;
        const SCREEN_CAP = sys::MaaHarmonyOSScreencapMethod_ScreenCap as u64;
        const ALL = sys::MaaHarmonyOSScreencapMethod_All as u64;
        const DEFAULT = sys::MaaHarmonyOSScreencapMethod_Default as u64;
    }
}

impl Default for HarmonyOSScreencapMethod {
    fn default() -> Self {
        Self::DEFAULT
    }
}

bitflags::bitflags! {
    /// HarmonyOS HDC input methods.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct HarmonyOSInputMethod: u64 {
        const NONE = sys::MaaHarmonyOSInputMethod_None as u64;
        const HDC_SHELL = sys::MaaHarmonyOSInputMethod_HdcShell as u64;
        const ALL = sys::MaaHarmonyOSInputMethod_All as u64;
        const DEFAULT = sys::MaaHarmonyOSInputMethod_Default as u64;
    }
}

impl Default for HarmonyOSInputMethod {
    fn default() -> Self {
        Self::DEFAULT
    }
}

// ============================================================================
// iOS Controller Methods
// ============================================================================

/// Transport used by the XDeviceBridge iOS controller and device discovery.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(i32)]
pub enum IosConnectionMethod {
    #[default]
    Auto = sys::MaaIOSConnectionMethodEnum_MaaIOSConnectionMethod_Auto as i32,
    Usb = sys::MaaIOSConnectionMethodEnum_MaaIOSConnectionMethod_USB as i32,
    Wifi = sys::MaaIOSConnectionMethodEnum_MaaIOSConnectionMethod_WiFi as i32,
}

bitflags::bitflags! {
    /// iOS capture methods. `ALL` includes future methods, as in the C API.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct IosScreencapMethod: u64 {
        const NONE = sys::MaaIOSScreencapMethod_None as u64;
        /// Decoded BGRA video stream.
        const STREAM = sys::MaaIOSScreencapMethod_Stream as u64;
        /// Lossless PNG from the screenshot service.
        const SCREENSHOT_SERVICE = sys::MaaIOSScreencapMethod_ScreenshotService as u64;
        const ALL = sys::MaaIOSScreencapMethod_All as u64;
        const DEFAULT = sys::MaaIOSScreencapMethod_Default as u64;
    }
}

impl Default for IosScreencapMethod {
    fn default() -> Self {
        Self::DEFAULT
    }
}

// ============================================================================
// Win32 Controller Methods
// ============================================================================

bitflags::bitflags! {
    /// Win32 screencap method flags.
    ///
    /// Use bitwise OR to set the methods you need.
    /// MaaFramework will test all provided methods and use the fastest available one.
    ///
    /// Predefined combinations:
    /// - [`FOREGROUND`](Self::FOREGROUND): `DXGI_DESKTOP_DUP_WINDOW | SCREEN_DC`
    /// - [`BACKGROUND`](Self::BACKGROUND): `FRAME_POOL | PRINT_WINDOW`
    ///
    /// `FRAME_POOL` and `PRINT_WINDOW` support pseudo-minimize. Other methods
    /// still fail when the target window is minimized.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct Win32ScreencapMethod: u64 {
        const GDI = 1;
        const FRAME_POOL = 1 << 1;
        const DXGI_DESKTOP_DUP = 1 << 2;
        const DXGI_DESKTOP_DUP_WINDOW = 1 << 3;
        const PRINT_WINDOW = 1 << 4;
        const SCREEN_DC = 1 << 5;
        const ALL = !0;
        const FOREGROUND = Self::DXGI_DESKTOP_DUP_WINDOW.bits() | Self::SCREEN_DC.bits();
        const BACKGROUND = Self::FRAME_POOL.bits() | Self::PRINT_WINDOW.bits();
    }
}

bitflags::bitflags! {
    /// Win32 input method (select ONE only, no bitwise OR).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct Win32InputMethod: u64 {
        const SEIZE = 1;
        const SEND_MESSAGE = 1 << 1;
        const POST_MESSAGE = 1 << 2;
        const LEGACY_EVENT = 1 << 3;
        /// Deprecated and no longer implemented by MaaFramework.
        const POST_THREAD_MESSAGE = 1 << 4;
        const SEND_MESSAGE_WITH_CURSOR_POS = 1 << 5;
        const POST_MESSAGE_WITH_CURSOR_POS = 1 << 6;
        const SEND_MESSAGE_WITH_WINDOW_POS = 1 << 7;
        const POST_MESSAGE_WITH_WINDOW_POS = 1 << 8;
        /// Driver-level input injection via the Interception driver. Requires administrator
        /// rights. Set `MAA_INTERCEPTION_KEYBOARD_DEVICE` to select a keyboard by slot (0-9)
        /// or hardware ID.
        const INTERCEPTION = sys::MaaWin32InputMethod_Interception as u64;
        /// Synthetic touch input via `WM_POINTER`.
        ///
        /// Does not move the cursor or target window. Activation is suppressed during touch,
        /// but the target application can still bring itself to the foreground. An occluded
        /// target may be temporarily raised at low opacity and intercept mouse clicks in its area.
        /// Touch points must be on a monitor, and minimized targets must be restored first
        /// (screencap methods with pseudo-minimize can do this). Supports clicking and swiping,
        /// but not scrolling; keyboard input must use another method.
        const ANCHORED_TOUCH = sys::MaaWin32InputMethod_AnchoredTouch as u64;
    }
}

/// Details of a recognition operation result.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RecognitionDetail {
    /// Recognition ID this detail belongs to
    pub reco_id: MaaId,
    /// Name of the node that performed recognition
    pub node_name: String,
    /// Algorithm used
    pub algorithm: AlgorithmEnum,
    /// Whether recognition was successful
    pub hit: bool,
    /// Bounding box of the recognized region
    pub box_rect: Rect,
    /// Algorithm-specific detail JSON
    pub detail: serde_json::Value,
    /// Raw screenshot (PNG encoded), available when enabled and retained by the image cache
    #[serde(skip)]
    pub raw_image: Option<Vec<u8>>,
    /// Debug draw images (PNG encoded), available when enabled and retained by the image cache
    #[serde(skip)]
    pub draw_images: Vec<Vec<u8>>,
    /// Sub-process recognition details (for And/Or combinators)
    #[serde(default)]
    pub sub_details: Vec<RecognitionDetail>,
}

impl RecognitionDetail {
    pub fn as_template_match_result(&self) -> Option<TemplateMatchResult> {
        serde_json::from_value(self.detail.clone()).ok()
    }

    pub fn as_feature_match_result(&self) -> Option<FeatureMatchResult> {
        serde_json::from_value(self.detail.clone()).ok()
    }

    pub fn as_color_match_result(&self) -> Option<ColorMatchResult> {
        serde_json::from_value(self.detail.clone()).ok()
    }

    pub fn as_ocr_result(&self) -> Option<OCRResult> {
        serde_json::from_value(self.detail.clone()).ok()
    }

    pub fn as_neural_network_result(&self) -> Option<NeuralNetworkResult> {
        serde_json::from_value(self.detail.clone()).ok()
    }

    pub fn as_custom_result(&self) -> Option<CustomRecognitionResult> {
        serde_json::from_value(self.detail.clone()).ok()
    }
}

/// Details of an action operation result.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ActionDetail {
    /// Action ID this detail belongs to. Also populated for failed actions.
    pub action_id: MaaId,
    /// Name of the node that performed the action
    pub node_name: String,
    /// Action type
    pub action: ActionEnum,
    /// Target bounding box
    pub box_rect: Rect,
    /// Whether action was successful
    pub success: bool,
    /// Action-specific detail JSON
    pub detail: serde_json::Value,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct WaitFreezesDetail {
    pub wf_id: MaaId,
    pub name: String,
    pub phase: String,
    pub success: bool,
    pub elapsed_ms: u64,
    #[serde(default)]
    pub reco_id_list: Vec<MaaId>,
    pub roi: Rect,
}

impl ActionDetail {
    pub fn as_click_result(&self) -> Option<ClickActionResult> {
        serde_json::from_value(self.detail.clone()).ok()
    }

    pub fn as_long_press_result(&self) -> Option<LongPressActionResult> {
        serde_json::from_value(self.detail.clone()).ok()
    }

    pub fn as_swipe_result(&self) -> Option<SwipeActionResult> {
        serde_json::from_value(self.detail.clone()).ok()
    }

    pub fn as_multi_swipe_result(&self) -> Option<MultiSwipeActionResult> {
        serde_json::from_value(self.detail.clone()).ok()
    }

    pub fn as_click_key_result(&self) -> Option<ClickKeyActionResult> {
        serde_json::from_value(self.detail.clone()).ok()
    }

    pub fn as_input_text_result(&self) -> Option<InputTextActionResult> {
        serde_json::from_value(self.detail.clone()).ok()
    }

    /// Read the resolved window selector and timeout from a BindTarget action.
    pub fn as_bind_target_result(&self) -> Option<crate::pipeline::BindTarget> {
        if self.action != ActionEnum::BindTarget {
            return None;
        }
        serde_json::from_value(self.detail.clone()).ok()
    }

    pub fn as_app_result(&self) -> Option<AppActionResult> {
        serde_json::from_value(self.detail.clone()).ok()
    }

    pub fn as_scroll_result(&self) -> Option<ScrollActionResult> {
        serde_json::from_value(self.detail.clone()).ok()
    }

    pub fn as_touch_result(&self) -> Option<TouchActionResult> {
        serde_json::from_value(self.detail.clone()).ok()
    }

    pub fn as_shell_result(&self) -> Option<ShellActionResult> {
        serde_json::from_value(self.detail.clone()).ok()
    }
}

// ============================================================================
// Action Result Types
// ============================================================================

/// Result of a Click action.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ClickActionResult {
    pub point: Point,
    pub contact: i32,
    #[serde(default)]
    pub pressure: i32,
}

/// Result of a LongPress action.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LongPressActionResult {
    pub point: Point,
    pub duration: i32,
    pub contact: i32,
    #[serde(default)]
    pub pressure: i32,
}

/// Result of a Swipe action.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SwipeActionResult {
    pub begin: Point,
    pub end: Vec<Point>,
    #[serde(default)]
    pub end_hold: Vec<i32>,
    #[serde(default)]
    pub duration: Vec<i32>,
    #[serde(default)]
    pub only_hover: bool,
    #[serde(default)]
    pub starting: i32,
    pub contact: i32,
    #[serde(default)]
    pub pressure: i32,
}

/// Result of a MultiSwipe action.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MultiSwipeActionResult {
    pub swipes: Vec<SwipeActionResult>,
}

/// Result of a ClickKey, KeyDown, or KeyUp action.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ClickKeyActionResult {
    pub keycode: Vec<i32>,
    /// Whether automatic release was requested for KeyDown. Default: false.
    #[serde(default)]
    pub auto_up: bool,
}

/// Result of a LongPressKey action.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LongPressKeyActionResult {
    pub keycode: Vec<i32>,
    pub duration: i32,
}

/// Result of an InputText action.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct InputTextActionResult {
    pub text: String,
}

/// Result of a StartApp or StopApp action.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AppActionResult {
    pub package: String,
}

/// Result of a Scroll action.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScrollActionResult {
    #[serde(default)]
    pub point: Point,
    pub dx: i32,
    pub dy: i32,
}

/// Result of a TouchDown, TouchMove, or TouchUp action.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TouchActionResult {
    pub contact: i32,
    pub point: Point,
    #[serde(default)]
    pub pressure: i32,
    /// Whether automatic release was requested for TouchDown. Default: false.
    #[serde(default)]
    pub auto_up: bool,
}

/// Result of a Shell action.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ShellActionResult {
    pub cmd: String,
    pub shell_timeout: i32,
    pub success: bool,
    pub output: String,
}

/// Details of a pipeline node execution.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NodeDetail {
    pub node_name: String,
    /// ID of the recognition operation
    pub reco_id: MaaId,
    /// ID of the action operation
    pub act_id: MaaId,
    /// Detailed recognition result
    #[serde(default)]
    pub recognition: Option<RecognitionDetail>,
    /// Detailed action result
    #[serde(default)]
    pub action: Option<ActionDetail>,
    /// Whether the node completed execution
    pub completed: bool,
}

/// Details of a task execution.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TaskDetail {
    /// Entry point node name
    pub entry: String,
    /// List of node IDs that were executed
    pub node_id_list: Vec<MaaId>,
    /// Final status of the task
    pub status: MaaStatus,
    /// Detailed node information (hydrated from node_id_list)
    #[serde(default)]
    pub nodes: Vec<Option<NodeDetail>>,
}

/// Recognition algorithm types.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(into = "String", from = "String")]
pub enum AlgorithmEnum {
    DirectHit,
    TemplateMatch,
    FeatureMatch,
    ColorMatch,
    OCR,
    NeuralNetworkClassify,
    NeuralNetworkDetect,
    And,
    Or,
    Custom,
    Other(String),
}

impl From<String> for AlgorithmEnum {
    fn from(s: String) -> Self {
        match s.as_str() {
            "DirectHit" => Self::DirectHit,
            "TemplateMatch" => Self::TemplateMatch,
            "FeatureMatch" => Self::FeatureMatch,
            "ColorMatch" => Self::ColorMatch,
            "OCR" => Self::OCR,
            "NeuralNetworkClassify" => Self::NeuralNetworkClassify,
            "NeuralNetworkDetect" => Self::NeuralNetworkDetect,
            "And" => Self::And,
            "Or" => Self::Or,
            "Custom" => Self::Custom,
            _ => Self::Other(s),
        }
    }
}

impl From<AlgorithmEnum> for String {
    fn from(algo: AlgorithmEnum) -> Self {
        match algo {
            AlgorithmEnum::DirectHit => "DirectHit".to_string(),
            AlgorithmEnum::TemplateMatch => "TemplateMatch".to_string(),
            AlgorithmEnum::FeatureMatch => "FeatureMatch".to_string(),
            AlgorithmEnum::ColorMatch => "ColorMatch".to_string(),
            AlgorithmEnum::OCR => "OCR".to_string(),
            AlgorithmEnum::NeuralNetworkClassify => "NeuralNetworkClassify".to_string(),
            AlgorithmEnum::NeuralNetworkDetect => "NeuralNetworkDetect".to_string(),
            AlgorithmEnum::And => "And".to_string(),
            AlgorithmEnum::Or => "Or".to_string(),
            AlgorithmEnum::Custom => "Custom".to_string(),
            AlgorithmEnum::Other(s) => s,
        }
    }
}

impl AlgorithmEnum {
    pub fn as_str(&self) -> &str {
        match self {
            Self::DirectHit => "DirectHit",
            Self::TemplateMatch => "TemplateMatch",
            Self::FeatureMatch => "FeatureMatch",
            Self::ColorMatch => "ColorMatch",
            Self::OCR => "OCR",
            Self::NeuralNetworkClassify => "NeuralNetworkClassify",
            Self::NeuralNetworkDetect => "NeuralNetworkDetect",
            Self::And => "And",
            Self::Or => "Or",
            Self::Custom => "Custom",
            Self::Other(s) => s.as_str(),
        }
    }
}

/// Action types.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(into = "String", from = "String")]
pub enum ActionEnum {
    DoNothing,
    Click,
    LongPress,
    Swipe,
    MultiSwipe,
    TouchDown,
    TouchMove,
    TouchUp,
    ClickKey,
    LongPressKey,
    KeyDown,
    KeyUp,
    InputText,
    BindTarget,
    StartApp,
    StopApp,
    StopTask,
    Scroll,
    Command,
    Shell,
    Custom,
    Other(String),
}

impl From<String> for ActionEnum {
    fn from(s: String) -> Self {
        match s.as_str() {
            "DoNothing" => Self::DoNothing,
            "Click" => Self::Click,
            "LongPress" => Self::LongPress,
            "Swipe" => Self::Swipe,
            "MultiSwipe" => Self::MultiSwipe,
            "TouchDown" => Self::TouchDown,
            "TouchMove" => Self::TouchMove,
            "TouchUp" => Self::TouchUp,
            "ClickKey" => Self::ClickKey,
            "LongPressKey" => Self::LongPressKey,
            "KeyDown" => Self::KeyDown,
            "KeyUp" => Self::KeyUp,
            "InputText" => Self::InputText,
            "BindTarget" => Self::BindTarget,
            "StartApp" => Self::StartApp,
            "StopApp" => Self::StopApp,
            "StopTask" => Self::StopTask,
            "Scroll" => Self::Scroll,
            "Command" => Self::Command,
            "Shell" => Self::Shell,
            "Custom" => Self::Custom,
            _ => Self::Other(s),
        }
    }
}

impl From<ActionEnum> for String {
    fn from(act: ActionEnum) -> Self {
        match act {
            ActionEnum::DoNothing => "DoNothing".to_string(),
            ActionEnum::Click => "Click".to_string(),
            ActionEnum::LongPress => "LongPress".to_string(),
            ActionEnum::Swipe => "Swipe".to_string(),
            ActionEnum::MultiSwipe => "MultiSwipe".to_string(),
            ActionEnum::TouchDown => "TouchDown".to_string(),
            ActionEnum::TouchMove => "TouchMove".to_string(),
            ActionEnum::TouchUp => "TouchUp".to_string(),
            ActionEnum::ClickKey => "ClickKey".to_string(),
            ActionEnum::LongPressKey => "LongPressKey".to_string(),
            ActionEnum::KeyDown => "KeyDown".to_string(),
            ActionEnum::KeyUp => "KeyUp".to_string(),
            ActionEnum::InputText => "InputText".to_string(),
            ActionEnum::BindTarget => "BindTarget".to_string(),
            ActionEnum::StartApp => "StartApp".to_string(),
            ActionEnum::StopApp => "StopApp".to_string(),
            ActionEnum::StopTask => "StopTask".to_string(),
            ActionEnum::Scroll => "Scroll".to_string(),
            ActionEnum::Command => "Command".to_string(),
            ActionEnum::Shell => "Shell".to_string(),
            ActionEnum::Custom => "Custom".to_string(),
            ActionEnum::Other(s) => s,
        }
    }
}

impl ActionEnum {
    pub fn as_str(&self) -> &str {
        match self {
            Self::DoNothing => "DoNothing",
            Self::Click => "Click",
            Self::LongPress => "LongPress",
            Self::Swipe => "Swipe",
            Self::MultiSwipe => "MultiSwipe",
            Self::TouchDown => "TouchDown",
            Self::TouchMove => "TouchMove",
            Self::TouchUp => "TouchUp",
            Self::ClickKey => "ClickKey",
            Self::LongPressKey => "LongPressKey",
            Self::KeyDown => "KeyDown",
            Self::KeyUp => "KeyUp",
            Self::InputText => "InputText",
            Self::BindTarget => "BindTarget",
            Self::StartApp => "StartApp",
            Self::StopApp => "StopApp",
            Self::StopTask => "StopTask",
            Self::Scroll => "Scroll",
            Self::Command => "Command",
            Self::Shell => "Shell",
            Self::Custom => "Custom",
            Self::Other(s) => s.as_str(),
        }
    }
}

/// Notification type for event callbacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NotificationType {
    Starting,
    Succeeded,
    Failed,
    Cancelled,
    Unknown,
}

impl NotificationType {
    pub fn from_message(msg: &str) -> Self {
        if msg.ends_with(".Starting") {
            Self::Starting
        } else if msg.ends_with(".Succeeded") {
            Self::Succeeded
        } else if msg.ends_with(".Failed") {
            Self::Failed
        } else if msg.ends_with(".Cancelled") {
            Self::Cancelled
        } else {
            Self::Unknown
        }
    }
}

// --- Result types ---

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BoxAndScore {
    #[serde(rename = "box")]
    pub box_rect: (i32, i32, i32, i32),
    pub score: f64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BoxAndCount {
    #[serde(rename = "box")]
    pub box_rect: (i32, i32, i32, i32),
    pub count: i32,
}

pub type TemplateMatchResult = BoxAndScore;
pub type FeatureMatchResult = BoxAndCount;
pub type ColorMatchResult = BoxAndCount;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OCRResult {
    #[serde(flatten)]
    pub base: BoxAndScore,
    pub text: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NeuralNetworkResult {
    #[serde(flatten)]
    pub base: BoxAndScore,
    pub cls_index: i32,
    pub label: String,
}

pub type NeuralNetworkClassifyResult = NeuralNetworkResult;
pub type NeuralNetworkDetectResult = NeuralNetworkResult;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CustomRecognitionResult {
    #[serde(rename = "box")]
    pub box_rect: (i32, i32, i32, i32),
    pub detail: serde_json::Value,
}

#[cfg(test)]
mod tests {
    use super::{
        AndroidNativeControllerConfig, AndroidScreenResolution, ClickKeyActionResult,
        LinuxControllerConfig, LinuxInputMethod, LinuxScreencapMethod, TouchActionResult,
    };
    use serde_json::json;

    #[test]
    fn input_action_results_preserve_auto_up() {
        for auto_up in [None, Some(false), Some(true)] {
            let mut key = json!({"keycode": [65]});
            let mut touch = json!({"contact": 1, "point": [100, 200], "pressure": 2});
            if let Some(value) = auto_up {
                key["auto_up"] = json!(value);
                touch["auto_up"] = json!(value);
            }
            let key: ClickKeyActionResult = serde_json::from_value(key).unwrap();
            let touch: TouchActionResult = serde_json::from_value(touch).unwrap();
            assert_eq!(key.auto_up, auto_up.unwrap_or(false));
            assert_eq!(touch.auto_up, auto_up.unwrap_or(false));
            assert_eq!(
                serde_json::to_value(key).unwrap()["auto_up"],
                auto_up.unwrap_or(false)
            );
            assert_eq!(
                serde_json::to_value(touch).unwrap()["auto_up"],
                auto_up.unwrap_or(false)
            );
        }
    }

    #[test]
    fn android_native_controller_config_serializes_expected_shape() {
        let config = AndroidNativeControllerConfig {
            library_path: "/data/local/tmp/libmaa_unit.so".to_string(),
            screen_resolution: AndroidScreenResolution {
                width: 1920,
                height: 1080,
            },
            display_id: Some(1),
            force_stop: Some(true),
        };

        let value = serde_json::to_value(config).unwrap();

        assert_eq!(
            value,
            json!({
                "library_path": "/data/local/tmp/libmaa_unit.so",
                "screen_resolution": {
                    "width": 1920,
                    "height": 1080
                },
                "display_id": 1,
                "force_stop": true
            })
        );
    }

    #[test]
    fn linux_controller_config_serializes_expected_shape() {
        let config = LinuxControllerConfig {
            screencap_method: LinuxScreencapMethod::PIPEWIRE.bits(),
            input_method: LinuxInputMethod::UINPUT.bits(),
            wlr_socket_path: None,
            weston_socket_path: None,
            pw_socket_fd: Some(42),
            pw_node_id: Some(7),
            uinput_screen_width: Some(1920),
            uinput_screen_height: Some(1080),
            uinput_path: None,
            eis_socket_path: Some("/run/user/1000/gamescope-0-ei".into()),
            use_win32_vk_code: Some(true),
        };

        let value = serde_json::to_value(config).unwrap();

        assert_eq!(
            value,
            json!({
                "screencap_method": 4,
                "input_method": 2,
                "pw_socket_fd": 42,
                "pw_node_id": 7,
                "uinput_screen_width": 1920,
                "uinput_screen_height": 1080,
                "eis_socket_path": "/run/user/1000/gamescope-0-ei",
                "use_win32_vk_code": true
            })
        );
    }

    #[test]
    fn weston_capture_keeps_its_socket_separate_from_input() {
        let json = json!({
            "screencap_method": 8,
            "input_method": 1,
            "weston_socket_path": "wayland-1",
            "wlr_socket_path": "wayland-0"
        });
        let config: LinuxControllerConfig = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(config.screencap_method, LinuxScreencapMethod::WESTON.bits());
        assert_eq!(LinuxScreencapMethod::EXT_IMAGE.bits(), 2);
        assert_eq!(serde_json::to_value(config).unwrap(), json);
    }

    #[test]
    fn linux_controller_config_accepts_legacy_size_keys() {
        let config: LinuxControllerConfig = serde_json::from_value(json!({
            "screencap_method": 4,
            "input_method": 2,
            "pw_screen_width": 1920,
            "pw_screen_height": 1080
        }))
        .unwrap();

        assert_eq!(config.uinput_screen_width, Some(1920));
        assert_eq!(config.uinput_screen_height, Some(1080));
    }
}
