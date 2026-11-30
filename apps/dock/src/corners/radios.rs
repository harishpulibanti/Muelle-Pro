//! The control center's switches for Wi-Fi, Bluetooth, airplane mode and the
//! mobile hotspot.
//!
//! Windows lets an app switch its radios (`Windows.Devices.Radios`) and the
//! hotspot (`NetworkOperatorTetheringManager`); it has no public switch for
//! its own airplane mode, so ours turns every radio off and back on.
//!
//! Everything here can take a moment (the radios answer asynchronously), so
//! it runs on a short-lived worker thread and posts `message` to `window`
//! when it is done; the UI thread then reads the new state with `state`.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use windows::{
    Devices::Radios::{Radio, RadioKind, RadioState},
    Networking::{
        Connectivity::NetworkInformation,
        NetworkOperators::{NetworkOperatorTetheringManager, TetheringOperationalState},
    },
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
        UI::WindowsAndMessaging::PostMessageW,
    },
};

/// What the tiles show. `None`: the computer has no such radio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    /// Every radio off, as our airplane mode leaves them.
    pub airplane: bool,
    /// `None`: the current connection cannot share itself.
    pub hotspot: Option<bool>,
}

/// A switch the user flipped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    Wifi,
    Bluetooth,
    Airplane,
    Hotspot,
}

pub struct Radios {
    window: isize,
    message: u32,
    shared: Arc<Mutex<State>>,
    busy: Arc<AtomicBool>,
}

impl Radios {
    pub fn new(window: isize, message: u32) -> Self {
        let radios = Self {
            window,
            message,
            shared: Arc::new(Mutex::new(State::default())),
            busy: Arc::new(AtomicBool::new(false)),
        };
        radios.refresh();
        radios
    }

    /// The last reading.
    pub fn state(&self) -> State {
        self.shared.lock().map(|state| *state).unwrap_or_default()
    }

    /// Reads the radios again, in the background.
    pub fn refresh(&self) {
        self.run(None);
    }

    /// Flips a switch, in the background. Ignored while another change is
    /// still under way, so a double click cannot undo itself.
    pub fn flip(&self, switch: Switch) {
        self.run(Some(switch));
    }

    fn run(&self, switch: Option<Switch>) {
        if self.busy.swap(true, Ordering::AcqRel) {
            return;
        }
        let (shared, busy) = (Arc::clone(&self.shared), Arc::clone(&self.busy));
        let (window, message) = (self.window, self.message);
        let before = self.state();
        let spawned = thread::Builder::new()
            .name("muelle-radios".into())
            .spawn(move || {
                // SAFETY: Balanced below on this thread; WinRT calls need COM.
                let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
                if let Some(switch) = switch
                    && let Err(error) = apply(switch, before)
                {
                    muelle_shell::log::line(&format!("interruptor {switch:?}: {error}"));
                }
                let reading = read();
                if let Ok(mut state) = shared.lock() {
                    *state = reading;
                }
                if com {
                    // SAFETY: Pairs with the successful CoInitializeEx above.
                    unsafe { CoUninitialize() };
                }
                busy.store(false, Ordering::Release);
                // SAFETY: Posting a payload-free message; dropped if the
                // window is already gone.
                unsafe {
                    let _ =
                        PostMessageW(Some(HWND(window as *mut _)), message, WPARAM(0), LPARAM(0));
                }
            });
        if spawned.is_err() {
            self.busy.store(false, Ordering::Release);
        }
    }
}

fn radios() -> windows::core::Result<Vec<Radio>> {
    // Desktop apps are normally allowed; the answer only matters for the
    // switches, which then fail and are logged.
    let _ = Radio::RequestAccessAsync()?.join();
    let list = Radio::GetRadiosAsync()?.join()?;
    Ok(list.into_iter().collect())
}

fn read() -> State {
    let mut state = State::default();
    if let Ok(radios) = radios() {
        let mut any_on = false;
        let mut any = false;
        for radio in &radios {
            let (Ok(kind), Ok(power)) = (radio.Kind(), radio.State()) else {
                continue;
            };
            let on = power == RadioState::On;
            if kind == RadioKind::WiFi {
                state.wifi = Some(state.wifi.unwrap_or(false) || on);
            } else if kind == RadioKind::Bluetooth {
                state.bluetooth = Some(state.bluetooth.unwrap_or(false) || on);
            }
            if power != RadioState::Disabled {
                any = true;
                any_on |= on;
            }
        }
        state.airplane = any && !any_on;
    }
    state.hotspot = tethering().ok().and_then(|manager| {
        let operational = manager.TetheringOperationalState().ok()?;
        Some(operational == TetheringOperationalState::On)
    });
    state
}

fn tethering() -> windows::core::Result<NetworkOperatorTetheringManager> {
    let profile = NetworkInformation::GetInternetConnectionProfile()?;
    NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile)
}

fn set(kind: Option<RadioKind>, on: bool) -> windows::core::Result<()> {
    let target = if on { RadioState::On } else { RadioState::Off };
    for radio in radios()? {
        if kind.is_some_and(|kind| radio.Kind().ok() != Some(kind))
            || radio.State().ok() == Some(RadioState::Disabled)
        {
            continue;
        }
        radio.SetStateAsync(target)?.join()?;
    }
    Ok(())
}

fn apply(switch: Switch, before: State) -> windows::core::Result<()> {
    match switch {
        Switch::Wifi => set(Some(RadioKind::WiFi), !before.wifi.unwrap_or(false)),
        Switch::Bluetooth => set(
            Some(RadioKind::Bluetooth),
            !before.bluetooth.unwrap_or(false),
        ),
        // Off: every radio. On again: Wi-Fi and Bluetooth, as a phone does.
        Switch::Airplane if before.airplane => {
            set(Some(RadioKind::WiFi), true)?;
            set(Some(RadioKind::Bluetooth), true)
        }
        Switch::Airplane => set(None, false),
        Switch::Hotspot => {
            let manager = tethering()?;
            if manager.TetheringOperationalState()? == TetheringOperationalState::On {
                manager.StopTetheringAsync()?.join()?;
            } else {
                manager.StartTetheringAsync()?.join()?;
            }
            Ok(())
        }
    }
}
