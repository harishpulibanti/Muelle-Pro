//! Muelle Pro: what the control center's Wi-Fi and Bluetooth drop-downs
//! list, and what they do.
//!
//! Wi-Fi goes through the WLAN API (`wlanapi.dll`): the networks in range,
//! connecting with a saved profile or with a new one made from a password,
//! and disconnecting. Since Windows 11 24H2 an app sees the networks in
//! range only while desktop apps may use the location; without it the list
//! holds the saved networks.
//!
//! Bluetooth goes through the classic Bluetooth API: the paired devices and
//! whether they are connected. Windows has no public call to connect a
//! paired device; headphones and speakers connect and disconnect by turning
//! their audio services on and off, as Windows' own settings do. Other
//! devices reconnect on their own, so their button opens Bluetooth settings.
//!
//! Everything here can take seconds, so it runs on short-lived worker
//! threads that post `message` to `window`; the UI thread then reads the
//! result with `snapshot`.

use std::{
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use windows::{
    Win32::{
        Devices::Bluetooth::{
            BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS, BLUETOOTH_SERVICE_DISABLE,
            BLUETOOTH_SERVICE_ENABLE, BluetoothFindDeviceClose, BluetoothFindFirstDevice,
            BluetoothFindNextDevice, BluetoothSetServiceState,
        },
        Foundation::{HANDLE, HWND, LPARAM, WPARAM},
        NetworkManagement::WiFi::{
            DOT11_AUTH_ALGO_80211_OPEN, DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA_PSK,
            DOT11_AUTH_ALGO_WPA3_SAE, DOT11_CIPHER_ALGO_TKIP, WLAN_AVAILABLE_NETWORK,
            WLAN_AVAILABLE_NETWORK_CONNECTED, WLAN_AVAILABLE_NETWORK_HAS_PROFILE,
            WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST,
            WlanCloseHandle, WlanConnect, WlanDeleteProfile, WlanDisconnect, WlanEnumInterfaces,
            WlanFreeMemory, WlanGetAvailableNetworkList, WlanOpenHandle, WlanScan, WlanSetProfile,
            dot11_BSS_type_infrastructure, wlan_connection_mode_profile,
        },
        UI::WindowsAndMessaging::PostMessageW,
    },
    core::{GUID, HSTRING, PCWSTR},
};

/// The most networks the drop-down lists.
const MOST_NETWORKS: usize = 7;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    pub ssid: String,
    /// The saved profile it connects with.
    pub profile: Option<String>,
    /// 0–100.
    pub signal: u32,
    pub secure: bool,
    pub connected: bool,
    /// A password network we can make a profile for (personal, not
    /// enterprise, security).
    pub joinable: bool,
    security: Security,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Security {
    Open,
    Wpa2Aes,
    Wpa2Tkip,
    WpaTkip,
    Wpa3,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Audio,
    Phone,
    Keyboard,
    Mouse,
    Computer,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub connected: bool,
    pub kind: DeviceKind,
    pub address: u64,
}

impl Device {
    /// Whether our Connect/Disconnect button can switch it.
    pub fn switchable(&self) -> bool {
        self.kind == DeviceKind::Audio
    }
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub networks: Vec<Network>,
    /// A scan is under way.
    pub scanning: bool,
    /// No Wi-Fi adapter, or the WLAN service is off.
    pub no_wifi: bool,
    /// What happened to the last connection, for a line under the list.
    pub wifi_status: Option<String>,
    pub devices: Vec<Device>,
    /// The device being connected or disconnected.
    pub busy_device: Option<u64>,
}

pub struct Nearby {
    window: isize,
    message: u32,
    shared: Arc<Mutex<Snapshot>>,
}

impl Nearby {
    pub fn new(window: isize, message: u32) -> Self {
        Self {
            window,
            message,
            shared: Arc::new(Mutex::new(Snapshot::default())),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.shared
            .lock()
            .map(|snapshot| snapshot.clone())
            .unwrap_or_default()
    }

    /// Lists the networks at once, asks the adapter to scan, and lists them
    /// again when the scan has had time to finish.
    pub fn scan_wifi(&self) {
        let (shared, notify) = self.worker();
        update(&shared, |s| s.scanning = true);
        thread::spawn(move || {
            let Ok(client) = Client::open() else {
                update(&shared, |s| {
                    s.no_wifi = true;
                    s.scanning = false;
                });
                notify();
                return;
            };
            update(&shared, |s| {
                s.no_wifi = false;
                s.networks = client.networks();
            });
            notify();
            client.scan();
            thread::sleep(Duration::from_millis(3500));
            update(&shared, |s| {
                s.networks = client.networks();
                s.scanning = false;
            });
            notify();
        });
    }

    /// Connects to `network`; `password` makes a profile for one not saved.
    pub fn connect(&self, network: Network, password: Option<String>) {
        let (shared, notify) = self.worker();
        update(&shared, |s| {
            s.wifi_status = Some(format!("Connecting to {}…", network.ssid));
        });
        notify();
        thread::spawn(move || {
            let result = Client::open().and_then(|client| {
                let made = network.profile.is_none();
                let profile = match &network.profile {
                    Some(profile) => profile.clone(),
                    None => {
                        client.save_profile(&network, password.as_deref().unwrap_or(""))?;
                        network.ssid.clone()
                    }
                };
                client.connect(&profile)?;
                // Joined once the network shows as connected.
                for _ in 0..15 {
                    thread::sleep(Duration::from_secs(1));
                    let networks = client.networks();
                    if networks
                        .iter()
                        .any(|n| n.ssid == network.ssid && n.connected)
                    {
                        update(&shared, |s| s.networks = networks);
                        return Ok(());
                    }
                }
                if made {
                    // A wrong password must not stay saved.
                    client.delete_profile(&profile);
                }
                Err(if made {
                    "Couldn't connect. Check the password.".to_owned()
                } else {
                    "Couldn't connect.".to_owned()
                })
            });
            update(&shared, |s| {
                s.wifi_status = result.err();
                if let Ok(client) = Client::open() {
                    s.networks = client.networks();
                }
            });
            notify();
        });
    }

    pub fn disconnect_wifi(&self) {
        let (shared, notify) = self.worker();
        thread::spawn(move || {
            if let Ok(client) = Client::open() {
                client.disconnect();
                thread::sleep(Duration::from_millis(800));
                update(&shared, |s| {
                    s.wifi_status = None;
                    s.networks = client.networks();
                });
            }
            notify();
        });
    }

    /// Reads the paired devices again.
    pub fn list_devices(&self) {
        let (shared, notify) = self.worker();
        thread::spawn(move || {
            let devices = paired_devices()
                .into_iter()
                .map(|(device, _)| device)
                .collect();
            update(&shared, |s| s.devices = devices);
            notify();
        });
    }

    /// Connects or disconnects a paired headset or speaker.
    pub fn switch_device(&self, address: u64, connect: bool) {
        let (shared, notify) = self.worker();
        update(&shared, |s| s.busy_device = Some(address));
        notify();
        thread::spawn(move || {
            if let Some((_, info)) = paired_devices()
                .into_iter()
                .find(|(device, _)| device.address == address)
            {
                for service in AUDIO_SERVICES {
                    // SAFETY: `info` is a device record Windows filled in.
                    unsafe {
                        if connect {
                            // Off and on again: Windows connects when a
                            // service is turned on.
                            BluetoothSetServiceState(
                                None,
                                &info,
                                &service,
                                BLUETOOTH_SERVICE_DISABLE,
                            );
                            BluetoothSetServiceState(
                                None,
                                &info,
                                &service,
                                BLUETOOTH_SERVICE_ENABLE,
                            );
                        } else {
                            BluetoothSetServiceState(
                                None,
                                &info,
                                &service,
                                BLUETOOTH_SERVICE_DISABLE,
                            );
                        }
                    }
                }
                thread::sleep(Duration::from_secs(3));
            }
            let devices = paired_devices()
                .into_iter()
                .map(|(device, _)| device)
                .collect();
            update(&shared, |s| {
                s.devices = devices;
                s.busy_device = None;
            });
            notify();
        });
    }

    fn worker(&self) -> (Arc<Mutex<Snapshot>>, impl Fn() + Send + 'static) {
        let (window, message) = (self.window, self.message);
        let notify = move || {
            // SAFETY: Posting to our own window; it may be gone, harmlessly.
            unsafe {
                let _ = PostMessageW(Some(HWND(window as *mut _)), message, WPARAM(0), LPARAM(0));
            }
        };
        (Arc::clone(&self.shared), notify)
    }
}

fn update(shared: &Mutex<Snapshot>, change: impl FnOnce(&mut Snapshot)) {
    if let Ok(mut snapshot) = shared.lock() {
        change(&mut snapshot);
    }
}

/// An open WLAN session on the first Wi-Fi adapter.
struct Client {
    handle: HANDLE,
    adapter: GUID,
}

impl Client {
    fn open() -> Result<Self, String> {
        let mut version = 0;
        let mut handle = HANDLE::default();
        // SAFETY: Out-parameters on our stack; the list is freed below.
        unsafe {
            if WlanOpenHandle(2, None, &mut version, &mut handle) != 0 {
                return Err("Wi-Fi is not available.".to_owned());
            }
            let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
            let adapter = if WlanEnumInterfaces(handle, None, &mut list) == 0 && !list.is_null() {
                let found =
                    ((*list).dwNumberOfItems > 0).then(|| (*list).InterfaceInfo[0].InterfaceGuid);
                WlanFreeMemory(list as _);
                found
            } else {
                None
            };
            match adapter {
                Some(adapter) => Ok(Self { handle, adapter }),
                None => {
                    WlanCloseHandle(handle, None);
                    Err("No Wi-Fi adapter.".to_owned())
                }
            }
        }
    }

    fn scan(&self) {
        // SAFETY: Our open session and adapter.
        unsafe {
            WlanScan(self.handle, &self.adapter, None, None, None);
        }
    }

    /// The networks in range, one per name: connected first, then saved,
    /// then by signal.
    fn networks(&self) -> Vec<Network> {
        let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
        // SAFETY: Windows allocates the list; we copy out of it and free it.
        let raw: Vec<WLAN_AVAILABLE_NETWORK> = unsafe {
            if WlanGetAvailableNetworkList(self.handle, &self.adapter, 0, None, &mut list) != 0
                || list.is_null()
            {
                return Vec::new();
            }
            let count = (*list).dwNumberOfItems as usize;
            let first = std::ptr::addr_of!((*list).Network).cast::<WLAN_AVAILABLE_NETWORK>();
            let items = std::slice::from_raw_parts(first, count).to_vec();
            WlanFreeMemory(list as _);
            items
        };
        let mut networks: Vec<Network> = Vec::new();
        for item in raw {
            let length = (item.dot11Ssid.uSSIDLength as usize).min(32);
            if length == 0 || item.dot11BssType != dot11_BSS_type_infrastructure {
                continue;
            }
            let ssid = String::from_utf8_lossy(&item.dot11Ssid.ucSSID[..length]).into_owned();
            let profile = (item.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0)
                .then(|| wide(&item.strProfileName))
                .filter(|name| !name.is_empty());
            let secure = item.bSecurityEnabled.as_bool();
            let tkip = item.dot11DefaultCipherAlgorithm == DOT11_CIPHER_ALGO_TKIP;
            let security = match item.dot11DefaultAuthAlgorithm {
                _ if !secure => Security::Open,
                DOT11_AUTH_ALGO_80211_OPEN => Security::Open,
                DOT11_AUTH_ALGO_RSNA_PSK if tkip => Security::Wpa2Tkip,
                DOT11_AUTH_ALGO_RSNA_PSK => Security::Wpa2Aes,
                DOT11_AUTH_ALGO_WPA_PSK => Security::WpaTkip,
                DOT11_AUTH_ALGO_WPA3_SAE => Security::Wpa3,
                _ => Security::Other,
            };
            let network = Network {
                ssid,
                profile,
                signal: item.wlanSignalQuality.min(100),
                secure,
                connected: item.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
                joinable: security != Security::Other,
                security,
            };
            match networks.iter_mut().find(|n| n.ssid == network.ssid) {
                Some(known) => {
                    known.signal = known.signal.max(network.signal);
                    known.connected |= network.connected;
                    if known.profile.is_none() {
                        known.profile = network.profile;
                    }
                }
                None => networks.push(network),
            }
        }
        networks.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then(b.profile.is_some().cmp(&a.profile.is_some()))
                .then(b.signal.cmp(&a.signal))
        });
        networks.truncate(MOST_NETWORKS);
        networks
    }

    fn save_profile(&self, network: &Network, password: &str) -> Result<(), String> {
        let (auth, cipher) = match network.security {
            Security::Open => ("open", "none"),
            Security::Wpa2Aes => ("WPA2PSK", "AES"),
            Security::Wpa2Tkip => ("WPA2PSK", "TKIP"),
            Security::WpaTkip => ("WPAPSK", "TKIP"),
            Security::Wpa3 => ("WPA3SAE", "AES"),
            Security::Other => return Err("This network needs Windows' Wi-Fi settings.".to_owned()),
        };
        let name = escape(&network.ssid);
        let hex: String = network.ssid.bytes().map(|b| format!("{b:02X}")).collect();
        let key = if network.security == Security::Open {
            String::new()
        } else {
            format!(
                "<sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
                escape(password)
            )
        };
        let xml = format!(
            "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{name}</name><SSIDConfig><SSID><hex>{hex}</hex><name>{name}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>auto</connectionMode><MSM><security><authEncryption><authentication>{auth}</authentication><encryption>{cipher}</encryption><useOneX>false</useOneX></authEncryption>{key}</security></MSM></WLANProfile>"
        );
        let mut reason = 0;
        // SAFETY: Our open session and adapter; the strings outlive the call.
        let result = unsafe {
            WlanSetProfile(
                self.handle,
                &self.adapter,
                0,
                &HSTRING::from(xml),
                PCWSTR::null(),
                true,
                None,
                &mut reason,
            )
        };
        if result == 0 {
            Ok(())
        } else {
            muelle_shell::log::line(&format!("wifi, perfil: {result} ({reason})"));
            Err("Couldn't save this network.".to_owned())
        }
    }

    fn delete_profile(&self, profile: &str) {
        // SAFETY: Our open session and adapter.
        unsafe {
            WlanDeleteProfile(self.handle, &self.adapter, &HSTRING::from(profile), None);
        }
    }

    fn connect(&self, profile: &str) -> Result<(), String> {
        let name = HSTRING::from(profile);
        let parameters = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(name.as_ptr()),
            pDot11Ssid: std::ptr::null_mut(),
            pDesiredBssidList: std::ptr::null_mut(),
            dot11BssType: dot11_BSS_type_infrastructure,
            dwFlags: 0,
        };
        // SAFETY: `name` outlives the call.
        let result = unsafe { WlanConnect(self.handle, &self.adapter, &parameters, None) };
        if result == 0 {
            Ok(())
        } else {
            muelle_shell::log::line(&format!("wifi, conexión: {result}"));
            Err("Couldn't connect.".to_owned())
        }
    }

    fn disconnect(&self) {
        // SAFETY: Our open session and adapter.
        unsafe {
            WlanDisconnect(self.handle, &self.adapter, None);
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: Closes the session `open` opened.
        unsafe {
            WlanCloseHandle(self.handle, None);
        }
    }
}

fn wide(text: &[u16]) -> String {
    let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// A Bluetooth service by its 16-bit number.
const fn bluetooth_service(short: u32) -> GUID {
    GUID::from_values(
        short,
        0x0000,
        0x1000,
        [0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB],
    )
}

/// Audio sink, hands-free and remote control: what a headset or speaker
/// connects with.
const AUDIO_SERVICES: [GUID; 3] = [
    bluetooth_service(0x110B),
    bluetooth_service(0x111E),
    bluetooth_service(0x110E),
];

/// The paired devices, connected first, with the records Windows needs to
/// switch them.
fn paired_devices() -> Vec<(Device, BLUETOOTH_DEVICE_INFO)> {
    let search = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnAuthenticated: true.into(),
        fReturnRemembered: true.into(),
        fReturnUnknown: false.into(),
        fReturnConnected: true.into(),
        fIssueInquiry: false.into(),
        cTimeoutMultiplier: 0,
        hRadio: HANDLE::default(),
    };
    let mut info = BLUETOOTH_DEVICE_INFO {
        dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
        ..Default::default()
    };
    let mut devices: Vec<(Device, BLUETOOTH_DEVICE_INFO)> = Vec::new();
    // SAFETY: Windows fills `info` in; the search handle is closed below.
    unsafe {
        let Ok(find) = BluetoothFindFirstDevice(&search, &mut info) else {
            return devices;
        };
        loop {
            // SAFETY: Every bit pattern of the address union is a u64.
            let address = info.Address.Anonymous.ullLong;
            if !devices.iter().any(|(device, _)| device.address == address) {
                let name = wide(&info.szName);
                devices.push((
                    Device {
                        name: if name.is_empty() {
                            "Unknown device".to_owned()
                        } else {
                            name
                        },
                        connected: info.fConnected.as_bool(),
                        kind: kind_of(info.ulClassofDevice),
                        address,
                    },
                    info,
                ));
            }
            info = BLUETOOTH_DEVICE_INFO {
                dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
                ..Default::default()
            };
            if BluetoothFindNextDevice(find, &mut info).is_err() {
                break;
            }
        }
        let _ = BluetoothFindDeviceClose(find);
    }
    devices.sort_by(|(a, _), (b, _)| b.connected.cmp(&a.connected).then(a.name.cmp(&b.name)));
    devices
}

/// What a device is, from its Bluetooth class.
fn kind_of(class: u32) -> DeviceKind {
    match (class >> 8) & 0x1F {
        0x01 => DeviceKind::Computer,
        0x02 => DeviceKind::Phone,
        0x04 => DeviceKind::Audio,
        0x05 => match (class >> 6) & 0x03 {
            1 => DeviceKind::Keyboard,
            2 | 3 => DeviceKind::Mouse,
            _ => DeviceKind::Other,
        },
        _ => DeviceKind::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_name_devices() {
        assert_eq!(kind_of(0x24_0404), DeviceKind::Audio);
        assert_eq!(kind_of(0x00_0580), DeviceKind::Mouse);
        assert_eq!(kind_of(0x00_0540), DeviceKind::Keyboard);
        assert_eq!(kind_of(0x5A_020C), DeviceKind::Phone);
    }

    #[test]
    fn profile_text_is_escaped() {
        assert_eq!(escape("a&b<c>\"d'"), "a&amp;b&lt;c&gt;&quot;d&apos;");
    }
}
