//! The control center's brightness slider. A laptop's built-in screen is
//! read and set through WMI (`root\WMI`, `WmiMonitorBrightness`), as
//! Windows' own quick settings do. Without one, external monitors are reached
//! over DDC/CI (the monitor's own brightness, set through the display
//! cable), all of them together; a monitor with DDC/CI switched off in its
//! menu does not answer, and with nothing to set the slider does not show.
//!
//! WMI calls can take a moment, so a worker thread owns them: the UI asks
//! for a reading or a new level and gets `message` posted back to `window`.
//! While a slider is dragged only the newest level waits, so the screen
//! follows the pointer without a queue of stale changes.

use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicI16, Ordering},
    },
    thread,
};

use windows::{
    Win32::{
        Devices::Display::{
            DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
            GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
        },
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
                CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
            },
            Variant::VARIANT,
            Wmi::{
                IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY,
                WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE, WBEM_INFINITE, WbemLocator,
            },
        },
        UI::WindowsAndMessaging::PostMessageW,
    },
    core::{BOOL, BSTR, Result, w},
};

/// Not read yet, or there is no built-in screen to dim.
const UNKNOWN: i16 = -1;

#[derive(Default)]
struct Requests {
    read: bool,
    level: Option<u8>,
}

pub struct Brightness {
    /// The last level read or set, 0..=100, or `UNKNOWN`.
    level: Arc<AtomicI16>,
    queue: Arc<(Mutex<Requests>, Condvar)>,
}

impl Brightness {
    pub fn new(window: isize, message: u32) -> Self {
        let level = Arc::new(AtomicI16::new(UNKNOWN));
        let queue = Arc::new((Mutex::new(Requests::default()), Condvar::new()));
        let (shared, work) = (Arc::clone(&level), Arc::clone(&queue));
        // The worker lives as long as the process; it sleeps on the queue.
        let _ = thread::Builder::new()
            .name("muelle-brightness".into())
            .spawn(move || worker(&shared, &work, window, message));
        let brightness = Self { level, queue };
        brightness.refresh();
        brightness
    }

    /// The screen's brightness, or `None` without a built-in screen.
    pub fn level(&self) -> Option<u8> {
        u8::try_from(self.level.load(Ordering::Acquire)).ok()
    }

    pub fn refresh(&self) {
        self.request(|requests| requests.read = true);
    }

    pub fn set(&self, percent: u8) {
        let percent = percent.min(100);
        self.level.store(i16::from(percent), Ordering::Release);
        self.request(|requests| requests.level = Some(percent));
    }

    fn request(&self, change: impl FnOnce(&mut Requests)) {
        let (lock, wake) = &*self.queue;
        if let Ok(mut requests) = lock.lock() {
            change(&mut requests);
            wake.notify_one();
        }
    }
}

fn worker(level: &AtomicI16, queue: &(Mutex<Requests>, Condvar), window: isize, message: u32) {
    // SAFETY: This thread stays in the multithreaded apartment for its life.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut wmi: Option<IWbemServices> = None;
    // `None` until a built-in screen has been looked for.
    let mut built_in: Option<bool> = None;
    let (lock, wake) = queue;
    loop {
        let requests = {
            let Ok(mut requests) = lock.lock() else {
                return;
            };
            while !requests.read && requests.level.is_none() {
                requests = match wake.wait(requests) {
                    Ok(requests) => requests,
                    Err(_) => return,
                };
            }
            std::mem::take(&mut *requests)
        };
        if wmi.is_none() {
            wmi = connect()
                .inspect_err(|error| muelle_shell::log::line(&format!("brillo, WMI: {error}")))
                .ok();
        }
        // Looked for again until found: WMI can be slow to answer right
        // after sign-in.
        if built_in != Some(true) {
            built_in = Some(wmi.as_ref().is_some_and(|services| {
                read(services)
                    .inspect_err(|error| {
                        muelle_shell::log::line(&format!("brillo, pantalla integrada: {error}"));
                    })
                    .is_ok()
            }));
        }
        let reading = match (&wmi, built_in) {
            (Some(services), Some(true)) => {
                if let Some(target) = requests.level
                    && let Err(error) = write(services, target)
                {
                    muelle_shell::log::line(&format!("brillo: {error}"));
                }
                read(services).ok()
            }
            _ => {
                let monitors = Monitors::open();
                if let Some(target) = requests.level {
                    monitors.set(target);
                }
                monitors.get()
            }
        };
        level.store(reading.map_or(UNKNOWN, i16::from), Ordering::Release);
        notify(window, message);
    }
}

fn notify(window: isize, message: u32) {
    // SAFETY: Posting a payload-free message; dropped if the window is gone.
    unsafe {
        let _ = PostMessageW(Some(HWND(window as *mut _)), message, WPARAM(0), LPARAM(0));
    }
}

fn connect() -> Result<IWbemServices> {
    // SAFETY: Standard WMI connection on a COM-initialized thread; the
    // strings live for each call.
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let services = locator.ConnectServer(
            &BSTR::from("ROOT\\WMI"),
            &BSTR::new(),
            &BSTR::new(),
            &BSTR::new(),
            0,
            &BSTR::new(),
            None,
        )?;
        // Without it, WMI may refuse the calls from this process.
        CoSetProxyBlanket(
            &services,
            10, // RPC_C_AUTHN_WINNT
            0,  // RPC_C_AUTHZ_NONE
            None,
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )?;
        Ok(services)
    }
}

/// The first object a WQL query returns.
fn first(services: &IWbemServices, query: &str) -> Result<Option<IWbemClassObject>> {
    let flags = WBEM_GENERIC_FLAG_TYPE(WBEM_FLAG_FORWARD_ONLY.0 | WBEM_FLAG_RETURN_IMMEDIATELY.0);
    // SAFETY: The strings and output slot live for the calls.
    unsafe {
        let objects = services.ExecQuery(&BSTR::from("WQL"), &BSTR::from(query), flags, None)?;
        let mut found = [None];
        let mut returned = 0;
        objects
            .Next(WBEM_INFINITE, &mut found, &mut returned)
            .ok()?;
        let [object] = found;
        Ok(object.filter(|_| returned > 0))
    }
}

fn read(services: &IWbemServices) -> Result<u8> {
    let object = first(
        services,
        "SELECT CurrentBrightness FROM WmiMonitorBrightness",
    )?
    .ok_or_else(|| windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL))?;
    let mut value = VARIANT::default();
    // SAFETY: `value` is a valid VARIANT the call fills in.
    unsafe { object.Get(w!("CurrentBrightness"), 0, &mut value, None, None)? };
    let percent = u32::try_from(&value)?;
    Ok(percent.min(100) as u8)
}

fn write(services: &IWbemServices, percent: u8) -> Result<()> {
    let instance = first(services, "SELECT * FROM WmiMonitorBrightnessMethods")?
        .ok_or_else(|| windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL))?;
    let mut path = VARIANT::default();
    // SAFETY: Out-parameters are valid for the calls; the strings and
    // objects live for each of them.
    unsafe {
        instance.Get(w!("__PATH"), 0, &mut path, None, None)?;
        let path = BSTR::try_from(&path)?;
        let class = first(
            services,
            "SELECT * FROM meta_class WHERE __CLASS = 'WmiMonitorBrightnessMethods'",
        )?
        .ok_or_else(|| windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL))?;
        let mut signature = None;
        class.GetMethod(
            w!("WmiSetBrightness"),
            0,
            &mut signature,
            std::ptr::null_mut(),
        )?;
        let signature = signature.ok_or_else(|| {
            windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL)
        })?;
        let arguments = signature.SpawnInstance(0)?;
        arguments.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0)?;
        arguments.Put(w!("Brightness"), 0, &VARIANT::from(percent), 0)?;
        services.ExecMethod(
            &path,
            &BSTR::from("WmiSetBrightness"),
            WBEM_GENERIC_FLAG_TYPE(0),
            None,
            &arguments,
            None,
            None,
        )
    }
}

/// The physical monitors behind every display, for DDC/CI; released on drop.
struct Monitors(Vec<PHYSICAL_MONITOR>);

impl Monitors {
    fn open() -> Self {
        unsafe extern "system" fn collect(
            monitor: HMONITOR,
            _: HDC,
            _: *mut RECT,
            data: LPARAM,
        ) -> BOOL {
            // SAFETY: `data` is the Vec passed below, alive for the call.
            let found = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
            found.push(monitor);
            BOOL::from(true)
        }
        let mut displays: Vec<HMONITOR> = Vec::new();
        // SAFETY: The callback only pushes into `displays`, alive meanwhile.
        unsafe {
            let _ = EnumDisplayMonitors(
                None,
                None,
                Some(collect),
                LPARAM(&raw mut displays as isize),
            );
        }
        let mut monitors = Vec::new();
        for display in displays {
            let mut count = 0;
            // SAFETY: A live display handle and buffers of the reported size.
            unsafe {
                if GetNumberOfPhysicalMonitorsFromHMONITOR(display, &mut count).is_err()
                    || count == 0
                {
                    continue;
                }
                let mut found = vec![PHYSICAL_MONITOR::default(); count as usize];
                if GetPhysicalMonitorsFromHMONITOR(display, &mut found).is_ok() {
                    monitors.extend(found);
                }
            }
        }
        Self(monitors)
    }

    /// The first monitor that answers, as a percentage of its range.
    fn get(&self) -> Option<u8> {
        self.0.iter().find_map(|monitor| {
            let (mut min, mut current, mut max) = (0, 0, 0);
            // SAFETY: A physical monitor handle owned by `self`.
            let ok = unsafe {
                GetMonitorBrightness(monitor.hPhysicalMonitor, &mut min, &mut current, &mut max)
            } != 0;
            (ok && max > min)
                .then(|| ((current.clamp(min, max) - min) * 100 / (max - min)).min(100) as u8)
        })
    }

    fn set(&self, percent: u8) {
        for monitor in &self.0 {
            let (mut min, mut current, mut max) = (0, 0, 0);
            // SAFETY: A physical monitor handle owned by `self`.
            unsafe {
                if GetMonitorBrightness(monitor.hPhysicalMonitor, &mut min, &mut current, &mut max)
                    != 0
                    && max > min
                {
                    let target = min + (max - min) * u32::from(percent) / 100;
                    let _ = SetMonitorBrightness(monitor.hPhysicalMonitor, target);
                }
            }
        }
    }
}

impl Drop for Monitors {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            // SAFETY: Handles from GetPhysicalMonitorsFromHMONITOR, released once.
            unsafe {
                let _ = DestroyPhysicalMonitors(&self.0);
            }
        }
    }
}
