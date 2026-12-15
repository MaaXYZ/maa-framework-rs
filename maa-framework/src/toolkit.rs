//! Device discovery and configuration utilities.

use serde::{Deserialize, Serialize};

use crate::{MaaError, MaaResult, common, sys};
use std::ffi::{CStr, CString, c_void};
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};

/// Owns the bundled Windows Provider and its RDP child desktop.
/// Dropping the session stops the Provider and disconnects the desktop without
/// logging out or closing apps. Teardown waits for the native Provider to exit,
/// so release the last session owner on a worker thread if the UI must stay responsive.
#[cfg(feature = "toolkit")]
pub struct Win32ChildSession {
    handle: std::ptr::NonNull<sys::MaaToolkitWin32ChildSession>,
    connection: String,
}

// The native handle owns its own apartment thread. Only Drop touches it after startup.
#[cfg(feature = "toolkit")]
unsafe impl Send for Win32ChildSession {}
#[cfg(feature = "toolkit")]
unsafe impl Sync for Win32ChildSession {}

#[cfg(feature = "toolkit")]
impl Win32ChildSession {
    /// Start the Provider on the current user's Windows RDP child desktop.
    ///
    /// Call from a worker thread because Windows may prompt for sign-in.
    /// Requires `MaaControllerProvider.exe` alongside `MaaToolkit.dll`.
    /// Returns an error if the runtime or platform does not support child sessions.
    /// Use [`crate::controller::Controller::from_win32_child_session`] to let
    /// the resulting controller keep this session alive.
    pub fn start() -> MaaResult<Self> {
        #[cfg(feature = "dynamic")]
        {
            let lib = sys::loaded_library().ok_or_else(|| {
                MaaError::InvalidArgument("MaaFramework library not loaded".into())
            })?;
            // Check IPC up front so the sign-in prompt is not wasted on a Provider no controller can use.
            if lib.MaaToolkitWin32ChildSessionStartProvider.is_err()
                || lib.MaaToolkitWin32ChildSessionDestroy.is_err()
                || lib.MaaIpcControllerCreate.is_err()
            {
                return Err(MaaError::InvalidArgument(
                    "Child sessions require MaaFramework 6.1 with IPC".into(),
                ));
            }
        }
        let buffer = crate::buffer::MaaStringBuffer::new()?;
        let handle = std::ptr::NonNull::new(unsafe {
            sys::MaaToolkitWin32ChildSessionStartProvider(buffer.raw())
        })
        .ok_or(MaaError::DeviceConnectionFailed)?;
        let mut session = Self {
            handle,
            connection: String::new(),
        };
        let connection = std::str::from_utf8(buffer.as_bytes())?;
        if connection.is_empty() {
            return Err(MaaError::DeviceConnectionFailed);
        }
        session.connection = connection.to_owned();
        Ok(session)
    }

    /// The descriptor contains a per-launch token and should not be logged or persisted.
    /// If you pass it directly to [`crate::controller::Controller::new_ipc`], keep
    /// this session alive until the controller is no longer in use.
    pub fn connection(&self) -> &str {
        &self.connection
    }
}

#[cfg(feature = "toolkit")]
impl Drop for Win32ChildSession {
    fn drop(&mut self) {
        // The native destructor waits for the Provider's worker thread to stop.
        unsafe { sys::MaaToolkitWin32ChildSessionDestroy(self.handle.as_ptr()) }
    }
}

/// An online HarmonyOS device discovered through HDC.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HarmonyOSDevice {
    pub name: String,
    pub hdc_path: String,
    pub hdc_serial: String,
    pub screencap_methods: u64,
    pub input_methods: u64,
    pub config: String,
}

/// An HTTP(S) tab available to a browser controller.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserPage {
    pub target_id: String,
    pub title: String,
    pub url: String,
}

/// Information about a connected ADB device.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdbDevice {
    /// Device display name.
    pub name: String,
    /// Path to the ADB executable.
    pub adb_path: PathBuf,
    /// Device address (e.g., "127.0.0.1:5555").
    pub address: String,
    /// Supported screencap methods (bitflags).
    pub screencap_methods: u64,
    /// Supported input methods (bitflags).
    pub input_methods: u64,
    /// Device configuration as JSON.
    pub config: serde_json::Value,
}

/// Information about a discovered iOS device.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IosDevice {
    /// Device display name.
    pub name: String,
    /// Device UDID.
    pub udid: String,
    /// `discovered`, `paired` or `connected`; a record does not prove connectivity.
    pub state: String,
    /// Transport candidates with address, port, interface and pairing state.
    pub connections: Vec<serde_json::Value>,
    /// Supported screencap methods (bitflags).
    pub screencap_methods: u64,
}

/// Information about a desktop window or Wayland display.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopWindow {
    /// HWND on Windows, CGWindowID on macOS, or the display number in `wayland-<n>` on Linux.
    pub hwnd: usize,
    /// Window class on Windows, bundle ID on macOS, or Wayland socket path on Linux.
    pub class_name: String,
    /// Window title on Windows/macOS, or the `wayland-<n>` socket filename on Linux.
    pub window_name: String,
}

/// A gamescope instance discovered from the session.
///
/// Combines the display number, PipeWire capture node and libei (EIS) socket of
/// a single gamescope instance into one model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GamescopeInstance {
    /// Display number (`n` in `gamescope-<n>`).
    pub display_no: u32,
    /// PipeWire node ID. Usable as `pw_node_id` in
    /// [`crate::common::LinuxControllerConfig`]. `0` means no capture node.
    pub pipewire_node_id: u32,
    /// EIS socket path. Usable as `eis_socket_path` in
    /// [`crate::common::LinuxControllerConfig`]. Empty when no EIS socket exists.
    pub eis_socket_path: String,
}

/// macOS system permission types used by toolkit helpers.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MacOSPermission {
    /// Screen recording / screen capture permission.
    ScreenCapture = sys::MaaMacOSPermissionEnum_MaaMacOSPermissionScreenCapture as i32,
    /// Accessibility permission for input simulation.
    Accessibility = sys::MaaMacOSPermissionEnum_MaaMacOSPermissionAccessibility as i32,
}

/// Toolkit utilities for device discovery and configuration.
pub struct Toolkit;

static AGENT_SERVER_INIT_OPTION_WARNING: Once = Once::new();

impl Toolkit {
    #[inline]
    fn unsupported(api: &str) -> MaaError {
        MaaError::UnsupportedInAgentServer(api.to_string())
    }

    fn maybe_warn_init_option_in_agent_server() {
        if std::env::var_os("MAA_RUST_WARN_AGENTSERVER_TOOLKIT_INIT").is_none() {
            return;
        }

        AGENT_SERVER_INIT_OPTION_WARNING.call_once(|| {
            eprintln!(
                "Warning: Toolkit::init_option is deprecated in AgentServer; only log_dir is applied."
            );
        });
    }

    /// Initialize MAA framework options.
    ///
    /// # Arguments
    /// * `user_path` - Path to user data directory
    /// * `default_config` - Default configuration JSON string
    pub fn init_option(user_path: &str, default_config: &str) -> MaaResult<()> {
        if crate::is_agent_server_context() {
            let _ = default_config;
            Self::maybe_warn_init_option_in_agent_server();
            let log_dir = Path::new(user_path).join("debug");
            return crate::configure_logging(log_dir.to_string_lossy().as_ref());
        }

        let c_path = CString::new(user_path)?;
        let c_config = CString::new(default_config)?;
        let ret = unsafe { sys::MaaToolkitConfigInitOption(c_path.as_ptr(), c_config.as_ptr()) };
        common::check_bool(ret)
    }

    /// Find connected ADB devices.
    ///
    /// Scans for all known Android emulators and connected ADB devices.
    ///
    /// # Returns
    /// List of discovered ADB devices with their configurations.
    pub fn find_adb_devices() -> MaaResult<Vec<AdbDevice>> {
        if crate::is_agent_server_context() {
            return Err(Self::unsupported("Toolkit::find_adb_devices"));
        }
        Self::find_adb_devices_impl(None)
    }

    /// Find connected ADB devices using a specific ADB binary.
    ///
    /// # Arguments
    /// * `adb_path` - Path to the ADB binary to use for discovery
    ///
    /// # Returns
    /// List of discovered ADB devices with their configurations.
    pub fn find_adb_devices_with_adb(adb_path: &str) -> MaaResult<Vec<AdbDevice>> {
        if crate::is_agent_server_context() {
            return Err(Self::unsupported("Toolkit::find_adb_devices_with_adb"));
        }
        Self::find_adb_devices_impl(Some(adb_path))
    }

    fn find_adb_devices_impl(specified_adb: Option<&str>) -> MaaResult<Vec<AdbDevice>> {
        let list = unsafe { sys::MaaToolkitAdbDeviceListCreate() };
        if list.is_null() {
            return Err(MaaError::NullPointer);
        }

        let _guard = AdbDeviceListGuard(list);

        unsafe {
            let ret = if let Some(adb_path) = specified_adb {
                let c_path = CString::new(adb_path)?;
                sys::MaaToolkitAdbDeviceFindSpecified(c_path.as_ptr(), list)
            } else {
                sys::MaaToolkitAdbDeviceFind(list)
            };
            common::check_bool(ret)?;

            let count = sys::MaaToolkitAdbDeviceListSize(list);
            let mut devices = Vec::with_capacity(count as usize);

            for i in 0..count {
                let device_ptr = sys::MaaToolkitAdbDeviceListAt(list, i);
                if device_ptr.is_null() {
                    continue;
                }

                let name = CStr::from_ptr(sys::MaaToolkitAdbDeviceGetName(device_ptr))
                    .to_string_lossy()
                    .into_owned();

                let adb_path_str = CStr::from_ptr(sys::MaaToolkitAdbDeviceGetAdbPath(device_ptr))
                    .to_string_lossy()
                    .into_owned();

                let address = CStr::from_ptr(sys::MaaToolkitAdbDeviceGetAddress(device_ptr))
                    .to_string_lossy()
                    .into_owned();

                let screencap_methods =
                    sys::MaaToolkitAdbDeviceGetScreencapMethods(device_ptr) as u64;
                let input_methods = sys::MaaToolkitAdbDeviceGetInputMethods(device_ptr) as u64;

                let config_str =
                    CStr::from_ptr(sys::MaaToolkitAdbDeviceGetConfig(device_ptr)).to_string_lossy();
                let config = serde_json::from_str(&config_str).unwrap_or(serde_json::Value::Null);

                devices.push(AdbDevice {
                    name,
                    adb_path: PathBuf::from(adb_path_str),
                    address,
                    screencap_methods,
                    input_methods,
                    config,
                });
            }
            Ok(devices)
        }
    }

    /// Find online devices using the default HDC search or a specified executable.
    pub fn find_harmonyos_devices(hdc_path: Option<&str>) -> MaaResult<Vec<HarmonyOSDevice>> {
        if crate::is_agent_server_context() {
            return Err(Self::unsupported("Toolkit::find_harmonyos_devices"));
        }
        let hdc = hdc_path.map(CString::new).transpose()?;
        #[cfg(feature = "dynamic")]
        if sys::loaded_library().is_none_or(|lib| {
            lib.MaaToolkitHarmonyOSDeviceListCreate.is_err()
                || lib.MaaToolkitHarmonyOSDeviceListDestroy.is_err()
                || lib.MaaToolkitHarmonyOSDeviceListSize.is_err()
                || lib.MaaToolkitHarmonyOSDeviceListAt.is_err()
                || lib.MaaToolkitHarmonyOSDeviceFind.is_err()
                || lib.MaaToolkitHarmonyOSDeviceGetName.is_err()
                || lib.MaaToolkitHarmonyOSDeviceGetHdcPath.is_err()
                || lib.MaaToolkitHarmonyOSDeviceGetHdcSerial.is_err()
                || lib.MaaToolkitHarmonyOSDeviceGetConfig.is_err()
                || lib.MaaToolkitHarmonyOSDeviceGetScreencapMethods.is_err()
                || lib.MaaToolkitHarmonyOSDeviceGetInputMethods.is_err()
                || (hdc_path.is_some() && lib.MaaToolkitHarmonyOSDeviceFindSpecified.is_err())
        }) {
            return Err(MaaError::InvalidArgument(
                "HarmonyOSDevice discovery is unavailable in this runtime".into(),
            ));
        }
        // The guard keeps the list and its borrowed entries alive while we copy the strings.
        unsafe {
            let list = sys::MaaToolkitHarmonyOSDeviceListCreate();
            if list.is_null() {
                return Err(MaaError::NullPointer);
            }
            let _guard = HarmonyOSDeviceListGuard(list);
            let ok = match hdc {
                Some(path) => sys::MaaToolkitHarmonyOSDeviceFindSpecified(path.as_ptr(), list),
                None => sys::MaaToolkitHarmonyOSDeviceFind(list),
            };
            if ok == 0 {
                return Err(MaaError::DeviceConnectionFailed);
            }
            let count = sys::MaaToolkitHarmonyOSDeviceListSize(list);
            let mut items = Vec::with_capacity(count as usize);
            for i in 0..count {
                let item = sys::MaaToolkitHarmonyOSDeviceListAt(list, i);
                if item.is_null() {
                    return Err(MaaError::NullPointer);
                }
                items.push(HarmonyOSDevice {
                    name: CStr::from_ptr(sys::MaaToolkitHarmonyOSDeviceGetName(item))
                        .to_string_lossy()
                        .into_owned(),
                    hdc_path: CStr::from_ptr(sys::MaaToolkitHarmonyOSDeviceGetHdcPath(item))
                        .to_string_lossy()
                        .into_owned(),
                    hdc_serial: CStr::from_ptr(sys::MaaToolkitHarmonyOSDeviceGetHdcSerial(item))
                        .to_string_lossy()
                        .into_owned(),
                    config: CStr::from_ptr(sys::MaaToolkitHarmonyOSDeviceGetConfig(item))
                        .to_string_lossy()
                        .into_owned(),
                    screencap_methods: sys::MaaToolkitHarmonyOSDeviceGetScreencapMethods(item),
                    input_methods: sys::MaaToolkitHarmonyOSDeviceGetInputMethods(item),
                });
            }
            Ok(items)
        }
    }

    /// Enumerate HTTP(S) tabs for Attach or Endpoint. Chrome may ask for approval.
    pub fn find_browser_pages(
        connection: &common::BrowserConnection,
    ) -> MaaResult<Vec<BrowserPage>> {
        if crate::is_agent_server_context() {
            return Err(Self::unsupported("Toolkit::find_browser_pages"));
        }
        if matches!(connection, common::BrowserConnection::Launch { .. }) {
            return Err(MaaError::InvalidArgument(
                "Launch does not enumerate pages".into(),
            ));
        }
        connection.with_raw(|raw| {
            #[cfg(feature = "dynamic")]
            if sys::loaded_library().is_none_or(|lib| {
                lib.MaaToolkitBrowserPageListCreate.is_err()
                    || lib.MaaToolkitBrowserPageListDestroy.is_err()
                    || lib.MaaToolkitBrowserPageListSize.is_err()
                    || lib.MaaToolkitBrowserPageListAt.is_err()
                    || lib.MaaToolkitBrowserPageFindAll.is_err()
                    || lib.MaaToolkitBrowserPageGetTargetId.is_err()
                    || lib.MaaToolkitBrowserPageGetTitle.is_err()
                    || lib.MaaToolkitBrowserPageGetUrl.is_err()
            }) {
                return Err(MaaError::InvalidArgument(
                    "BrowserPage discovery is unavailable in this runtime".into(),
                ));
            }
            // The guard keeps the list and its borrowed entries alive while we copy the strings.
            unsafe {
                let list = sys::MaaToolkitBrowserPageListCreate();
                if list.is_null() {
                    return Err(MaaError::NullPointer);
                }
                let _guard = BrowserPageListGuard(list);
                let ok = sys::MaaToolkitBrowserPageFindAll(raw, list);
                if ok == 0 {
                    return Err(MaaError::DeviceConnectionFailed);
                }
                let count = sys::MaaToolkitBrowserPageListSize(list);
                let mut items = Vec::with_capacity(count as usize);
                for i in 0..count {
                    let item = sys::MaaToolkitBrowserPageListAt(list, i);
                    if item.is_null() {
                        return Err(MaaError::NullPointer);
                    }
                    items.push(BrowserPage {
                        target_id: CStr::from_ptr(sys::MaaToolkitBrowserPageGetTargetId(item))
                            .to_string_lossy()
                            .into_owned(),
                        title: CStr::from_ptr(sys::MaaToolkitBrowserPageGetTitle(item))
                            .to_string_lossy()
                            .into_owned(),
                        url: CStr::from_ptr(sys::MaaToolkitBrowserPageGetUrl(item))
                            .to_string_lossy()
                            .into_owned(),
                    });
                }
                Ok(items)
            }
        })
    }

    /// Find iOS devices over USB and Wi-Fi using XDeviceBridge.
    ///
    /// Discovery does not pair devices, install DDI or start media.
    /// Failure returns [`MaaError::IosDiscoveryFailed`] with the native warnings.
    pub fn find_ios_devices() -> MaaResult<Vec<IosDevice>> {
        if crate::is_agent_server_context() {
            return Err(Self::unsupported("Toolkit::find_ios_devices"));
        }
        Self::find_ios_devices_impl(|list| unsafe { sys::MaaToolkitIOSDeviceFind(list) })
    }

    /// Find iOS devices with transport selection, options and cancellation.
    ///
    /// # Arguments
    /// * `connection_method` - Transport to scan
    /// * `options` - Serialized to JSON: `timeout_ms` (0..60000, default 3000) and `server_port`
    /// * `cancel` - Set to `true` from another thread to cancel discovery
    pub fn find_ios_devices_with_options<T: Serialize>(
        connection_method: common::IosConnectionMethod,
        options: &T,
        cancel: Option<&AtomicBool>,
    ) -> MaaResult<Vec<IosDevice>> {
        if crate::is_agent_server_context() {
            return Err(Self::unsupported("Toolkit::find_ios_devices_with_options"));
        }
        let c_options = CString::new(serde_json::to_string(options)?)?;
        let (callback, userdata): (sys::MaaToolkitIOSDeviceCancelCallback, *mut c_void) =
            match cancel {
                Some(flag) => (
                    Some(ios_discovery_cancelled),
                    flag as *const AtomicBool as *mut c_void,
                ),
                None => (None, std::ptr::null_mut()),
            };
        Self::find_ios_devices_impl(|list| unsafe {
            sys::MaaToolkitIOSDeviceFindWithOptions(
                connection_method as sys::MaaIOSConnectionMethod,
                c_options.as_ptr(),
                callback,
                userdata,
                list,
            )
        })
    }

    fn find_ios_devices_impl(
        find: impl FnOnce(*mut sys::MaaToolkitIOSDeviceList) -> sys::MaaBool,
    ) -> MaaResult<Vec<IosDevice>> {
        let list = unsafe { sys::MaaToolkitIOSDeviceListCreate() };
        if list.is_null() {
            return Err(MaaError::NullPointer);
        }

        let _guard = IosDeviceListGuard(list);

        unsafe {
            if find(list) == 0 {
                let warnings = CStr::from_ptr(sys::MaaToolkitIOSDeviceListGetWarnings(list));
                return Err(MaaError::IosDiscoveryFailed {
                    warnings: serde_json::from_str(&warnings.to_string_lossy())?,
                });
            }

            let count = sys::MaaToolkitIOSDeviceListSize(list);
            let mut devices = Vec::with_capacity(count as usize);

            for i in 0..count {
                let device_ptr = sys::MaaToolkitIOSDeviceListAt(list, i);
                if device_ptr.is_null() {
                    continue;
                }

                let connections =
                    CStr::from_ptr(sys::MaaToolkitIOSDeviceGetConnections(device_ptr));

                devices.push(IosDevice {
                    name: CStr::from_ptr(sys::MaaToolkitIOSDeviceGetName(device_ptr))
                        .to_string_lossy()
                        .into_owned(),
                    udid: CStr::from_ptr(sys::MaaToolkitIOSDeviceGetUdid(device_ptr))
                        .to_string_lossy()
                        .into_owned(),
                    state: CStr::from_ptr(sys::MaaToolkitIOSDeviceGetState(device_ptr))
                        .to_string_lossy()
                        .into_owned(),
                    connections: serde_json::from_str(&connections.to_string_lossy())?,
                    screencap_methods: sys::MaaToolkitIOSDeviceGetScreencapMethods(device_ptr),
                });
            }
            Ok(devices)
        }
    }

    /// Find desktop windows on Windows/macOS or Wayland displays on Linux.
    ///
    /// # Returns
    /// List of visible desktop windows or available Wayland displays.
    pub fn find_desktop_windows() -> MaaResult<Vec<DesktopWindow>> {
        if crate::is_agent_server_context() {
            return Err(Self::unsupported("Toolkit::find_desktop_windows"));
        }

        let list = unsafe { sys::MaaToolkitDesktopWindowListCreate() };
        if list.is_null() {
            return Err(MaaError::NullPointer);
        }

        let _guard = DesktopWindowListGuard(list);

        unsafe {
            let ret = sys::MaaToolkitDesktopWindowFindAll(list);
            common::check_bool(ret)?;

            let count = sys::MaaToolkitDesktopWindowListSize(list);
            let mut windows = Vec::with_capacity(count as usize);

            for i in 0..count {
                let win_ptr = sys::MaaToolkitDesktopWindowListAt(list, i);
                if win_ptr.is_null() {
                    continue;
                }

                let hwnd = sys::MaaToolkitDesktopWindowGetHandle(win_ptr) as usize;

                let class_name = CStr::from_ptr(sys::MaaToolkitDesktopWindowGetClassName(win_ptr))
                    .to_string_lossy()
                    .into_owned();

                let window_name =
                    CStr::from_ptr(sys::MaaToolkitDesktopWindowGetWindowName(win_ptr))
                        .to_string_lossy()
                        .into_owned();

                windows.push(DesktopWindow {
                    hwnd,
                    class_name,
                    window_name,
                });
            }
            Ok(windows)
        }
    }

    /// Check whether the current process has the specified macOS permission.
    pub fn macos_check_permission(permission: MacOSPermission) -> MaaResult<bool> {
        if crate::is_agent_server_context() {
            return Err(Self::unsupported("Toolkit::macos_check_permission"));
        }

        let ret =
            unsafe { sys::MaaToolkitMacOSCheckPermission(permission as sys::MaaMacOSPermission) };
        Ok(ret != 0)
    }

    /// Request the specified macOS permission from the system.
    ///
    /// A successful return means the request API call succeeded. It does not
    /// necessarily mean the user has already granted the permission.
    pub fn macos_request_permission(permission: MacOSPermission) -> MaaResult<bool> {
        if crate::is_agent_server_context() {
            return Err(Self::unsupported("Toolkit::macos_request_permission"));
        }

        let ret =
            unsafe { sys::MaaToolkitMacOSRequestPermission(permission as sys::MaaMacOSPermission) };
        Ok(ret != 0)
    }

    /// Open the corresponding macOS settings page for the permission.
    pub fn macos_reveal_permission_settings(permission: MacOSPermission) -> MaaResult<bool> {
        if crate::is_agent_server_context() {
            return Err(Self::unsupported(
                "Toolkit::macos_reveal_permission_settings",
            ));
        }

        let ret = unsafe {
            sys::MaaToolkitMacOSRevealPermissionSettings(permission as sys::MaaMacOSPermission)
        };
        Ok(ret != 0)
    }

    /// Find gamescope instances on the session.
    ///
    /// Each instance bundles a display number, a PipeWire capture node and an
    /// EIS socket. The `pipewire_node_id` / `eis_socket_path` can be passed to
    /// [`crate::common::LinuxControllerConfig`] to capture and control a
    /// gamescope window directly, without going through the ScreenCast portal.
    ///
    /// Returns an empty list when gamescope is not running, and on non-Linux
    /// platforms (where the underlying C API returns no instances).
    pub fn find_gamescope_instances() -> MaaResult<Vec<GamescopeInstance>> {
        if crate::is_agent_server_context() {
            return Err(Self::unsupported("Toolkit::find_gamescope_instances"));
        }

        let list = unsafe { sys::MaaToolkitGamescopeInstanceListCreate() };
        if list.is_null() {
            return Err(MaaError::NullPointer);
        }

        let _guard = GamescopeInstanceListGuard(list);

        unsafe {
            common::check_bool(sys::MaaToolkitGamescopeInstanceFindAll(list))?;

            let count = sys::MaaToolkitGamescopeInstanceListSize(list);
            let mut instances = Vec::with_capacity(count as usize);

            for i in 0..count {
                let instance_ptr = sys::MaaToolkitGamescopeInstanceListAt(list, i);
                if instance_ptr.is_null() {
                    continue;
                }

                let display_no = sys::MaaToolkitGamescopeInstanceGetDisplayNo(instance_ptr);
                let pipewire_node_id =
                    sys::MaaToolkitGamescopeInstanceGetPipeWireNodeId(instance_ptr);
                let eis_socket_path =
                    sys::MaaToolkitGamescopeInstanceGetEisSocketPath(instance_ptr);
                if eis_socket_path.is_null() {
                    return Err(MaaError::NullPointer);
                }
                let eis_socket_path = CStr::from_ptr(eis_socket_path)
                    .to_string_lossy()
                    .into_owned();

                instances.push(GamescopeInstance {
                    display_no,
                    pipewire_node_id,
                    eis_socket_path,
                });
            }
            Ok(instances)
        }
    }
}

/// May run on a native worker thread; FindWithOptions joins it before returning.
unsafe extern "C" fn ios_discovery_cancelled(userdata: *mut c_void) -> sys::MaaBool {
    unsafe { &*(userdata as *const AtomicBool) }.load(Ordering::Relaxed) as sys::MaaBool
}

struct HarmonyOSDeviceListGuard(*mut sys::MaaToolkitHarmonyOSDeviceList);
impl Drop for HarmonyOSDeviceListGuard {
    fn drop(&mut self) {
        unsafe { sys::MaaToolkitHarmonyOSDeviceListDestroy(self.0) }
    }
}

struct BrowserPageListGuard(*mut sys::MaaToolkitBrowserPageList);
impl Drop for BrowserPageListGuard {
    fn drop(&mut self) {
        unsafe { sys::MaaToolkitBrowserPageListDestroy(self.0) }
    }
}

struct IosDeviceListGuard(*mut sys::MaaToolkitIOSDeviceList);
impl Drop for IosDeviceListGuard {
    fn drop(&mut self) {
        unsafe { sys::MaaToolkitIOSDeviceListDestroy(self.0) }
    }
}

struct AdbDeviceListGuard(*mut sys::MaaToolkitAdbDeviceList);
impl Drop for AdbDeviceListGuard {
    fn drop(&mut self) {
        unsafe { sys::MaaToolkitAdbDeviceListDestroy(self.0) }
    }
}

struct DesktopWindowListGuard(*mut sys::MaaToolkitDesktopWindowList);
impl Drop for DesktopWindowListGuard {
    fn drop(&mut self) {
        unsafe { sys::MaaToolkitDesktopWindowListDestroy(self.0) }
    }
}

struct GamescopeInstanceListGuard(*mut sys::MaaToolkitGamescopeInstanceList);
impl Drop for GamescopeInstanceListGuard {
    fn drop(&mut self) {
        unsafe { sys::MaaToolkitGamescopeInstanceListDestroy(self.0) }
    }
}

/// XDG Desktop Portal ScreenCast helper (Linux only).
///
/// Opens a ScreenCast portal session to obtain a PipeWire stream, whose FD and
/// node ID can be handed to [`crate::controller::Controller::new_linux`] via
/// [`crate::common::LinuxControllerConfig`]'s `pw_socket_fd` / `pw_node_id`.
///
/// On non-Linux platforms, [`PortalHelper::new`] returns
/// [`MaaError::NullPointer`] because the underlying C API is unavailable there.
pub struct PortalHelper {
    handle: *mut sys::MaaToolkitPortalHelper,
}

impl PortalHelper {
    /// Create a new portal helper.
    pub fn new() -> MaaResult<Self> {
        let handle = unsafe { sys::MaaToolkitPortalHelperCreate() };
        if handle.is_null() {
            return Err(MaaError::NullPointer);
        }
        Ok(Self { handle })
    }

    /// Open the ScreenCast portal stream (create DBus session, select sources,
    /// and start the stream).
    ///
    /// Opening again before [`get_pipewire_fd`](Self::get_pipewire_fd) replaces the
    /// previous stream; after it, opening again fails, so use a new helper.
    pub fn open_stream(&self) -> MaaResult<()> {
        common::check_bool(unsafe { sys::MaaToolkitPortalHelperOpenStream(self.handle) })
    }

    /// Whether the portal session is persistent (i.e. can be restored later).
    pub fn get_persist(&self) -> bool {
        unsafe { sys::MaaToolkitPortalHelperGetPersist(self.handle) != 0 }
    }

    /// Set whether the portal session should persist for later restoration.
    pub fn set_persist(&self, enable: bool) {
        unsafe { sys::MaaToolkitPortalHelperSetPersist(self.handle, enable as sys::MaaBool) };
    }

    /// The PipeWire socket FD, or `-1` if the stream has not been opened yet.
    ///
    /// The first successful call transfers ownership to the caller: pass it to a consumer
    /// that takes ownership (e.g. `pw_socket_fd`) or close it. Repeated calls return the
    /// same FD; dropping the helper afterwards leaves the FD and its session alive.
    pub fn get_pipewire_fd(&self) -> i32 {
        unsafe { sys::MaaToolkitPortalHelperGetPipeWireFD(self.handle) }
    }

    /// The PipeWire node ID, or `0` if the stream has not been opened yet.
    pub fn get_pipewire_node_id(&self) -> u32 {
        unsafe { sys::MaaToolkitPortalHelperGetPipeWireNodeID(self.handle) }
    }

    /// The restore token used to restore a persistent session.
    ///
    /// Returns an empty string when no token is available.
    pub fn get_restore_token(&self) -> String {
        let ptr = unsafe { sys::MaaToolkitPortalHelperGetRestoreToken(self.handle) };
        if ptr.is_null() {
            return String::new();
        }
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned()
    }

    /// Set the restore token to restore a previous portal session.
    pub fn set_restore_token(&self, token: &str) -> MaaResult<()> {
        let c_token = CString::new(token)?;
        unsafe { sys::MaaToolkitPortalHelperSetRestoreToken(self.handle, c_token.as_ptr()) };
        Ok(())
    }
}

impl Drop for PortalHelper {
    fn drop(&mut self) {
        unsafe { sys::MaaToolkitPortalHelperDestroy(self.handle) };
    }
}
