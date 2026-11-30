//! The control center's brightness slider: a laptop's built-in screen, read
//! and set through WMI (`root\WMI`, `WmiMonitorBrightness`), as Windows'
//! own quick settings do. External monitors are not reached this way; the
//! slider then does not show.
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
        Foundation::{HWND, LPARAM, WPARAM},
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
            Variant::VARIANT,
            Wmi::{
                IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY,
                WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE, WBEM_INFINITE, WbemLocator,
            },
        },
        UI::WindowsAndMessaging::PostMessageW,
    },
    core::{BSTR, Result, w},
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
            wmi = connect().ok();
        }
        let Some(services) = &wmi else {
            level.store(UNKNOWN, Ordering::Release);
            notify(window, message);
            continue;
        };
        if let Some(target) = requests.level
            && let Err(error) = write(services, target)
        {
            muelle_shell::log::line(&format!("brillo: {error}"));
        }
        if requests.read || requests.level.is_some() {
            let reading = read(services).map_or(UNKNOWN, i16::from);
            level.store(reading, Ordering::Release);
        }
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
        locator.ConnectServer(
            &BSTR::from("ROOT\\WMI"),
            &BSTR::new(),
            &BSTR::new(),
            &BSTR::new(),
            0,
            &BSTR::new(),
            None,
        )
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
