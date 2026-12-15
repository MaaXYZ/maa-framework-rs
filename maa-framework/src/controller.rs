//! Device controller for input, screen capture, and app management.

use crate::{MaaError, MaaResult, common, sys};
use serde::Serialize;
use std::collections::HashMap;
use std::ffi::CString;
use std::os::raw::c_void;
#[cfg(feature = "dynamic")]
use std::panic::AssertUnwindSafe;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};

/// Device controller interface.
///
/// Handles interaction with the target device, including:
/// - Input events (click, swipe, key press)
/// - Screen capture
/// - App management (start/stop)
/// - Connection management
///
/// See also: [`AdbControllerBuilder`] for advanced ADB configuration.
#[derive(Clone)]
pub struct Controller {
    inner: Arc<ControllerInner>,
}

struct ControllerInner {
    handle: NonNull<sys::MaaController>,
    owns_handle: bool,
    // Kept alive until the native controller is destroyed in Drop.
    _backing: Option<Arc<dyn Send + Sync>>,
    callbacks: Mutex<HashMap<sys::MaaSinkId, usize>>,
    event_sinks: Mutex<HashMap<sys::MaaSinkId, usize>>,
}

unsafe impl Send for ControllerInner {}
unsafe impl Sync for ControllerInner {}

// Controller is Send/Sync because it holds Arc<ControllerInner> which is Send/Sync
unsafe impl Send for Controller {}
unsafe impl Sync for Controller {}

impl std::fmt::Debug for Controller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Controller")
            .field("handle", &self.inner.handle)
            .finish()
    }
}

impl common::BrowserConnection {
    // Native calls borrow all strings only until they return.
    pub(crate) fn with_raw<T>(
        &self,
        call: impl FnOnce(&sys::MaaBrowserConnection) -> MaaResult<T>,
    ) -> MaaResult<T> {
        use std::ptr::null;
        let mut raw = sys::MaaBrowserConnection {
            mode: sys::MaaBrowserConnectionModeEnum_MaaBrowserConnectionMode_Attach as i32,
            user_data_dir: null(),
            endpoint: null(),
            url: null(),
            executable: null(),
            headless: 0,
            width: 0,
            height: 0,
        };
        let (dir, exe, address);
        match self {
            Self::Attach { user_data_dir } => {
                dir = user_data_dir.as_deref().map(CString::new).transpose()?;
                raw.user_data_dir = dir.as_ref().map_or(null(), |s| s.as_ptr());
            }
            Self::Endpoint { endpoint } => {
                address = CString::new(endpoint.as_str())?;
                raw.mode =
                    sys::MaaBrowserConnectionModeEnum_MaaBrowserConnectionMode_Endpoint as i32;
                raw.endpoint = address.as_ptr();
            }
            Self::Launch {
                url,
                executable,
                user_data_dir,
                headless,
                width,
                height,
            } => {
                match (width, height) {
                    (Some(w @ 1..=16384), Some(h @ 1..=16384)) => {
                        raw.width = *w;
                        raw.height = *h;
                    }
                    (None, None) => {}
                    _ => {
                        return Err(MaaError::InvalidConfig(
                            "Browser width and height must both be in 1..=16384".into(),
                        ));
                    }
                }
                dir = user_data_dir.as_deref().map(CString::new).transpose()?;
                exe = executable.as_deref().map(CString::new).transpose()?;
                address = CString::new(url.as_str())?;
                raw.mode = sys::MaaBrowserConnectionModeEnum_MaaBrowserConnectionMode_Launch as i32;
                raw.url = address.as_ptr();
                raw.user_data_dir = dir.as_ref().map_or(null(), |s| s.as_ptr());
                raw.executable = exe.as_ref().map_or(null(), |s| s.as_ptr());
                raw.headless = *headless as u8;
            }
        }
        call(&raw)
    }
}

impl Controller {
    /// Use an enumerated target for Attach or Endpoint, and an empty target for Launch.
    /// Launch opens the URL on connection and closes the owned browser on destruction.
    pub fn new_browser(
        target_id: &str,
        connection: &common::BrowserConnection,
        input: common::BrowserInputMethod,
    ) -> MaaResult<Self> {
        let target = CString::new(target_id)?;
        if target_id.is_empty() != matches!(connection, common::BrowserConnection::Launch { .. }) {
            return Err(MaaError::InvalidConfig(
                "Only Launch takes an empty browser target".into(),
            ));
        }
        connection.with_raw(|raw| {
            #[cfg(feature = "dynamic")]
            let create = sys::loaded_library()
                .and_then(|lib| lib.MaaBrowserControllerCreate.as_ref().ok())
                .ok_or_else(|| {
                    MaaError::InvalidArgument("Browser is unavailable in this runtime".into())
                })?;
            #[cfg(not(feature = "dynamic"))]
            let create = sys::MaaBrowserControllerCreate;
            Self::from_handle(unsafe { create(target.as_ptr(), raw, input as u64) })
        })
    }

    /// Create a new ADB controller for Android device control.
    ///
    /// # Arguments
    /// * `adb_path` - Path to the ADB executable
    /// * `address` - Device address (e.g., "127.0.0.1:5555" or "emulator-5554")
    /// * `config` - JSON configuration string for advanced options
    /// * `agent_path` - Path to MaaAgent binary; pass `""` to use current directory (may return `Err` if resolution fails).
    #[cfg(feature = "adb")]
    pub fn new_adb(
        adb_path: &str,
        address: &str,
        config: &str,
        agent_path: &str,
    ) -> MaaResult<Self> {
        Self::create_adb(
            adb_path,
            address,
            sys::MaaAdbScreencapMethod_Default as sys::MaaAdbScreencapMethod,
            sys::MaaAdbInputMethod_Default as sys::MaaAdbInputMethod,
            config,
            agent_path,
        )
    }

    /// Resolves to the current directory if the string is empty; otherwise, uses it as-is. Returns Err if parsing fails.
    #[cfg(feature = "adb")]
    fn resolve_agent_path(agent_path: &str) -> MaaResult<String> {
        if !agent_path.is_empty() {
            return Ok(agent_path.to_string());
        }
        let cur = std::env::current_dir().map_err(|e| {
            MaaError::InvalidArgument(format!("agent_path empty and current_dir failed: {}", e))
        })?;
        let s = cur.to_str().ok_or_else(|| {
            MaaError::InvalidArgument(
                "agent_path empty and current directory is not valid UTF-8".to_string(),
            )
        })?;
        Ok(s.to_string())
    }

    #[cfg(feature = "adb")]
    pub(crate) fn create_adb(
        adb_path: &str,
        address: &str,
        screencap_method: sys::MaaAdbScreencapMethod,
        input_method: sys::MaaAdbInputMethod,
        config: &str,
        agent_path: &str,
    ) -> MaaResult<Self> {
        let path = Self::resolve_agent_path(agent_path)?;
        let c_adb = CString::new(adb_path)?;
        let c_addr = CString::new(address)?;
        let c_cfg = CString::new(config)?;
        let c_agent = CString::new(path.as_str())?;

        let handle = unsafe {
            sys::MaaAdbControllerCreate(
                c_adb.as_ptr(),
                c_addr.as_ptr(),
                screencap_method,
                input_method,
                c_cfg.as_ptr(),
                c_agent.as_ptr(),
            )
        };

        if let Some(ptr) = NonNull::new(handle) {
            Ok(Self::new_owned(ptr))
        } else {
            Err(MaaError::FrameworkError(-1))
        }
    }

    /// Create an unconnected HarmonyOS controller using the supplied HDC executable.
    ///
    /// Prefer [`HarmonyOSControllerBuilder`] for the standard options. This
    /// constructor allows overriding `config` and `agent_path`, which are
    /// reserved in MaaFramework 6.1. `config` must be a JSON object or this
    /// returns [`MaaError::InvalidConfig`].
    ///
    /// An empty serial selects the only attached device. Independent touch
    /// down/move/up and key down/up are not supported. MaaFramework does not
    /// distribute HDC.
    pub fn new_harmonyos(
        hdc_path: &str,
        serial: &str,
        screencap: common::HarmonyOSScreencapMethod,
        input: common::HarmonyOSInputMethod,
        config: &str,
        agent_path: &str,
    ) -> MaaResult<Self> {
        serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(config).map_err(
            |_| MaaError::InvalidConfig("HarmonyOS config must be a JSON object".into()),
        )?;
        let path = CString::new(hdc_path)?;
        let serial = CString::new(serial)?;
        let config = CString::new(config)?;
        let agent = CString::new(agent_path)?;
        #[cfg(feature = "dynamic")]
        let create = sys::loaded_library()
            .and_then(|lib| lib.MaaHarmonyOSControllerCreate.as_ref().ok())
            .ok_or_else(|| {
                MaaError::InvalidArgument("HarmonyOS is unavailable in this runtime".into())
            })?;
        #[cfg(not(feature = "dynamic"))]
        let create = sys::MaaHarmonyOSControllerCreate;
        let handle = unsafe {
            create(
                path.as_ptr(),
                serial.as_ptr(),
                screencap.bits(),
                input.bits(),
                config.as_ptr(),
                agent.as_ptr(),
            )
        };
        Self::from_handle(handle)
    }

    /// Create an unconnected controller for an IPC Controller Provider.
    ///
    /// `connection` is the Provider's JSON descriptor containing a loopback TCP
    /// endpoint and token. Treat it as a credential. Call [`Self::post_connection`]
    /// and wait for [`common::MaaStatus::SUCCEEDED`] before binding a tasker or
    /// issuing operations. The caller manages the external Provider's lifetime.
    pub fn new_ipc(connection: &str) -> MaaResult<Self> {
        Self::ipc_handle(connection).map(Self::new_owned)
    }

    fn ipc_handle(connection: &str) -> MaaResult<NonNull<sys::MaaController>> {
        // NulError retains its input, which would expose the token through Debug.
        let connection = CString::new(connection).map_err(|_| {
            MaaError::InvalidArgument("IPC connection descriptor contains a NUL byte".into())
        })?;
        #[cfg(feature = "dynamic")]
        let create = sys::loaded_library()
            .and_then(|lib| lib.MaaIpcControllerCreate.as_ref().ok())
            .ok_or_else(|| {
                MaaError::InvalidArgument("IPC is unavailable in this runtime".into())
            })?;
        #[cfg(not(feature = "dynamic"))]
        let create = sys::MaaIpcControllerCreate;
        NonNull::new(unsafe { create(connection.as_ptr()) }).ok_or(MaaError::FrameworkError(-1))
    }

    /// Create an unconnected IPC controller that owns the Windows child session.
    ///
    /// Call [`Self::post_connection`] and wait for [`common::MaaStatus::SUCCEEDED`]
    /// before using the controller. It controls the entire child desktop, not an
    /// individual app window. The IPC protocol does not support `BindTarget`.
    /// Keeps the bundled Provider alive until the last controller or bound
    /// tasker releases it.
    #[cfg(feature = "toolkit")]
    pub fn from_win32_child_session(session: crate::toolkit::Win32ChildSession) -> MaaResult<Self> {
        let handle = Self::ipc_handle(session.connection())?;
        Ok(Self::new_with_backing(handle, Some(Arc::new(session))))
    }

    /// Create a Win32 controller. Pass a null window handle to use the desktop
    /// or select a window later with a `BindTarget` pipeline action.
    #[cfg(feature = "win32")]
    pub fn new_win32(
        hwnd: *mut c_void,
        screencap_method: sys::MaaWin32ScreencapMethod,
        mouse_method: sys::MaaWin32InputMethod,
        keyboard_method: sys::MaaWin32InputMethod,
    ) -> MaaResult<Self> {
        let handle = unsafe {
            sys::MaaWin32ControllerCreate(hwnd, screencap_method, mouse_method, keyboard_method)
        };

        Self::from_handle(handle)
    }

    /// Create a macOS controller for a native window, including iOS apps running on macOS.
    ///
    /// `window_id` is the target `CGWindowID` (`0` selects the desktop).
    /// Select a single screencap method and a single input method.
    ///
    /// The experimental `MaaMacOSInputMethod_Gesture` input method requires
    /// MaaFramework v6.1.0-beta.2 or newer and macOS Accessibility permission.
    /// It targets native iOS apps without PlayCover, supports background
    /// gestures for contact 0 only, and does not support scrolling or hovering.
    /// ScreenCaptureKit requires macOS 14 or newer and separate Screen Recording permission.
    ///
    /// ```no_run
    /// use maa_framework::{controller::Controller, sys};
    ///
    /// # fn connect(window_id: u32) -> maa_framework::MaaResult<()> {
    /// let controller = Controller::new_macos(
    ///     window_id,
    ///     sys::MaaMacOSScreencapMethod_ScreenCaptureKit.into(),
    ///     sys::MaaMacOSInputMethod_Gesture.into(),
    /// )?;
    /// let id = controller.post_connection()?;
    /// assert!(controller.wait(id).succeeded());
    /// # Ok(())
    /// # }
    /// ```
    pub fn new_macos(
        window_id: u32,
        screencap_method: sys::MaaMacOSScreencapMethod,
        input_method: sys::MaaMacOSInputMethod,
    ) -> MaaResult<Self> {
        let handle =
            unsafe { sys::MaaMacOSControllerCreate(window_id, screencap_method, input_method) };

        Self::from_handle(handle)
    }

    /// Create a new Android native controller.
    ///
    /// The config is serialized to JSON and passed to
    /// `MaaAndroidNativeControllerCreate`. You can pass either a
    /// [`common::AndroidNativeControllerConfig`] value or any other serializable
    /// type that matches the expected JSON schema.
    pub fn new_android_native<T: Serialize>(config: &T) -> MaaResult<Self> {
        let config_json = serde_json::to_string(config).map_err(|e| {
            MaaError::InvalidConfig(format!(
                "Failed to serialize Android native controller config: {}",
                e
            ))
        })?;
        let c_config = CString::new(config_json)?;

        #[cfg(feature = "dynamic")]
        let handle = std::panic::catch_unwind(AssertUnwindSafe(|| unsafe {
            sys::MaaAndroidNativeControllerCreate(c_config.as_ptr())
        }))
        .map_err(|_| {
            MaaError::InvalidArgument(
                "Android native controller is not available in this MaaFramework build".to_string(),
            )
        })?;

        #[cfg(not(feature = "dynamic"))]
        let handle = unsafe { sys::MaaAndroidNativeControllerCreate(c_config.as_ptr()) };

        Self::from_handle(handle)
    }

    /// Create an iOS controller using a running XDeviceBridge server.
    ///
    /// Creation does not connect the device; call [`Self::post_connection`].
    /// XDeviceBridge owns pairing credentials and DDI setup.
    ///
    /// # Arguments
    /// * `udid` - Device UDID (required)
    /// * `screencap_methods` - Permitted capture backends
    /// * `connection_method` - Transport selection
    /// * `config` - Serialized to JSON: `server_port`, `wifi_address`, `wifi_port`,
    ///   `shared_control`, `max_bitrate`, `max_fps` and `hardware_decode`
    pub fn new_ios<T: Serialize>(
        udid: &str,
        screencap_methods: common::IosScreencapMethod,
        connection_method: common::IosConnectionMethod,
        config: &T,
    ) -> MaaResult<Self> {
        if udid.is_empty() {
            return Err(MaaError::InvalidArgument("iOS UDID is empty".to_string()));
        }
        let config_json = serde_json::to_string(config).map_err(|e| {
            MaaError::InvalidConfig(format!("Failed to serialize iOS controller config: {}", e))
        })?;
        let c_udid = CString::new(udid)?;
        let c_config = CString::new(config_json)?;
        let handle = unsafe {
            sys::MaaIOSControllerCreate(
                c_udid.as_ptr(),
                screencap_methods.bits(),
                connection_method as sys::MaaIOSConnectionMethod,
                c_config.as_ptr(),
            )
        };
        Self::from_handle(handle)
    }

    /// Create a new PlayCover controller for iOS app control on macOS.
    ///
    /// Supports multiple contacts through the `post_touch_*` methods with compatible PlayTools.
    pub fn new_playcover(address: &str, uuid: &str) -> MaaResult<Self> {
        let c_addr = CString::new(address)?;
        let c_uuid = CString::new(uuid)?;
        let handle = unsafe { sys::MaaPlayCoverControllerCreate(c_addr.as_ptr(), c_uuid.as_ptr()) };

        Self::from_handle(handle)
    }

    /// Create a new controller for native Linux applications.
    ///
    /// The config is serialized to JSON and passed to `MaaLinuxControllerCreate`.
    /// You can pass either a [`common::LinuxControllerConfig`] value or any other
    /// serializable type that matches the expected JSON schema.
    ///
    /// The underlying controller is only available on Linux.
    pub fn new_linux<T: Serialize>(config: &T) -> MaaResult<Self> {
        let config_json = serde_json::to_string(config).map_err(|e| {
            MaaError::InvalidConfig(format!(
                "Failed to serialize Linux controller config: {}",
                e
            ))
        })?;
        let c_config = CString::new(config_json)?;
        let handle = unsafe { sys::MaaLinuxControllerCreate(c_config.as_ptr()) };

        Self::from_handle(handle)
    }

    /// Create a new WlRoots controller for apps running in wlroots compositor on Linux.
    ///
    /// # Arguments
    /// * `wlr_socket_path` - Wayland socket path
    #[allow(deprecated)]
    #[deprecated(note = "Use `Controller::new_linux` instead")]
    pub fn new_wlroots(wlr_socket_path: &str) -> MaaResult<Self> {
        Self::new_wlroots_with_vk_code(wlr_socket_path, false)
    }

    /// Create a new WlRoots controller for apps running in wlroots compositor on Linux.
    ///
    /// # Arguments
    /// * `wlr_socket_path` - Wayland socket path
    /// * `use_win32_vk_code` - Interpret key codes as Win32 Virtual-Key codes and translate
    ///   them to Linux evdev codes internally when set to `true`
    #[deprecated(note = "Use `Controller::new_linux` instead")]
    pub fn new_wlroots_with_vk_code(
        wlr_socket_path: &str,
        use_win32_vk_code: bool,
    ) -> MaaResult<Self> {
        let c_path = CString::new(wlr_socket_path)?;
        let handle = unsafe {
            sys::MaaWlRootsControllerCreate(c_path.as_ptr(), use_win32_vk_code as sys::MaaBool)
        };

        Self::from_handle(handle)
    }

    /// Create a new KWin / Linux Wayland controller.
    ///
    /// Despite its name, this controller works with any Wayland compositor that implements
    /// the XDG Screencast Portal (e.g. GNOME), provided the kernel supports uinput.
    ///
    /// Screencap is provided by PipeWire / xdg-desktop-portal and input is simulated
    /// through `/dev/uinput`.
    ///
    /// # Arguments
    /// * `device_node` - The uinput device node path (e.g. `/dev/uinput`)
    /// * `screen_width` - The screen width in pixels
    /// * `screen_height` - The screen height in pixels
    ///
    /// # Notes
    /// * Requires PipeWire 1.0+ and xdg-desktop-portal.
    /// * Requires user authorization via the screen sharing dialog (xdg-desktop-portal).
    /// * Requires write permission to `/dev/uinput` (typically via the `input` group).
    ///
    /// Only available on Linux: the underlying `MaaKWinControllerCreate` symbol is
    /// not exported by the Windows/macOS builds of MaaFramework.
    #[cfg(target_os = "linux")]
    #[allow(deprecated)]
    #[deprecated(note = "Use `Controller::new_linux` instead")]
    pub fn new_kwin(device_node: &str, screen_width: i32, screen_height: i32) -> MaaResult<Self> {
        Self::new_kwin_with_vk_code(device_node, screen_width, screen_height, false)
    }

    /// Create a new KWin / Linux Wayland controller.
    ///
    /// Same as [`new_kwin`](Self::new_kwin), but lets you control how key codes are
    /// interpreted.
    ///
    /// # Arguments
    /// * `device_node` - The uinput device node path (e.g. `/dev/uinput`)
    /// * `screen_width` - The screen width in pixels
    /// * `screen_height` - The screen height in pixels
    /// * `use_win32_vk_code` - Interpret key codes as Win32 Virtual-Key codes and translate
    ///   them to Linux evdev codes internally when set to `true`
    #[cfg(target_os = "linux")]
    #[deprecated(note = "Use `Controller::new_linux` instead")]
    pub fn new_kwin_with_vk_code(
        device_node: &str,
        screen_width: i32,
        screen_height: i32,
        use_win32_vk_code: bool,
    ) -> MaaResult<Self> {
        let c_node = CString::new(device_node)?;
        let handle = unsafe {
            sys::MaaKWinControllerCreate(
                c_node.as_ptr(),
                screen_width,
                screen_height,
                use_win32_vk_code as sys::MaaBool,
            )
        };

        Self::from_handle(handle)
    }

    /// Create a custom controller with user-defined callbacks.
    #[cfg(feature = "custom")]
    pub fn new_custom<T: crate::custom_controller::CustomControllerCallback + 'static>(
        callback: T,
    ) -> MaaResult<Self> {
        let state: Arc<Box<dyn crate::custom_controller::CustomControllerCallback>> =
            Arc::new(Box::new(callback));
        let callbacks = crate::custom_controller::get_callbacks();
        let cb_ptr = Arc::as_ptr(&state).cast_mut().cast();
        #[cfg(feature = "dynamic")]
        let library = sys::loaded_library()
            .ok_or_else(|| MaaError::InvalidArgument("MaaFramework library not loaded".into()))?;
        #[cfg(not(feature = "dynamic"))]
        let handle = unsafe {
            sys::MaaCustomControllerCreateV2(
                callbacks,
                cb_ptr,
                sys::MAA_CUSTOM_CONTROLLER_ABI_VERSION,
                std::mem::size_of_val(callbacks) as sys::MaaSize,
            )
        };
        #[cfg(feature = "dynamic")]
        let handle = match &library.MaaCustomControllerCreateV2 {
            Ok(create) => unsafe {
                create(
                    callbacks,
                    cb_ptr,
                    sys::MAA_CUSTOM_CONTROLLER_ABI_VERSION,
                    std::mem::size_of_val(callbacks) as sys::MaaSize,
                )
            },
            // Libraries with replay support share this 21-slot legacy callback layout.
            Err(_) if library.MaaReplayControllerCreate.is_ok() => unsafe {
                sys::MaaCustomControllerCreate(std::ptr::from_ref(callbacks).cast_mut(), cb_ptr)
            },
            Err(_) => {
                return Err(MaaError::InvalidArgument(
                    "Incompatible custom controller ABI".into(),
                ));
            }
        };
        NonNull::new(handle)
            .map(|ptr| Self::new_with_backing(ptr, Some(state)))
            .ok_or(MaaError::FrameworkError(-1))
    }

    /// Load a native control unit from its UTF-8 library path and JSON configuration.
    ///
    /// # Safety
    ///
    /// Loading the library executes its native code. The caller must ensure
    /// the library is trusted and implements the MaaFramework control unit ABI.
    pub unsafe fn new_custom_from_library(
        library_path: &str,
        config: &serde_json::Map<String, serde_json::Value>,
    ) -> MaaResult<Self> {
        let path = CString::new(library_path)?;
        let config = CString::new(serde_json::to_string(config)?)?;
        #[cfg(feature = "dynamic")]
        let create = sys::loaded_library()
            .and_then(|lib| lib.MaaCustomControllerCreateFromLibrary.as_ref().ok())
            .ok_or_else(|| {
                MaaError::InvalidArgument(
                    "Native controller libraries are unavailable in this runtime".into(),
                )
            })?;
        #[cfg(not(feature = "dynamic"))]
        let create = sys::MaaCustomControllerCreateFromLibrary;
        let handle = unsafe { create(path.as_ptr(), config.as_ptr()) };
        Self::from_handle(handle)
    }

    /// Helper to create controller from raw handle.
    fn from_handle(handle: *mut sys::MaaController) -> MaaResult<Self> {
        if let Some(ptr) = NonNull::new(handle) {
            Ok(Self::new_owned(ptr))
        } else {
            Err(MaaError::FrameworkError(-1))
        }
    }

    fn new_owned(handle: NonNull<sys::MaaController>) -> Self {
        Self::new_with_backing(handle, None)
    }

    fn new_with_backing(
        handle: NonNull<sys::MaaController>,
        backing: Option<Arc<dyn Send + Sync>>,
    ) -> Self {
        Self {
            inner: Arc::new(ControllerInner {
                handle,
                owns_handle: true,
                _backing: backing,
                callbacks: Mutex::new(HashMap::new()),
                event_sinks: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// Post a click action at the specified coordinates.
    ///
    /// Coordinates are in the scaled space of [`Self::cached_image`]; the framework maps them back to raw device pixels.
    pub fn post_click(&self, x: i32, y: i32) -> MaaResult<common::MaaId> {
        let id = unsafe { sys::MaaControllerPostClick(self.inner.handle.as_ptr(), x, y) };
        Ok(id)
    }

    /// Post a screenshot capture request.
    pub fn post_screencap(&self) -> MaaResult<common::MaaId> {
        let id = unsafe { sys::MaaControllerPostScreencap(self.inner.handle.as_ptr()) };
        Ok(id)
    }

    /// Post a click action with contact and pressure parameters.
    ///
    /// # Arguments
    /// * `x`, `y` - Click coordinates
    /// * `contact` - Contact/finger index (for multi-touch)
    /// * `pressure` - Touch pressure (1 = normal)
    pub fn post_click_v2(
        &self,
        x: i32,
        y: i32,
        contact: i32,
        pressure: i32,
    ) -> MaaResult<common::MaaId> {
        let id = unsafe {
            sys::MaaControllerPostClickV2(self.inner.handle.as_ptr(), x, y, contact, pressure)
        };
        Ok(id)
    }

    /// Post a swipe action from one point to another.
    ///
    /// # Arguments
    /// * `x1`, `y1` - Start coordinates
    /// * `x2`, `y2` - End coordinates
    /// * `duration` - Swipe duration in milliseconds
    pub fn post_swipe(
        &self,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        duration: i32,
    ) -> MaaResult<common::MaaId> {
        let id = unsafe {
            sys::MaaControllerPostSwipe(self.inner.handle.as_ptr(), x1, y1, x2, y2, duration)
        };
        Ok(id)
    }

    /// Post a key click action.
    ///
    /// # Arguments
    /// * `keycode` - Virtual key code (ADB keycode for Android, VK for Win32)
    pub fn post_click_key(&self, keycode: i32) -> MaaResult<common::MaaId> {
        let id = unsafe { sys::MaaControllerPostClickKey(self.inner.handle.as_ptr(), keycode) };
        Ok(id)
    }

    /// Alias for [`post_click_key`](Self::post_click_key).
    #[deprecated(note = "Use post_click_key instead")]
    pub fn post_press(&self, keycode: i32) -> MaaResult<common::MaaId> {
        self.post_click_key(keycode)
    }

    /// Post a text input action.
    ///
    /// # Arguments
    /// * `text` - Text to input
    pub fn post_input_text(&self, text: &str) -> MaaResult<common::MaaId> {
        let c_text = CString::new(text)?;
        let id =
            unsafe { sys::MaaControllerPostInputText(self.inner.handle.as_ptr(), c_text.as_ptr()) };
        Ok(id)
    }

    /// Post a shell command execution on controllers that support shell access.
    ///
    /// On HarmonyOS, success means HDC completed the transport. It does not
    /// reflect the exit status of the command on the device.
    ///
    /// # Arguments
    /// * `cmd` - Shell command to execute
    /// * `timeout` - Timeout in milliseconds
    pub fn post_shell(&self, cmd: &str, timeout: i64) -> MaaResult<common::MaaId> {
        let c_cmd = CString::new(cmd)?;
        let id = unsafe {
            sys::MaaControllerPostShell(self.inner.handle.as_ptr(), c_cmd.as_ptr(), timeout)
        };
        Ok(id)
    }

    /// Post a touch down event.
    ///
    /// # Arguments
    /// * `contact` - Contact/finger index
    /// * `x`, `y` - Touch coordinates
    /// * `pressure` - Touch pressure
    pub fn post_touch_down(
        &self,
        contact: i32,
        x: i32,
        y: i32,
        pressure: i32,
    ) -> MaaResult<common::MaaId> {
        let id = unsafe {
            sys::MaaControllerPostTouchDown(self.inner.handle.as_ptr(), contact, x, y, pressure)
        };
        Ok(id)
    }

    /// Post a touch move event.
    ///
    /// # Arguments
    /// * `contact` - Contact/finger index
    /// * `x`, `y` - New touch coordinates
    /// * `pressure` - Touch pressure
    pub fn post_touch_move(
        &self,
        contact: i32,
        x: i32,
        y: i32,
        pressure: i32,
    ) -> MaaResult<common::MaaId> {
        let id = unsafe {
            sys::MaaControllerPostTouchMove(self.inner.handle.as_ptr(), contact, x, y, pressure)
        };
        Ok(id)
    }

    /// Post a touch up event.
    ///
    /// # Arguments
    /// * `contact` - Contact/finger index to release
    pub fn post_touch_up(&self, contact: i32) -> MaaResult<common::MaaId> {
        let id = unsafe { sys::MaaControllerPostTouchUp(self.inner.handle.as_ptr(), contact) };
        Ok(id)
    }

    /// Post a relative movement action on controllers that support it.
    ///
    /// # Arguments
    /// * `dx` - Relative horizontal movement offset
    /// * `dy` - Relative vertical movement offset
    pub fn post_relative_move(&self, dx: i32, dy: i32) -> MaaResult<common::MaaId> {
        let id = unsafe { sys::MaaControllerPostRelativeMove(self.inner.handle.as_ptr(), dx, dy) };
        Ok(id)
    }

    /// Returns the underlying raw controller handle.
    ///
    /// Keep this controller alive while native callers use the handle, including
    /// any control units they retain from it through the raw C API.
    #[inline]
    pub fn raw(&self) -> *mut sys::MaaController {
        self.inner.handle.as_ptr()
    }

    // === Connection ===

    /// Post a connection request to the device.
    ///
    /// Returns a job ID that can be used with [`wait`](Self::wait) to block until connected.
    pub fn post_connection(&self) -> MaaResult<common::MaaId> {
        let id = unsafe { sys::MaaControllerPostConnection(self.inner.handle.as_ptr()) };
        Ok(id)
    }

    /// Returns `true` if the controller is connected to the device.
    pub fn connected(&self) -> bool {
        unsafe { sys::MaaControllerConnected(self.inner.handle.as_ptr()) != 0 }
    }

    /// Gets the unique identifier (UUID) of the connected device.
    pub fn uuid(&self) -> MaaResult<String> {
        let buffer = crate::buffer::MaaStringBuffer::new()?;
        let ret = unsafe { sys::MaaControllerGetUuid(self.inner.handle.as_ptr(), buffer.as_ptr()) };
        if ret != 0 {
            Ok(buffer.to_string())
        } else {
            Err(MaaError::FrameworkError(0))
        }
    }

    /// Gets the controller information as a JSON value.
    ///
    /// Returns controller-specific information including type, constructor parameters
    /// and current state. The returned JSON always contains a "type" field.
    pub fn info(&self) -> MaaResult<serde_json::Value> {
        let buffer = crate::buffer::MaaStringBuffer::new()?;
        let ret = unsafe { sys::MaaControllerGetInfo(self.inner.handle.as_ptr(), buffer.as_ptr()) };
        if ret != 0 {
            serde_json::from_str(&buffer.to_string()).map_err(|e| {
                MaaError::InvalidArgument(format!("Failed to parse controller info: {}", e))
            })
        } else {
            Err(MaaError::FrameworkError(0))
        }
    }

    /// Gets the device screen resolution as (width, height).
    pub fn resolution(&self) -> MaaResult<(i32, i32)> {
        let mut width: i32 = 0;
        let mut height: i32 = 0;
        let ret = unsafe {
            sys::MaaControllerGetResolution(self.inner.handle.as_ptr(), &mut width, &mut height)
        };
        if ret != 0 {
            Ok((width, height))
        } else {
            Err(MaaError::FrameworkError(0))
        }
    }

    // === Swipe V2 ===

    /// Post a swipe action with contact and pressure parameters.
    ///
    /// # Arguments
    /// * `x1`, `y1` - Start coordinates
    /// * `x2`, `y2` - End coordinates
    /// * `duration` - Swipe duration in milliseconds
    /// * `contact` - Contact/finger index
    /// * `pressure` - Touch pressure
    pub fn post_swipe_v2(
        &self,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        duration: i32,
        contact: i32,
        pressure: i32,
    ) -> MaaResult<common::MaaId> {
        let id = unsafe {
            sys::MaaControllerPostSwipeV2(
                self.inner.handle.as_ptr(),
                x1,
                y1,
                x2,
                y2,
                duration,
                contact,
                pressure,
            )
        };
        Ok(id)
    }

    // === Key control ===

    /// Post a key down event.
    pub fn post_key_down(&self, keycode: i32) -> MaaResult<common::MaaId> {
        let id = unsafe { sys::MaaControllerPostKeyDown(self.inner.handle.as_ptr(), keycode) };
        Ok(id)
    }

    /// Post a key up event.
    pub fn post_key_up(&self, keycode: i32) -> MaaResult<common::MaaId> {
        let id = unsafe { sys::MaaControllerPostKeyUp(self.inner.handle.as_ptr(), keycode) };
        Ok(id)
    }

    // === App control ===

    /// Post a request to start an application.
    ///
    /// `intent` is a package name or activity for ADB and an executable path or
    /// command line for native Win32. An IPC Provider defines the format it accepts.
    /// With the bundled Windows Provider, pass a Windows command line that runs in
    /// the Provider's session. Prefer an absolute executable path and double-quote
    /// paths with spaces.
    ///
    /// Check the operation ID with [`Self::wait`]. A Provider's rejection produces
    /// [`common::MaaStatus::FAILED`]. Success from the bundled Windows Provider means
    /// the process started, not that its window is ready.
    pub fn post_start_app(&self, intent: &str) -> MaaResult<common::MaaId> {
        let c_intent = CString::new(intent)?;
        let id = unsafe {
            sys::MaaControllerPostStartApp(self.inner.handle.as_ptr(), c_intent.as_ptr())
        };
        Ok(id)
    }

    /// Post a request to stop an application.
    ///
    /// `intent` is a package name for ADB and a process name for native Win32.
    /// For native Win32, an empty string stops the controller's window process.
    /// An IPC Provider defines the format it accepts. With the bundled Windows
    /// Provider, pass an executable name such as `Example.exe`, not an empty string
    /// or full path. It can stop multiple matches, all in its own Windows session.
    ///
    /// Check the operation ID with [`Self::wait`]. An IPC Provider's rejection
    /// produces [`common::MaaStatus::FAILED`], not a Rust error from this call.
    pub fn post_stop_app(&self, intent: &str) -> MaaResult<common::MaaId> {
        let c_intent = CString::new(intent)?;
        let id =
            unsafe { sys::MaaControllerPostStopApp(self.inner.handle.as_ptr(), c_intent.as_ptr()) };
        Ok(id)
    }

    // === Scroll ===

    /// Post a scroll action on controllers that support it.
    ///
    /// # Arguments
    /// * `dx` - Horizontal scroll delta (positive = right)
    /// * `dy` - Vertical scroll delta (positive = down)
    pub fn post_scroll(&self, dx: i32, dy: i32) -> MaaResult<common::MaaId> {
        let id = unsafe { sys::MaaControllerPostScroll(self.inner.handle.as_ptr(), dx, dy) };
        Ok(id)
    }

    // === Inactive ===

    /// Post an inactive request to the controller.
    ///
    /// Win32 restores window position (removes topmost) and unblocks user input.
    /// HarmonyOS attempts temporary-file cleanup without disconnecting. Other
    /// controllers do nothing.
    pub fn post_inactive(&self) -> MaaResult<common::MaaId> {
        let id = unsafe { sys::MaaControllerPostInactive(self.inner.handle.as_ptr()) };
        Ok(id)
    }

    // === Image ===

    /// Gets the most recently captured screenshot.
    pub fn cached_image(&self) -> MaaResult<crate::buffer::MaaImageBuffer> {
        let buffer = crate::buffer::MaaImageBuffer::new()?;
        let ret =
            unsafe { sys::MaaControllerCachedImage(self.inner.handle.as_ptr(), buffer.as_ptr()) };
        if ret != 0 {
            Ok(buffer)
        } else {
            Err(MaaError::FrameworkError(0))
        }
    }

    // === Shell output ===

    /// Gets the output from the most recent shell command.
    pub fn shell_output(&self) -> MaaResult<String> {
        let buffer = crate::buffer::MaaStringBuffer::new()?;
        let ret = unsafe {
            sys::MaaControllerGetShellOutput(self.inner.handle.as_ptr(), buffer.as_ptr())
        };
        if ret != 0 {
            Ok(buffer.to_string())
        } else {
            Err(MaaError::FrameworkError(0))
        }
    }

    // === Status ===

    /// Gets the status of a controller operation.
    pub fn status(&self, ctrl_id: common::MaaId) -> common::MaaStatus {
        let s = unsafe { sys::MaaControllerStatus(self.inner.handle.as_ptr(), ctrl_id) };
        common::MaaStatus(s)
    }

    /// Blocks until a controller operation completes.
    pub fn wait(&self, ctrl_id: common::MaaId) -> common::MaaStatus {
        let s = unsafe { sys::MaaControllerWait(self.inner.handle.as_ptr(), ctrl_id) };
        common::MaaStatus(s)
    }

    // === Screenshot options ===

    /// Sets the target long side for screenshot scaling.
    ///
    /// Resets the short-side and expand targets. Ignored while raw screenshot size is enabled.
    pub fn set_screenshot_target_long_side(&self, long_side: i32) -> MaaResult<()> {
        let mut val = long_side;
        let ret = unsafe {
            sys::MaaControllerSetOption(
                self.inner.handle.as_ptr(),
                sys::MaaCtrlOptionEnum_MaaCtrlOption_ScreenshotTargetLongSide as i32,
                &mut val as *mut _ as *mut c_void,
                std::mem::size_of::<i32>() as u64,
            )
        };
        common::check_bool(ret)
    }

    /// Sets the target short side for screenshot scaling.
    ///
    /// Resets the long-side and expand targets. Ignored while raw screenshot size is enabled.
    pub fn set_screenshot_target_short_side(&self, short_side: i32) -> MaaResult<()> {
        let mut val = short_side;
        let ret = unsafe {
            sys::MaaControllerSetOption(
                self.inner.handle.as_ptr(),
                sys::MaaCtrlOptionEnum_MaaCtrlOption_ScreenshotTargetShortSide as i32,
                &mut val as *mut _ as *mut c_void,
                std::mem::size_of::<i32>() as u64,
            )
        };
        common::check_bool(ret)
    }

    /// Scales screenshots to cover a reference size while preserving the source aspect ratio.
    ///
    /// Uses `max(width / raw_width, height / raw_height)`, so both output dimensions are at
    /// least the reference size (Unity Canvas Scaler's Expand mode). Both inputs must be positive.
    /// Resets the long-side and short-side targets. Ignored while raw screenshot size is enabled.
    pub fn set_screenshot_target_expand(&self, width: i32, height: i32) -> MaaResult<()> {
        let mut size = [width, height];
        let ret = unsafe {
            sys::MaaControllerSetOption(
                self.inner.handle.as_ptr(),
                sys::MaaCtrlOptionEnum_MaaCtrlOption_ScreenshotTargetExpand as i32,
                size.as_mut_ptr().cast(),
                std::mem::size_of_val(&size) as u64,
            )
        };
        common::check_bool(ret)
    }

    /// Sets whether to use raw (unscaled) screenshot resolution.
    pub fn set_screenshot_use_raw_size(&self, enable: bool) -> MaaResult<()> {
        let mut val: u8 = if enable { 1 } else { 0 };
        let ret = unsafe {
            sys::MaaControllerSetOption(
                self.inner.handle.as_ptr(),
                sys::MaaCtrlOptionEnum_MaaCtrlOption_ScreenshotUseRawSize as i32,
                &mut val as *mut _ as *mut c_void,
                std::mem::size_of::<u8>() as u64,
            )
        };
        common::check_bool(ret)
    }

    /// Sets the interpolation method used when resizing screenshots.
    ///
    /// Values correspond to OpenCV interpolation flags:
    /// 0 = INTER_NEAREST
    /// 1 = INTER_LINEAR
    /// 2 = INTER_CUBIC
    /// 3 = INTER_AREA
    /// 4 = INTER_LANCZOS4
    pub fn set_screenshot_resize_method(&self, method: i32) -> MaaResult<()> {
        let mut val = method;
        let ret = unsafe {
            sys::MaaControllerSetOption(
                self.inner.handle.as_ptr(),
                sys::MaaCtrlOptionEnum_MaaCtrlOption_ScreenshotResizeMethod as i32,
                &mut val as *mut _ as *mut c_void,
                std::mem::size_of::<i32>() as u64,
            )
        };
        common::check_bool(ret)
    }

    /// Sets whether to enable mouse-lock-follow mode.
    ///
    /// For Win32 controllers, useful for TPS/FPS games that lock the mouse
    /// to their window while running in the background.
    pub fn set_mouse_lock_follow(&self, enable: bool) -> MaaResult<()> {
        let mut val: u8 = if enable { 1 } else { 0 };
        let ret = unsafe {
            sys::MaaControllerSetOption(
                self.inner.handle.as_ptr(),
                sys::MaaCtrlOptionEnum_MaaCtrlOption_MouseLockFollow as i32,
                &mut val as *mut _ as *mut c_void,
                std::mem::size_of::<u8>() as u64,
            )
        };
        common::check_bool(ret)
    }

    /// Configure background managed key domain for Win32 controllers.
    ///
    /// Must be set before connection. After setting, matching ClickKey / LongPressKey / KeyDown / KeyUp
    /// operations automatically route through the background guardian path.
    /// Only supported by Win32 controllers; other controllers will fail.
    ///
    /// Pass an empty slice to clear managed keys.
    pub fn set_background_managed_keys(&self, keys: &[i32]) -> MaaResult<()> {
        let ret = unsafe {
            sys::MaaControllerSetOption(
                self.inner.handle.as_ptr(),
                sys::MaaCtrlOptionEnum_MaaCtrlOption_BackgroundManagedKeys as i32,
                keys.as_ptr() as *mut c_void,
                std::mem::size_of_val(keys) as u64,
            )
        };
        common::check_bool(ret)
    }

    // === New controller types ===

    pub fn new_dbg(read_path: &str) -> MaaResult<Self> {
        let c_read = CString::new(read_path)?;
        let handle = unsafe { sys::MaaDbgControllerCreate(c_read.as_ptr()) };
        Self::from_handle(handle)
    }

    /// Create a replay controller for replaying recorded controller operations.
    pub fn new_replay(recording_path: &str) -> MaaResult<Self> {
        let c_recording = CString::new(recording_path)?;
        let handle = unsafe { sys::MaaReplayControllerCreate(c_recording.as_ptr()) };
        Self::from_handle(handle)
    }

    /// Create a record controller that wraps another controller and records all operations.
    pub fn new_record(inner: &Controller, recording_path: &str) -> MaaResult<Self> {
        let c_recording = CString::new(recording_path)?;
        let handle = unsafe { sys::MaaRecordControllerCreate(inner.raw(), c_recording.as_ptr()) };

        if let Some(ptr) = NonNull::new(handle) {
            Ok(Self::new_with_backing(ptr, Some(inner.inner.clone())))
        } else {
            Err(MaaError::FrameworkError(-1))
        }
    }

    /// Create a virtual gamepad controller (Windows only).
    #[cfg(feature = "win32")]
    pub fn new_gamepad(
        hwnd: *mut c_void,
        gamepad_type: crate::common::GamepadType,
        screencap_method: crate::common::Win32ScreencapMethod,
    ) -> MaaResult<Self> {
        let handle = unsafe {
            sys::MaaGamepadControllerCreate(hwnd, gamepad_type as u64, screencap_method.bits())
        };
        Self::from_handle(handle)
    }

    // === EventSink ===

    /// Returns sink_id for later removal. Callback lifetime managed by caller.
    pub fn add_sink<F>(&self, callback: F) -> MaaResult<sys::MaaSinkId>
    where
        F: Fn(&str, &str) + Send + Sync + 'static,
    {
        let (cb_fn, cb_arg) = crate::callback::EventCallback::new(callback);
        let sink_id =
            unsafe { sys::MaaControllerAddSink(self.inner.handle.as_ptr(), cb_fn, cb_arg) };
        if sink_id != 0 {
            self.inner
                .callbacks
                .lock()
                .unwrap()
                .insert(sink_id, cb_arg as usize);
            Ok(sink_id)
        } else {
            unsafe { crate::callback::EventCallback::drop_callback(cb_arg) };
            Err(MaaError::FrameworkError(0))
        }
    }

    /// Register a strongly-typed event sink.
    ///
    /// This method registers an implementation of the [`EventSink`](crate::event_sink::EventSink) trait
    /// to receive structured notifications from this controller.
    ///
    /// # Arguments
    /// * `sink` - The event sink implementation (must be boxed).
    ///
    /// # Returns
    /// A `MaaSinkId` which can be used to manually remove the sink later via [`remove_sink`](Self::remove_sink).
    /// The sink will be automatically unregistered and dropped when the `Controller` is dropped.
    pub fn add_event_sink(
        &self,
        sink: Box<dyn crate::event_sink::EventSink>,
    ) -> MaaResult<sys::MaaSinkId> {
        let handle_id = self.inner.handle.as_ptr() as crate::common::MaaId;
        let (cb, arg) = crate::callback::EventCallback::new_sink(handle_id, sink);
        let id = unsafe { sys::MaaControllerAddSink(self.inner.handle.as_ptr(), cb, arg) };
        if id > 0 {
            self.inner
                .event_sinks
                .lock()
                .unwrap()
                .insert(id, arg as usize);
            Ok(id)
        } else {
            unsafe { crate::callback::EventCallback::drop_sink(arg) };
            Err(MaaError::FrameworkError(0))
        }
    }

    pub fn remove_sink(&self, sink_id: sys::MaaSinkId) {
        unsafe { sys::MaaControllerRemoveSink(self.inner.handle.as_ptr(), sink_id) };
        if let Some(ptr) = self.inner.callbacks.lock().unwrap().remove(&sink_id) {
            unsafe { crate::callback::EventCallback::drop_callback(ptr as *mut c_void) };
        } else if let Some(ptr) = self.inner.event_sinks.lock().unwrap().remove(&sink_id) {
            unsafe { crate::callback::EventCallback::drop_sink(ptr as *mut c_void) };
        }
    }

    pub fn clear_sinks(&self) {
        unsafe { sys::MaaControllerClearSinks(self.inner.handle.as_ptr()) };
        let mut callbacks = self.inner.callbacks.lock().unwrap();
        for (_, ptr) in callbacks.drain() {
            unsafe { crate::callback::EventCallback::drop_callback(ptr as *mut c_void) };
        }
        let mut event_sinks = self.inner.event_sinks.lock().unwrap();
        for (_, ptr) in event_sinks.drain() {
            unsafe { crate::callback::EventCallback::drop_sink(ptr as *mut c_void) };
        }
    }
}

impl Drop for ControllerInner {
    fn drop(&mut self) {
        unsafe {
            if self.owns_handle {
                sys::MaaControllerClearSinks(self.handle.as_ptr());
                let mut callbacks = self.callbacks.lock().unwrap();
                for (_, ptr) in callbacks.drain() {
                    crate::callback::EventCallback::drop_callback(ptr as *mut c_void);
                }
                let mut event_sinks = self.event_sinks.lock().unwrap();
                for (_, ptr) in event_sinks.drain() {
                    crate::callback::EventCallback::drop_sink(ptr as *mut c_void);
                }
                sys::MaaControllerDestroy(self.handle.as_ptr());
            }
        }
    }
}

/// Builder for ADB controller configuration.
///
/// Provides a fluent API for configuring ADB controllers with sensible defaults.
#[cfg(feature = "adb")]
pub struct AdbControllerBuilder {
    adb_path: String,
    address: String,
    screencap_methods: sys::MaaAdbScreencapMethod,
    input_methods: sys::MaaAdbInputMethod,
    config: String,
    agent_path: String,
}

#[cfg(feature = "adb")]
impl AdbControllerBuilder {
    /// Create a new builder with required ADB path and device address.
    pub fn new(adb_path: &str, address: &str) -> Self {
        Self {
            adb_path: adb_path.to_string(),
            address: address.to_string(),
            screencap_methods: sys::MaaAdbScreencapMethod_Default as sys::MaaAdbScreencapMethod,
            input_methods: sys::MaaAdbInputMethod_Default as sys::MaaAdbInputMethod,
            config: "{}".to_string(),
            agent_path: String::new(),
        }
    }

    /// Set the screencap methods to use.
    pub fn screencap_methods(mut self, methods: sys::MaaAdbScreencapMethod) -> Self {
        self.screencap_methods = methods;
        self
    }

    /// Set the input methods to use.
    pub fn input_methods(mut self, methods: sys::MaaAdbInputMethod) -> Self {
        self.input_methods = methods;
        self
    }

    /// Set additional configuration as JSON.
    pub fn config(mut self, config: &str) -> Self {
        self.config = config.to_string();
        self
    }

    /// Set the path to MaaAgentBinary.
    pub fn agent_path(mut self, path: &str) -> Self {
        self.agent_path = path.to_string();
        self
    }

    /// Build the controller with the configured options.
    pub fn build(self) -> MaaResult<Controller> {
        Controller::create_adb(
            &self.adb_path,
            &self.address,
            self.screencap_methods,
            self.input_methods,
            &self.config,
            &self.agent_path,
        )
    }
}

/// Builds a HarmonyOS controller with the default HDC capture and input methods.
///
/// You must supply the HDC executable. By default, the controller selects the
/// only attached device and passes an empty JSON object and empty agent path
/// for the reserved runtime options.
///
/// ```no_run
/// # fn main() -> maa_framework::MaaResult<()> {
/// use maa_framework::controller::HarmonyOSControllerBuilder;
///
/// # #[cfg(feature = "dynamic")]
/// # maa_framework::load_library(std::path::Path::new("MaaFramework.dll"))
/// #     .expect("load MaaFramework");
/// let controller = HarmonyOSControllerBuilder::new("hdc").build()?;
/// # Ok(())
/// # }
/// ```
pub struct HarmonyOSControllerBuilder {
    hdc_path: String,
    serial: String,
    screencap_methods: common::HarmonyOSScreencapMethod,
    input_methods: common::HarmonyOSInputMethod,
}

impl HarmonyOSControllerBuilder {
    /// Use the supplied HDC executable.
    pub fn new(hdc_path: &str) -> Self {
        Self {
            hdc_path: hdc_path.to_owned(),
            serial: String::new(),
            screencap_methods: Default::default(),
            input_methods: Default::default(),
        }
    }

    /// Select a device by serial. An empty serial selects the only attached device.
    pub fn serial(mut self, serial: &str) -> Self {
        self.serial = serial.to_owned();
        self
    }

    /// Set the permitted screencap methods.
    pub fn screencap_methods(mut self, methods: common::HarmonyOSScreencapMethod) -> Self {
        self.screencap_methods = methods;
        self
    }

    /// Set the permitted input methods.
    pub fn input_methods(mut self, methods: common::HarmonyOSInputMethod) -> Self {
        self.input_methods = methods;
        self
    }

    /// Create the unconnected controller. Call [`Controller::post_connection`] to connect.
    pub fn build(self) -> MaaResult<Controller> {
        Controller::new_harmonyos(
            &self.hdc_path,
            &self.serial,
            self.screencap_methods,
            self.input_methods,
            "{}",
            "",
        )
    }
}

/// A borrowed reference to a Controller.
///
/// A read-only view obtained from a tasker. When Rust owns the bound controller,
/// the view keeps it alive across subsequent tasker rebindings.
pub struct ControllerRef<'a> {
    handle: *mut sys::MaaController,
    _owner: Option<Controller>,
    _marker: std::marker::PhantomData<&'a ()>,
}

impl<'a> std::fmt::Debug for ControllerRef<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ControllerRef")
            .field("handle", &self.handle)
            .finish()
    }
}

impl<'a> ControllerRef<'a> {
    pub(crate) fn from_ptr(
        handle: *mut sys::MaaController,
        owner: Option<Controller>,
    ) -> Option<Self> {
        if handle.is_null() {
            None
        } else {
            Some(Self {
                handle,
                _owner: owner,
                _marker: std::marker::PhantomData,
            })
        }
    }

    /// Check if connected.
    pub fn connected(&self) -> bool {
        unsafe { sys::MaaControllerConnected(self.handle) != 0 }
    }

    /// Get device UUID.
    pub fn uuid(&self) -> MaaResult<String> {
        let buffer = crate::buffer::MaaStringBuffer::new()?;
        let ret = unsafe { sys::MaaControllerGetUuid(self.handle, buffer.as_ptr()) };
        if ret != 0 {
            Ok(buffer.to_string())
        } else {
            Err(MaaError::FrameworkError(0))
        }
    }

    /// Get controller information as a JSON value.
    pub fn info(&self) -> MaaResult<serde_json::Value> {
        let buffer = crate::buffer::MaaStringBuffer::new()?;
        let ret = unsafe { sys::MaaControllerGetInfo(self.handle, buffer.as_ptr()) };
        if ret != 0 {
            serde_json::from_str(&buffer.to_string()).map_err(|e| {
                MaaError::InvalidArgument(format!("Failed to parse controller info: {}", e))
            })
        } else {
            Err(MaaError::FrameworkError(0))
        }
    }

    /// Get device resolution.
    pub fn resolution(&self) -> MaaResult<(i32, i32)> {
        let mut width: i32 = 0;
        let mut height: i32 = 0;
        let ret = unsafe { sys::MaaControllerGetResolution(self.handle, &mut width, &mut height) };
        if ret != 0 {
            Ok((width, height))
        } else {
            Err(MaaError::FrameworkError(0))
        }
    }

    /// Get operation status.
    pub fn status(&self, ctrl_id: common::MaaId) -> common::MaaStatus {
        let s = unsafe { sys::MaaControllerStatus(self.handle, ctrl_id) };
        common::MaaStatus(s)
    }

    /// Wait for operation to complete.
    pub fn wait(&self, ctrl_id: common::MaaId) -> common::MaaStatus {
        let s = unsafe { sys::MaaControllerWait(self.handle, ctrl_id) };
        common::MaaStatus(s)
    }

    /// Get cached screenshot.
    pub fn cached_image(&self) -> MaaResult<crate::buffer::MaaImageBuffer> {
        let buffer = crate::buffer::MaaImageBuffer::new()?;
        let ret = unsafe { sys::MaaControllerCachedImage(self.handle, buffer.as_ptr()) };
        if ret != 0 {
            Ok(buffer)
        } else {
            Err(MaaError::FrameworkError(0))
        }
    }

    /// Get raw handle.
    pub fn raw(&self) -> *mut sys::MaaController {
        self.handle
    }
}
