//! Muelle Pro's bottom corners, in place of the top menu bar.
//!
//! Bottom left, a glass pill with the notifications bell, the time and the
//! date opens the calendar panel. Bottom right, a round tray button opens the
//! notification-area icons, and a status pill (focus timer, Wi-Fi, volume,
//! battery) opens the control center: brightness and volume sliders and
//! Android-style tiles for Wi-Fi, Bluetooth, airplane mode, the hotspot, a
//! screenshot and a focus timer.
//!
//! Each pill and panel is its own window with no background of its own: the
//! glass is drawn by the compositor and clipped to its rounded shape, as the
//! dock's is, so no square corner or square shadow shows around it.

#[path = "corners/brightness.rs"]
mod brightness;
#[path = "corners/calendar.rs"]
mod calendar;
#[path = "corners/draw.rs"]
mod draw;
// Muelle Pro: the Wi-Fi and Bluetooth drop-downs.
mod nearby;
#[path = "corners/radios.rs"]
mod radios;

use std::time::{Duration, Instant};

use anyhow::Result;
use chrono::{Local, Timelike};
use muelle_shell::{
    launcher,
    status::{AudioWatch, Network, NetworkWatch, Privacy, Volume},
    system,
    watch::RegistryWatch,
};
use windows::{
    UI::Composition::{ContainerVisual, Desktop::DesktopWindowTarget},
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Dwm::{
            DWMWA_BORDER_COLOR, DWMWA_USE_HOSTBACKDROPBRUSH, DWMWA_WINDOW_CORNER_PREFERENCE,
            DWMWCP_DONOTROUND, DwmSetWindowAttribute,
        },
        System::{LibraryLoader::GetModuleHandleW, WinRT::Composition::ICompositorDesktopInterop},
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey,
                ReleaseCapture, SetCapture, SetFocus, UnregisterHotKey, VK_ESCAPE, VK_LBUTTON,
                VK_RBUTTON,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, GWL_EXSTYLE, GetCursorPos,
                GetWindowLongPtrW, HTTRANSPARENT, HWND_TOPMOST, IDC_ARROW, KillTimer, LoadCursorW,
                MA_NOACTIVATE, RegisterClassW, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
                SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_APP,
                WM_CHAR, WM_HOTKEY, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
                WM_NCHITTEST, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE,
                WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
            },
        },
    },
    core::{BOOL, Interface, w},
};
use windows_numerics::Vector2;

use crate::{
    app, appearance, bluetooth,
    gfx::{Gfx, Ink},
    scene::Theme,
    tray,
};
use draw::{Canvas, rgba};
pub use radios::Switch;

pub const AUDIO_CHANGED: u32 = WM_APP + 60;
pub const NETWORK_CHANGED: u32 = WM_APP + 61;
pub const BLUETOOTH_CHANGED: u32 = WM_APP + 62;
pub const TRAY_CHANGED: u32 = WM_APP + 63;
pub const TRAY_REGISTRY_CHANGED: u32 = WM_APP + 64;
pub const RADIOS_CHANGED: u32 = WM_APP + 65;
pub const BRIGHTNESS_CHANGED: u32 = WM_APP + 66;
pub const MEDIA_CHANGED: u32 = WM_APP + 67;
pub const USAGE_CHANGED: u32 = WM_APP + 68;
pub const PRIVACY_CHANGED: u32 = WM_APP + 69;
pub const NEARBY_CHANGED: u32 = WM_APP + 70;
const HOTKEY_CONTROL: i32 = 1;
const HOTKEY_CALENDAR: i32 = 2;
const CLOCK_TIMER: usize = 1;
const OUTSIDE_TIMER: usize = 2;
const OUTSIDE_MS: u32 = 60;
/// While the pills hide automatically: how often the pointer is checked,
/// how long they stay after it leaves, and how long they take to slide.
const EDGE_TIMER: usize = 3;
const EDGE_MS: u32 = 80;
const LINGER: Duration = Duration::from_millis(600);
const SLIDE_MS: i64 = 180;

// Logical pixels, multiplied by the display scale.
const PILL_HEIGHT: f32 = 48.0;
/// Room between the screen's bottom edge and the pills.
const BOTTOM_GAP: f32 = 12.0;
const SIDE_GAP: f32 = 14.0;
const PILL_GAP: f32 = 8.0;
/// Room between a pill and the panel it opens.
const PANEL_LIFT: f32 = 10.0;
/// Clear room around a panel for its shadow.
const SHADOW_ROOM: f32 = 28.0;
const PANEL_RADIUS: f32 = 30.0;
const PADDING: f32 = 18.0;
const FOCUS_MINUTES: u64 = 25;

// Segoe Fluent Icons / Segoe MDL2 Assets.
const BELL: char = '\u{EA8F}';
const WIFI: char = '\u{E701}';
const ETHERNET: char = '\u{E839}';
const BLUETOOTH: char = '\u{E702}';
const AIRPLANE: char = '\u{E709}';
const HOTSPOT: char = '\u{E704}';
const SUN: char = '\u{E706}';
const SPEAKER: char = '\u{E767}';
const MUTED: char = '\u{E74F}';
const SNIP: char = '\u{E8C6}';
const TIMER: char = '\u{E916}';
const GEAR: char = '\u{E713}';
const POWER: char = '\u{E7E8}';
const CHEVRON_UP: char = '\u{E70E}';
const CHEVRON_DOWN: char = '\u{E70D}';
const CHEVRON_LEFT: char = '\u{E76B}';
const CHEVRON_RIGHT: char = '\u{E76C}';
const PLAY: char = '\u{E768}';
const PAUSE: char = '\u{E769}';
const NEXT: char = '\u{E893}';
const MUSIC: char = '\u{E8D6}';
const MICROPHONE: char = '\u{E720}';
const CAMERA: char = '\u{E714}';
const WIFI_1: char = '\u{E871}';
const WIFI_2: char = '\u{E872}';
const WIFI_3: char = '\u{E873}';
const SEARCH: char = '\u{E721}';
const LOCK: char = '\u{E72E}';
const REFRESH: char = '\u{E72C}';
const HEADPHONES: char = '\u{E7F6}';
const PHONE: char = '\u{E8EA}';
const KEYBOARD: char = '\u{E765}';
const MOUSE: char = '\u{E962}';
const LAPTOP: char = '\u{E7F8}';

#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Area {
    const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Control,
    Calendar,
    Tray,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slider {
    Brightness,
    Volume,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Settings,
    Power,
    Switch(Switch),
    Screenshot,
    Focus,
    Month(i32),
    Slider(Slider),
    TrayIcon(u64),
    Media(MediaButton),
    /// The arrow on the Wi-Fi or Bluetooth tile.
    Expand(Detail),
    /// A network in the Wi-Fi list, by its place in it.
    Network(usize),
    /// Connect or Disconnect under the network picked.
    Join(usize),
    CancelJoin,
    Password,
    Rescan,
    /// A device's button in the Bluetooth list.
    Device(usize),
    /// A Settings page or Windows' own flyout.
    Link(&'static str),
}

/// Muelle Pro: the list a tile's arrow opens under its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Detail {
    Wifi,
    Bluetooth,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MediaButton {
    PlayPause,
    Next,
}

/// What the user chose to show (Settings → Corners).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// The bottom-left pill and its calendar panel.
    pub calendar: bool,
    /// The tray button.
    pub tray: bool,
    /// The search button in the bottom-left pill, which opens Windows Search.
    pub search: bool,
    /// Ctrl+Alt+C and Ctrl+Alt+D.
    pub shortcuts: bool,
    /// What is playing, in the control center.
    pub music: bool,
    /// AI plans' usage limits, in the control center.
    pub usage: bool,
    /// Hidden until the pointer rests at the bottom edge under them, as
    /// the dock when it hides automatically.
    pub auto_hide: bool,
    /// Like the dock's intelligent hiding: a side hides that way only while
    /// the window in front reaches under its pills (`set_covered`).
    pub intelligent: bool,
    /// The panels' size relative to the large one.
    pub panel_size: f32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            calendar: true,
            tray: true,
            search: true,
            shortcuts: true,
            music: true,
            usage: true,
            auto_hide: true,
            intelligent: false,
            panel_size: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

/// One side's pills while they hide automatically.
#[derive(Clone, Copy, Debug, Default)]
struct Reveal {
    shown: bool,
    /// The pointer left: hide then.
    leave_at: Option<Instant>,
    /// Slid out: hide the windows then.
    gone_at: Option<Instant>,
}

/// A window with nothing of its own: what it shows is `root`.
struct Surface {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    /// Where it is on screen, in physical pixels.
    rect: RECT,
    shown: bool,
}

impl Surface {
    fn new(gfx: &Gfx) -> Result<Self> {
        // SAFETY: Class registration and window creation on the UI thread;
        // `Drop` destroys the window.
        let hwnd = unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = w!("MuelleProCorner");
            // Registering an existing class fails harmlessly.
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(corner_proc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: class,
                ..Default::default()
            });
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class,
                w!("Muelle Pro"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )?
        };
        let enable = BOOL::from(true);
        let corners = DWMWCP_DONOTROUND;
        let border = COLORREF(0xffff_fffe); // DWMWA_COLOR_NONE
        // SAFETY: Our own window and live values of the declared sizes.
        // Older Windows versions reject some attributes; that is harmless.
        unsafe {
            // Without this, the backdrop brush is black.
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                (&raw const enable).cast(),
                size_of_val(&enable) as u32,
            );
            // Our glass draws its own round corners and rim: no DWM ones.
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corners).cast(),
                size_of_val(&corners) as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                (&raw const border).cast(),
                size_of_val(&border) as u32,
            );
        }
        // SAFETY: `hwnd` is the live window created above.
        let target = unsafe {
            gfx.compositor
                .cast::<ICompositorDesktopInterop>()?
                .CreateDesktopWindowTarget(hwnd, true)
        };
        let target = match target {
            Ok(target) => target,
            Err(error) => {
                // SAFETY: Our window, not used again.
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return Err(error.into());
            }
        };
        system::set_window_transitions(hwnd.0 as isize, false);
        let root = gfx.compositor.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        Ok(Self {
            hwnd,
            _target: target,
            root,
            rect: RECT::default(),
            shown: false,
        })
    }

    fn place(&mut self, rect: RECT) -> Result<()> {
        // SAFETY: Our window; shown without taking the focus.
        unsafe {
            SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )?;
        }
        self.rect = rect;
        self.shown = true;
        Ok(())
    }

    /// Shows the window again where it last was.
    fn show(&mut self) -> Result<()> {
        if !self.shown {
            self.place(self.rect)?;
        }
        Ok(())
    }

    /// Slides the content from `from` to `to` pixels below its place.
    fn slide(&self, gfx: &Gfx, from: f32, to: f32) -> Result<()> {
        let c = &gfx.compositor;
        let slide = c.CreateVector3KeyFrameAnimation()?;
        slide.InsertKeyFrame(0.0, windows_numerics::Vector3::new(0.0, from, 0.0))?;
        slide.InsertKeyFrame(1.0, windows_numerics::Vector3::new(0.0, to, 0.0))?;
        slide.SetDuration(windows::Foundation::TimeSpan {
            Duration: SLIDE_MS * 10_000,
        })?;
        self.root
            .StartAnimation(windows::core::h!("Offset"), &slide)?;
        Ok(())
    }

    /// Back in place at once.
    fn settle(&self) -> Result<()> {
        self.root.StopAnimation(windows::core::h!("Offset"))?;
        self.root
            .SetOffset(windows_numerics::Vector3::new(0.0, 0.0, 0.0))?;
        Ok(())
    }

    fn hide(&mut self) {
        if self.shown {
            // SAFETY: Our window.
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.shown = false;
        }
    }

    fn contains_screen(&self, point: POINT) -> bool {
        self.shown
            && point.x >= self.rect.left
            && point.x < self.rect.right
            && point.y >= self.rect.top
            && point.y < self.rect.bottom
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: Our window, destroyed once.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

struct Panel {
    kind: Kind,
    surface: Surface,
    /// The glass, inside the shadow room, in window logical pixels.
    glass: Area,
    hits: Vec<(Area, Hit)>,
    sliders: Vec<(Area, Slider)>,
}

/// The colors of the panels' content for the current theme.
#[derive(Clone, Copy)]
struct Palette {
    ink: Ink,
    /// The red every clock draws its hour in, as on a OnePlus.
    hour: Ink,
    tile_on: windows::UI::Color,
    tile_on_ink: Ink,
    tile_off: windows::UI::Color,
    track: windows::UI::Color,
    fill: windows::UI::Color,
    fill_ink: Ink,
    button: windows::UI::Color,
    rule: windows::UI::Color,
}

impl Palette {
    fn new(light: bool) -> Self {
        if light {
            Self {
                ink: Ink::Dark,
                hour: Ink::RedOnLight,
                tile_on: rgba(26, 95, 214, 255),
                tile_on_ink: Ink::Light,
                tile_off: rgba(255, 255, 255, 150),
                track: rgba(255, 255, 255, 130),
                fill: rgba(26, 95, 214, 255),
                fill_ink: Ink::Light,
                button: rgba(255, 255, 255, 150),
                rule: rgba(20, 40, 90, 30),
            }
        } else {
            Self {
                ink: Ink::Light,
                hour: Ink::RedOnDark,
                tile_on: rgba(168, 199, 250, 245),
                tile_on_ink: Ink::Dark,
                tile_off: rgba(255, 255, 255, 30),
                track: rgba(255, 255, 255, 26),
                fill: rgba(255, 255, 255, 225),
                fill_ink: Ink::Dark,
                button: rgba(255, 255, 255, 30),
                rule: rgba(255, 255, 255, 40),
            }
        }
    }
}

pub struct Corners {
    scale: f32,
    screen: RECT,
    look: appearance::Look,
    left: Surface,
    tray_button: Surface,
    right: Surface,
    panel: Option<Panel>,
    /// The slider being dragged.
    dragging: Option<(Slider, Area)>,
    /// When the panel was last redrawn during a drag.
    drag_drawn: Instant,
    month_offset: i32,
    audio: Option<AudioWatch>,
    volume: Option<Volume>,
    _network: Option<NetworkWatch>,
    network: Network,
    _bluetooth: Option<bluetooth::Monitor>,
    tray: Option<tray::Watch>,
    tray_registry: Option<RegistryWatch>,
    radios: radios::Radios,
    brightness: brightness::Brightness,
    focus_until: Option<Instant>,
    /// "Chennai 27° · Light rain".
    weather: Option<String>,
    /// The minute the pills last showed, so they redraw once a minute.
    drawn_minute: Option<u32>,
    visible: bool,
    options: Options,
    /// Where the bell starts in the status pill, in its logical pixels.
    bell_from: f32,
    reveal: [Reveal; 2],
    /// With intelligent hiding: the window in front reaches under a side.
    covered: [bool; 2],
    media: Option<crate::media::Watch>,
    usage: Option<crate::usage::Monitor>,
    hotkeys: bool,
    /// Apps using the microphone or camera, shown in the status pill.
    privacy: Privacy,
    privacy_watch: Option<RegistryWatch>,
    /// The input language, when there is more than one ("EN", "HI").
    language: Option<String>,
    /// A moment for the dock's mascot (`take_cue`): the focus timer ended,
    /// or airplane mode went on or off.
    cue: Option<crate::mascot::Act>,
    nearby: nearby::Nearby,
    /// The drop-down open in the control center.
    detail: Option<Detail>,
    /// The network picked in the Wi-Fi list, by name.
    picked: Option<String>,
    /// The password being typed for it.
    password: String,
    /// The panel has the keyboard for the password.
    typing: bool,
    /// Where the left pill's search button ends, in its logical pixels.
    search_until: f32,
    /// Escape was down at the last check: one press acts once.
    escape_was_down: bool,
}

impl Corners {
    pub fn new(gfx: &Gfx, options: Options) -> Result<Self> {
        let left = Surface::new(gfx)?;
        let tray_button = Surface::new(gfx)?;
        let right = Surface::new(gfx)?;
        // The left pill's window hears every change and runs the clock.
        let owner = left.hwnd.0 as isize;
        let monitor = system::primary_monitor();
        let mut corners = Self {
            scale: monitor.map_or(1.0, |monitor| monitor.scale),
            screen: monitor.map(|monitor| monitor.screen).unwrap_or_default(),
            look: appearance::current(),
            left,
            tray_button,
            right,
            panel: None,
            dragging: None,
            drag_drawn: Instant::now(),
            month_offset: 0,
            audio: AudioWatch::new(owner, AUDIO_CHANGED),
            volume: None,
            _network: NetworkWatch::new(owner, NETWORK_CHANGED),
            network: muelle_shell::status::network(),
            _bluetooth: bluetooth::Monitor::new(owner, BLUETOOTH_CHANGED).ok(),
            tray: tray::Watch::new(owner, TRAY_CHANGED),
            tray_registry: RegistryWatch::new(
                tray::registry_path(),
                true,
                owner,
                TRAY_REGISTRY_CHANGED,
            ),
            radios: radios::Radios::new(owner, RADIOS_CHANGED),
            brightness: brightness::Brightness::new(owner, BRIGHTNESS_CHANGED),
            focus_until: None,
            weather: None,
            drawn_minute: None,
            visible: true,
            options: Options {
                calendar: false,
                tray: false,
                search: false,
                shortcuts: false,
                music: false,
                usage: false,
                auto_hide: false,
                intelligent: false,
                panel_size: 1.0,
            },
            covered: [false; 2],
            bell_from: f32::MAX,
            reveal: [Reveal::default(); 2],
            media: None,
            usage: None,
            nearby: nearby::Nearby::new(owner, NEARBY_CHANGED),
            detail: None,
            picked: None,
            password: String::new(),
            typing: false,
            escape_was_down: false,
            search_until: 0.0,
            hotkeys: false,
            privacy: muelle_shell::status::privacy(),
            privacy_watch: muelle_shell::status::watch_privacy(owner, PRIVACY_CHANGED),
            language: system::input_language(),
            cue: None,
        };
        corners.volume = corners.audio.as_mut().and_then(AudioWatch::volume);
        // SAFETY: Our window; the timer is killed with it.
        unsafe {
            SetTimer(Some(corners.left.hwnd), CLOCK_TIMER, 1_000, None);
        }
        corners.set_options(gfx, options)?;
        // The hidden taskbar's tooltips ("Start") stay off from the start.
        muelle_shell::taskbar::dismiss_hidden_tooltips();
        Ok(corners)
    }

    /// Applies the user's choices (Settings → Corners).
    pub fn set_options(&mut self, gfx: &Gfx, options: Options) -> Result<()> {
        let before = self.options;
        self.options = options;
        let owner = self.left.hwnd;
        if options.music && self.media.is_none() {
            self.media = crate::media::Watch::start(owner, MEDIA_CHANGED);
        } else if !options.music {
            self.media = None;
        }
        if options.usage && self.usage.is_none() {
            self.usage = Some(crate::usage::Monitor::new(owner.0 as isize, USAGE_CHANGED));
        } else if !options.usage {
            self.usage = None;
        }
        if options.shortcuts != self.hotkeys {
            self.hotkeys = options.shortcuts;
            // SAFETY: Hot keys of our own window. Another program may hold
            // a combination already; that one then does nothing.
            unsafe {
                if options.shortcuts {
                    let flags = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
                    let _ = RegisterHotKey(Some(owner), HOTKEY_CONTROL, flags, u32::from(b'C'));
                    let _ = RegisterHotKey(Some(owner), HOTKEY_CALENDAR, flags, u32::from(b'D'));
                } else {
                    let _ = UnregisterHotKey(Some(owner), HOTKEY_CONTROL);
                    let _ = UnregisterHotKey(Some(owner), HOTKEY_CALENDAR);
                }
            }
        }
        if before != options {
            self.close_panel();
        }
        if options.tray {
            tray::promote_all();
        }
        // SAFETY: The left pill's window owns this timer.
        unsafe {
            if options.auto_hide || options.intelligent {
                SetTimer(Some(owner), EDGE_TIMER, EDGE_MS, None);
            } else {
                let _ = KillTimer(Some(owner), EDGE_TIMER);
            }
        }
        if !options.intelligent {
            self.covered = [false; 2];
        }
        if !options.auto_hide && !options.intelligent {
            self.reveal = [Reveal::default(); 2];
        }
        self.draw_pills(gfx)
    }

    fn px(&self, value: f32) -> i32 {
        (value * self.scale).round() as i32
    }

    /// The panels' scale: the display's, times the chosen panel size.
    fn panel_scale(&self) -> f32 {
        self.scale * self.options.panel_size
    }

    fn panel_px(&self, value: f32) -> i32 {
        (value * self.panel_scale()).round() as i32
    }

    fn palette(&self) -> Palette {
        Palette::new(self.look.light)
    }

    fn theme(&self) -> Theme {
        Theme::for_popup_look(self.look)
    }

    /// Hidden while a full-screen app covers the display.
    pub fn set_visible(&mut self, gfx: &Gfx, visible: bool) -> Result<()> {
        if visible == self.visible {
            return Ok(());
        }
        self.visible = visible;
        if visible {
            self.draw_pills(gfx)
        } else {
            self.close_panel();
            self.reveal = [Reveal::default(); 2];
            self.left.hide();
            self.tray_button.hide();
            self.right.hide();
            Ok(())
        }
    }

    /// The displays or the theme changed.
    pub fn relayout(&mut self, gfx: &Gfx) -> Result<()> {
        if let Some(monitor) = system::primary_monitor() {
            self.scale = monitor.scale;
            self.screen = monitor.screen;
        }
        self.look = appearance::current();
        self.close_panel();
        self.draw_pills(gfx)
    }

    pub fn set_weather(&mut self, gfx: &Gfx, weather: Option<String>) -> Result<()> {
        if weather == self.weather {
            return Ok(());
        }
        self.weather = weather;
        if self
            .panel
            .as_ref()
            .is_some_and(|panel| panel.kind == Kind::Calendar)
        {
            self.open(gfx, Kind::Calendar)?;
        }
        Ok(())
    }

    /// Whether the calendar panel can show the weather.
    pub fn shows_weather(&self) -> bool {
        self.options.calendar
    }

    /// A moment for the dock's mascot, once.
    pub fn take_cue(&mut self) -> Option<crate::mascot::Act> {
        self.cue.take()
    }

    /* ------------------------------------------------------------ pills */

    fn draw_pills(&mut self, gfx: &Gfx) -> Result<()> {
        if !self.visible {
            return Ok(());
        }
        let now = Local::now();
        self.drawn_minute = Some(now.hour() * 60 + now.minute());
        let theme = self.theme();
        let palette = self.palette();
        let (scale, height) = (self.scale, PILL_HEIGHT);
        let bottom = self.screen.bottom - self.px(BOTTOM_GAP);
        let top = bottom - self.px(height);

        // Left: a clock with its hour in red, the day and date beside it,
        // and the input language at the far end. Drawn once the right
        // pill's width is known: both pills are as wide as the wider one.
        let open = self.panel.as_ref().map(|panel| panel.kind);
        let hour_ink = palette.hour;
        let hour_label =
            gfx.text_brush_sized(&now.format("%-I").to_string(), scale, 26.0, true, hour_ink)?;
        let minutes_label = gfx.text_brush_sized(
            &now.format(":%M").to_string(),
            scale,
            26.0,
            true,
            palette.ink,
        )?;
        let day_label = gfx.text_brush_sized(
            &now.format("%a").to_string(),
            scale,
            13.0,
            true,
            palette.ink,
        )?;
        let date_label = gfx.text_brush_sized(
            &now.format("%-d %b · %p").to_string(),
            scale,
            12.0,
            false,
            palette.ink,
        )?;
        let language_label = match &self.language {
            Some(code) => Some(gfx.text_brush_sized(code, scale, 12.0, true, palette.ink)?),
            None => None,
        };
        let clock_w = (hour_label.width + minutes_label.width) / scale;
        let dates_w = day_label.width.max(date_label.width) / scale;
        let language_w = language_label
            .as_ref()
            .map_or(0.0, |label| 14.0 + label.width / scale + 18.0);
        // Muelle Pro: a search button first, when it is on.
        let start = if self.options.search { 52.0 } else { 20.0 };
        self.search_until = if self.options.search { 46.0 } else { 0.0 };
        let left_natural = start + clock_w + 14.0 + dates_w + language_w + 18.0;

        // Right: focus timer, Wi-Fi, volume, battery.
        let battery = system::battery();
        let focus = self.focus_left();
        let mut items: Vec<f32> = Vec::new();
        let focus_text = focus.map(|left| format!("{:02}:{:02}", left / 60, left % 60));
        let focus_label = match &focus_text {
            Some(text) => Some(gfx.text_brush_sized(text, scale, 13.0, true, Ink::Light)?),
            None => None,
        };
        if let Some(label) = &focus_label {
            items.push(label.width / scale + 30.0);
        }
        let privacy_glyphs: Vec<char> = [
            (self.privacy.microphone, MICROPHONE),
            (self.privacy.camera, CAMERA),
        ]
        .into_iter()
        .filter_map(|(on, glyph)| on.then_some(glyph))
        .collect();
        if !privacy_glyphs.is_empty() {
            items.push(privacy_glyphs.len() as f32 * 22.0 + 6.0);
        }
        items.push(22.0); // network
        items.push(22.0); // volume
        let battery_text = battery.map(|battery| format!("{}%", battery.percent));
        let battery_label = match &battery_text {
            Some(text) => Some(gfx.text_brush_sized(text, scale, 13.0, false, palette.ink)?),
            None => None,
        };
        if let Some(label) = &battery_label {
            items.push(26.0 + 5.0 + label.width / scale);
        }
        let gap = 12.0;
        // The bell, after a divider: Windows' notifications open above it.
        let bell = 1.0 + gap + 22.0;
        let natural =
            18.0 * 2.0 + items.iter().sum::<f32>() + gap * (items.len() as f32 - 1.0) + gap + bell;
        let width = natural.max(left_natural);
        self.bell_from = width - 18.0 - bell + 1.0;
        let right_rect = RECT {
            left: self.screen.right - self.px(SIDE_GAP + width),
            top,
            right: self.screen.right - self.px(SIDE_GAP),
            bottom,
        };
        {
            let canvas = Canvas::new(gfx, &self.right.root, scale)?;
            pill_glass(&canvas, &theme, width, height, open == Some(Kind::Control))?;
            // The content keeps to the right, by the bell.
            let mut x = width - natural + 18.0;
            if let Some(label) = &focus_label {
                let chip = label.width / scale + 30.0;
                canvas.rect(x, 11.0, chip, 26.0, 13.0, rgba(224, 105, 63, 255))?;
                canvas.glyph(TIMER, x + 12.0, height / 2.0, 0.75, Ink::Light, 1.0)?;
                canvas.label(
                    label,
                    x + 22.0,
                    height / 2.0 - label.height / scale / 2.0,
                    1.0,
                )?;
                x += chip + gap;
            }
            if !privacy_glyphs.is_empty() {
                let chip = privacy_glyphs.len() as f32 * 22.0 + 6.0;
                canvas.rect(x, 12.0, chip, 24.0, 12.0, rgba(224, 105, 63, 255))?;
                for (index, glyph) in privacy_glyphs.iter().enumerate() {
                    let cx = x + 3.0 + 11.0 + index as f32 * 22.0;
                    canvas.glyph(*glyph, cx, height / 2.0, 0.75, Ink::Light, 1.0)?;
                }
                x += chip + gap;
            }
            match self.network {
                Network::Wifi { bars, has_internet } => {
                    let label = gfx.wifi_brush(bars, has_internet, scale, palette.ink)?;
                    canvas.label(&label, x, height / 2.0 - label.height / scale / 2.0, 1.0)?;
                }
                Network::Ethernet => {
                    canvas.glyph(ETHERNET, x + 11.0, height / 2.0, 1.0, palette.ink, 1.0)?;
                }
                Network::Offline => {
                    canvas.glyph(WIFI, x + 11.0, height / 2.0, 1.0, palette.ink, 0.35)?;
                }
            }
            x += 22.0 + gap;
            let muted = self.volume.is_none_or(|volume| volume.muted);
            let speaker = if muted { MUTED } else { SPEAKER };
            canvas.glyph(speaker, x + 11.0, height / 2.0, 1.0, palette.ink, 1.0)?;
            x += 22.0 + gap;
            if let (Some(battery), Some(label)) = (battery, &battery_label) {
                let icon = gfx.battery_brush(
                    battery.percent,
                    battery.charging,
                    battery.saver,
                    scale,
                    palette.ink,
                )?;
                canvas.label(&icon, x, height / 2.0 - icon.height / scale / 2.0, 1.0)?;
                canvas.label(
                    label,
                    x + 31.0,
                    height / 2.0 - label.height / scale / 2.0,
                    1.0,
                )?;
            }
            let divider = self.bell_from;
            canvas.rect(divider, 13.0, 1.0, height - 26.0, 0.5, palette.rule)?;
            canvas.glyph(
                BELL,
                divider + 1.0 + gap + 11.0,
                height / 2.0,
                1.0,
                palette.ink,
                1.0,
            )?;
        }
        self.right.rect = right_rect;

        let rect = RECT {
            left: self.screen.left + self.px(SIDE_GAP),
            top,
            right: self.screen.left + self.px(SIDE_GAP + width),
            bottom,
        };
        if self.options.calendar {
            let canvas = Canvas::new(gfx, &self.left.root, scale)?;
            pill_glass(&canvas, &theme, width, height, open == Some(Kind::Calendar))?;
            if self.options.search {
                canvas.rect(8.0, height / 2.0 - 18.0, 36.0, 36.0, 18.0, palette.button)?;
                canvas.glyph(SEARCH, 26.0, height / 2.0, 0.85, palette.ink, 1.0)?;
            }
            let clock_y = height / 2.0 - hour_label.height / scale / 2.0;
            canvas.label(&hour_label, start, clock_y, 1.0)?;
            canvas.label(
                &minutes_label,
                start + hour_label.width / scale,
                clock_y,
                1.0,
            )?;
            let dates_x = start + clock_w + 14.0;
            canvas.label(&day_label, dates_x, 7.0, 1.0)?;
            canvas.label(&date_label, dates_x, 25.0, 0.75)?;
            if let Some(label) = &language_label {
                let chip = label.width / scale + 18.0;
                let chip_x = width - 18.0 - chip;
                canvas.rect(chip_x, 11.0, chip, 26.0, 13.0, palette.button)?;
                canvas.label(
                    label,
                    chip_x + 9.0,
                    height / 2.0 - label.height / scale / 2.0,
                    1.0,
                )?;
            }
        }
        // Also where the calendar opens from when the pill is off.
        self.left.rect = rect;

        // The tray button, left of the status pill.
        let side = self.px(height);
        let tray_rect = RECT {
            left: right_rect.left - self.px(PILL_GAP) - side,
            top,
            right: right_rect.left - self.px(PILL_GAP),
            bottom,
        };
        if self.options.tray {
            let canvas = Canvas::new(gfx, &self.tray_button.root, scale)?;
            pill_glass(&canvas, &theme, height, height, open == Some(Kind::Tray))?;
            let chevron = if open == Some(Kind::Tray) {
                CHEVRON_DOWN
            } else {
                CHEVRON_UP
            };
            canvas.glyph(chevron, height / 2.0, height / 2.0, 0.9, palette.ink, 1.0)?;
        }
        self.tray_button.rect = tray_rect;
        self.apply_pills()
    }

    /// Whether a side hides now: always with automatic hiding, and with
    /// intelligent hiding while the window in front reaches under it.
    fn hides(&self, side: Side) -> bool {
        self.options.auto_hide || (self.options.intelligent && self.covered[side as usize])
    }

    /// Intelligent hiding: where the window in front is (`None`: not an app
    /// window, or none). A side it reaches under slides away a moment later,
    /// unless the pointer is on it; a side it leaves comes back.
    pub fn set_covered(&mut self, front: Option<RECT>) -> Result<()> {
        let front = front.filter(|_| self.options.intelligent);
        let reaches = |rect: RECT| {
            front.is_some_and(|front| {
                rect.left < rect.right
                    && front.left < rect.right
                    && rect.left < front.right
                    && front.top < rect.bottom
                    && rect.top < front.bottom
            })
        };
        let covered = [
            reaches(self.left.rect),
            reaches(self.right.rect) || (self.options.tray && reaches(self.tray_button.rect)),
        ];
        let mut changed = false;
        for side in [Side::Left, Side::Right] {
            let index = side as usize;
            if covered[index] == self.covered[index] {
                continue;
            }
            changed = true;
            self.covered[index] = covered[index];
            self.reveal[index] = if covered[index] && !self.options.auto_hide {
                // Shown until the edge timer slides it away.
                Reveal {
                    shown: true,
                    ..Reveal::default()
                }
            } else {
                Reveal::default()
            };
        }
        if changed {
            self.apply_pills()?;
        }
        Ok(())
    }

    /// Whether a side's pills show now.
    fn side_shown(&self, side: Side) -> bool {
        let open = self.panel.as_ref().map(|panel| panel.kind);
        let panel_here = match side {
            Side::Left => open == Some(Kind::Calendar),
            Side::Right => matches!(open, Some(Kind::Control | Kind::Tray)),
        };
        self.visible && (!self.hides(side) || self.reveal[side as usize].shown || panel_here)
    }

    /// Shows or hides each pill's window to match the choices and hiding.
    fn apply_pills(&mut self) -> Result<()> {
        let left = self.options.calendar && self.side_shown(Side::Left);
        let right = self.side_shown(Side::Right);
        let hides = [self.hides(Side::Left), self.hides(Side::Right)];
        let sliding = [
            self.reveal[0].gone_at.is_some(),
            self.reveal[1].gone_at.is_some(),
        ];
        for (surface, shown, side) in [
            (&mut self.left, left, 0),
            (&mut self.right, right, 1),
            (&mut self.tray_button, right && self.options.tray, 1),
        ] {
            if shown {
                if !hides[side] {
                    surface.settle()?;
                }
                surface.place(surface.rect)?;
            } else if !sliding[side] {
                surface.hide();
            }
        }
        Ok(())
    }

    fn side_surfaces(&mut self, side: Side) -> Vec<&mut Surface> {
        match side {
            Side::Left if self.options.calendar => vec![&mut self.left],
            Side::Left => Vec::new(),
            Side::Right if self.options.tray => vec![&mut self.right, &mut self.tray_button],
            Side::Right => vec![&mut self.right],
        }
    }

    /// The pointer reached a side: its pills slide up.
    fn reveal_side(&mut self, gfx: &Gfx, side: Side) -> Result<()> {
        let state = &mut self.reveal[side as usize];
        state.leave_at = None;
        if state.shown {
            return Ok(());
        }
        state.shown = true;
        state.gone_at = None;
        let drop = (self.px(PILL_HEIGHT + BOTTOM_GAP)) as f32;
        for surface in self.side_surfaces(side) {
            surface.show()?;
            surface.slide(gfx, drop, 0.0)?;
        }
        Ok(())
    }

    /// The pointer left a side a while ago: its pills slide down.
    fn conceal_side(&mut self, gfx: &Gfx, side: Side) -> Result<()> {
        let state = &mut self.reveal[side as usize];
        state.shown = false;
        state.leave_at = None;
        state.gone_at = Some(Instant::now() + Duration::from_millis(SLIDE_MS as u64 + 40));
        let drop = (self.px(PILL_HEIGHT + BOTTOM_GAP)) as f32;
        for surface in self.side_surfaces(side) {
            surface.slide(gfx, 0.0, drop)?;
        }
        Ok(())
    }

    /// While the pills hide automatically: shows a side when the pointer
    /// rests at the bottom edge under it, and hides it a moment after the
    /// pointer leaves it (unless its panel is open).
    fn poll_edges(&mut self, gfx: &Gfx) -> Result<()> {
        if !(self.options.auto_hide || self.options.intelligent) || !self.visible {
            return Ok(());
        }
        let mut cursor = POINT::default();
        // SAFETY: Reads the cursor position into a local.
        unsafe {
            let _ = GetCursorPos(&mut cursor);
        }
        let now = Instant::now();
        let reach = self.px(24.0);
        let at_edge = cursor.y >= self.screen.bottom - self.px(3.0)
            && cursor.y <= self.screen.bottom
            && cursor.x >= self.screen.left
            && cursor.x < self.screen.right;
        for side in [Side::Left, Side::Right] {
            let (start, end) = match side {
                Side::Left => (self.screen.left, self.left.rect.right + reach),
                Side::Right => {
                    let first = if self.options.tray {
                        self.tray_button.rect.left
                    } else {
                        self.right.rect.left
                    };
                    (first - reach, self.screen.right)
                }
            };
            if (side == Side::Left && !self.options.calendar) || !self.hides(side) {
                continue;
            }
            let in_span = cursor.x >= start && cursor.x < end;
            let over = in_span && cursor.y >= self.left.rect.top - reach;
            let open = self.panel.as_ref().map(|panel| panel.kind);
            let panel_here = match side {
                Side::Left => open == Some(Kind::Calendar),
                Side::Right => matches!(open, Some(Kind::Control | Kind::Tray)),
            };
            let state = self.reveal[side as usize];
            if !state.shown {
                if at_edge && in_span {
                    self.reveal_side(gfx, side)?;
                }
            } else if over || panel_here {
                self.reveal[side as usize].leave_at = None;
            } else {
                let leave = *self.reveal[side as usize]
                    .leave_at
                    .get_or_insert(now + LINGER);
                if now >= leave {
                    self.conceal_side(gfx, side)?;
                }
            }
            if let Some(gone) = self.reveal[side as usize].gone_at
                && now >= gone
            {
                self.reveal[side as usize].gone_at = None;
                for surface in self.side_surfaces(side) {
                    surface.hide();
                }
            }
        }
        Ok(())
    }

    fn focus_left(&self) -> Option<u64> {
        let until = self.focus_until?;
        let left = until.checked_duration_since(Instant::now())?;
        Some(left.as_secs() + u64::from(left.subsec_nanos() > 0))
    }

    /* ----------------------------------------------------------- panels */

    fn close_panel(&mut self) {
        self.detail = None;
        self.picked = None;
        self.password.clear();
        self.typing = false;
        if let Some(panel) = self.panel.take() {
            // SAFETY: The left pill's window owns this timer.
            unsafe {
                let _ = KillTimer(Some(self.left.hwnd), OUTSIDE_TIMER);
            }
            if self.dragging.take().is_some() {
                // SAFETY: Releases our own capture.
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
            drop(panel);
        }
    }

    fn toggle(&mut self, gfx: &Gfx, kind: Kind) -> Result<()> {
        if self.panel.as_ref().is_some_and(|panel| panel.kind == kind) {
            self.close_panel();
        } else {
            if kind == Kind::Calendar {
                self.month_offset = 0;
            }
            let side = if kind == Kind::Calendar {
                Side::Left
            } else {
                Side::Right
            };
            if self.hides(side) {
                self.reveal_side(gfx, side)?;
            }
            if kind == Kind::Control {
                self.radios.refresh();
                self.brightness.refresh();
                if let Some(usage) = &mut self.usage {
                    usage.refresh(false);
                }
            }
            self.open(gfx, kind)?;
        }
        self.draw_pills(gfx)
    }

    /// Opens, or redraws in place, the panel of `kind`.
    fn open(&mut self, gfx: &Gfx, kind: Kind) -> Result<()> {
        let mut panel = match self.panel.take() {
            Some(panel) if panel.kind == kind => panel,
            other => {
                drop(other);
                Panel {
                    kind,
                    surface: Surface::new(gfx)?,
                    glass: Area::new(0.0, 0.0, 0.0, 0.0),
                    hits: Vec::new(),
                    sliders: Vec::new(),
                }
            }
        };
        panel.hits.clear();
        panel.sliders.clear();
        let width = match kind {
            Kind::Control => 360.0,
            Kind::Calendar => 360.0,
            Kind::Tray => tray_width(self.tray_icons().len()),
        };
        // Drawn at the origin of the glass first, then offset by the room
        // left for the shadow.
        let content = gfx.compositor.CreateContainerVisual()?;
        let height = {
            let canvas = Canvas::new(gfx, &content, self.panel_scale())?;
            match kind {
                Kind::Control => self.draw_control(&canvas, &mut panel, width)?,
                Kind::Calendar => self.draw_calendar(&canvas, &mut panel, width)?,
                Kind::Tray => self.draw_tray(gfx, &canvas, &mut panel)?,
            }
        };
        let room = SHADOW_ROOM;
        let outer = (width + room * 2.0, height + room * 2.0);
        {
            let canvas = Canvas::new(gfx, &panel.surface.root, self.panel_scale())?;
            canvas.shadow(room, room, width, height, PANEL_RADIUS)?;
            let glass = self.theme().panel(
                gfx,
                Vector2::new(canvas.px(width), canvas.px(height)),
                canvas.px(PANEL_RADIUS),
                canvas.scale,
            )?;
            glass.SetOffset(windows_numerics::Vector3::new(
                canvas.px(room),
                canvas.px(room),
                0.0,
            ))?;
            canvas.add_container(&glass)?;
            content.SetOffset(windows_numerics::Vector3::new(
                canvas.px(room),
                canvas.px(room),
                0.0,
            ))?;
            canvas.add_container(&content)?;
        }
        for (area, _) in &mut panel.hits {
            area.x += room;
            area.y += room;
        }
        for (area, _) in &mut panel.sliders {
            area.x += room;
            area.y += room;
        }
        panel.glass = Area::new(room, room, width, height);

        let anchor = match kind {
            Kind::Control => self.right.rect,
            Kind::Calendar => self.left.rect,
            Kind::Tray => self.tray_button.rect,
        };
        let (outer_w, outer_h) = (self.panel_px(outer.0), self.panel_px(outer.1));
        let room_px = self.panel_px(room);
        let bottom = anchor.top - self.px(PANEL_LIFT) + room_px;
        let left = match kind {
            Kind::Calendar => anchor.left - room_px,
            Kind::Control => anchor.right + room_px - outer_w,
            // Centered over the tray button, kept on screen.
            Kind::Tray => ((anchor.left + anchor.right) / 2 - outer_w / 2)
                .min(self.screen.right - outer_w + room_px - self.px(SIDE_GAP)),
        };
        panel.surface.place(RECT {
            left,
            top: bottom - outer_h,
            right: left + outer_w,
            bottom,
        })?;
        if self.panel.is_none() {
            // SAFETY: The left pill's window owns this timer.
            unsafe {
                SetTimer(Some(self.left.hwnd), OUTSIDE_TIMER, OUTSIDE_MS, None);
            }
        }
        self.panel = Some(panel);
        Ok(())
    }

    /// Muelle Pro: the Wi-Fi networks or Bluetooth devices, in a card under
    /// the tiles' first row. Returns where the card ends.
    fn draw_detail(
        &self,
        canvas: &Canvas<'_>,
        panel: &mut Panel,
        detail: Detail,
        width: f32,
        top: f32,
    ) -> Result<f32> {
        let palette = self.palette();
        let ink = palette.ink;
        let x = PADDING;
        let w = width - PADDING * 2.0;
        let nearby = self.nearby.snapshot();
        let radios = self.radios.state();
        // Drawn into a list first: the card behind it needs its height.
        let card = gfx_card(canvas)?;
        let list = Canvas::new(canvas.gfx, &card, canvas.scale)?;
        let mut y = 0.0;
        let title = match detail {
            Detail::Wifi => "WI-FI NETWORKS",
            Detail::Bluetooth => "BLUETOOTH DEVICES",
        };
        list.text(title, 16.0, 14.0, 11.5, true, ink, 0.7)?;
        let mut hits: Vec<(Area, Hit)> = Vec::new();
        match detail {
            Detail::Wifi => {
                if nearby.scanning {
                    list.text_right("Scanning…", w - 16.0, 14.0, 12.0, false, ink, 0.7)?;
                } else {
                    list.glyph(REFRESH, w - 26.0, 21.0, 0.75, ink, 0.8)?;
                    hits.push((Area::new(w - 46.0, 2.0, 40.0, 38.0), Hit::Rescan));
                }
                y += 42.0;
                let empty = if radios.wifi == Some(false) {
                    Some("Wi-Fi is off.")
                } else if nearby.no_wifi {
                    Some("No Wi-Fi adapter found.")
                } else if nearby.networks.is_empty() && !nearby.scanning {
                    Some("No networks found. Location access for apps may be off.")
                } else {
                    None
                };
                if let Some(empty) = empty {
                    list.text(empty, 16.0, y + 2.0, 12.5, false, ink, 0.8)?;
                    if radios.wifi != Some(false) && !nearby.no_wifi {
                        hits.push((
                            Area::new(0.0, y - 4.0, w, 28.0),
                            Hit::Link("ms-settings:privacy-location"),
                        ));
                    }
                    y += 28.0;
                }
                for (index, network) in nearby.networks.iter().take(5).enumerate() {
                    let picked = self.picked.as_deref() == Some(network.ssid.as_str());
                    let expanded_h = if picked {
                        if needs_password(network) { 96.0 } else { 46.0 }
                    } else {
                        0.0
                    };
                    if picked || network.connected {
                        list.rect(6.0, y, w - 12.0, 48.0 + expanded_h, 16.0, palette.tile_off)?;
                    }
                    let bars = match network.signal {
                        0..=33 => WIFI_1,
                        34..=55 => WIFI_2,
                        56..=77 => WIFI_3,
                        _ => WIFI,
                    };
                    list.glyph(bars, 30.0, y + 24.0, 0.9, ink, 1.0)?;
                    list.text(
                        &shorten(&network.ssid, 24),
                        52.0,
                        y + 7.0,
                        14.0,
                        network.connected,
                        ink,
                        1.0,
                    )?;
                    let state = if network.connected {
                        if network.secure {
                            "Connected, secured"
                        } else {
                            "Connected"
                        }
                    } else if network.profile.is_some() {
                        "Saved"
                    } else if network.secure {
                        "Secured"
                    } else {
                        "Open"
                    };
                    list.text(state, 52.0, y + 26.0, 12.0, false, ink, 0.7)?;
                    if network.secure {
                        list.glyph(LOCK, w - 28.0, y + 24.0, 0.6, ink, 0.7)?;
                    }
                    hits.push((Area::new(6.0, y, w - 12.0, 48.0), Hit::Network(index)));
                    y += 48.0;
                    if picked {
                        if needs_password(network) {
                            let field = Area::new(52.0, y, w - 68.0, 36.0);
                            list.rect(field.x, field.y, field.w, field.h, 12.0, palette.track)?;
                            let shown = if self.password.is_empty() {
                                ("Network password".to_owned(), 0.5)
                            } else {
                                ("•".repeat(self.password.chars().count().min(28)), 1.0)
                            };
                            let caret = if self.typing { "|" } else { "" };
                            list.text(
                                &format!("{}{caret}", shown.0),
                                field.x + 12.0,
                                field.y + 9.0,
                                13.0,
                                false,
                                ink,
                                shown.1,
                            )?;
                            hits.push((field, Hit::Password));
                            y += 46.0;
                        }
                        // Cancel and Connect (or Disconnect).
                        let action = if network.connected {
                            "Disconnect"
                        } else if !network.joinable && network.profile.is_none() {
                            "Open settings"
                        } else {
                            "Connect"
                        };
                        let action_w = 104.0;
                        let action_x = w - 16.0 - action_w;
                        list.rect(action_x, y + 4.0, action_w, 34.0, 17.0, palette.tile_on)?;
                        list.text_centered(
                            action,
                            action_x + action_w / 2.0,
                            y + 12.0 + 9.0,
                            13.0,
                            true,
                            palette.tile_on_ink,
                            1.0,
                        )?;
                        hits.push((
                            Area::new(action_x, y + 4.0, action_w, 34.0),
                            Hit::Join(index),
                        ));
                        let cancel_x = action_x - 8.0 - 84.0;
                        list.rect(cancel_x, y + 4.0, 84.0, 34.0, 17.0, palette.button)?;
                        list.text_centered(
                            "Cancel",
                            cancel_x + 84.0 / 2.0,
                            y + 12.0 + 9.0,
                            13.0,
                            false,
                            ink,
                            1.0,
                        )?;
                        hits.push((Area::new(cancel_x, y + 4.0, 84.0, 34.0), Hit::CancelJoin));
                        y += 46.0;
                    }
                    y += 2.0;
                }
                if let Some(status) = &nearby.wifi_status {
                    list.text(status, 16.0, y + 4.0, 12.0, false, ink, 0.85)?;
                    y += 24.0;
                }
                list.text("More Wi-Fi settings", 16.0, y + 10.0, 13.0, true, ink, 0.85)?;
                hits.push((
                    Area::new(6.0, y, w - 12.0, 38.0),
                    Hit::Link("ms-settings:network-wifi"),
                ));
                y += 40.0;
            }
            Detail::Bluetooth => {
                y += 42.0;
                let empty = if radios.bluetooth == Some(false) {
                    Some("Bluetooth is off.")
                } else if nearby.devices.is_empty() {
                    Some("No paired devices.")
                } else {
                    None
                };
                if let Some(empty) = empty {
                    list.text(empty, 16.0, y + 2.0, 12.5, false, ink, 0.8)?;
                    y += 28.0;
                }
                for (index, device) in nearby.devices.iter().take(5).enumerate() {
                    if device.connected {
                        list.rect(6.0, y, w - 12.0, 52.0, 16.0, palette.tile_off)?;
                    }
                    let (circle, circle_ink) = if device.connected {
                        (palette.tile_on, palette.tile_on_ink)
                    } else {
                        (palette.button, ink)
                    };
                    list.rect(14.0, y + 9.0, 34.0, 34.0, 17.0, circle)?;
                    let glyph = match device.kind {
                        nearby::DeviceKind::Audio => HEADPHONES,
                        nearby::DeviceKind::Phone => PHONE,
                        nearby::DeviceKind::Keyboard => KEYBOARD,
                        nearby::DeviceKind::Mouse => MOUSE,
                        nearby::DeviceKind::Computer => LAPTOP,
                        nearby::DeviceKind::Other => BLUETOOTH,
                    };
                    list.glyph(glyph, 31.0, y + 26.0, 0.8, circle_ink, 1.0)?;
                    list.text(
                        &shorten(&device.name, 20),
                        58.0,
                        y + 8.0,
                        14.0,
                        true,
                        ink,
                        1.0,
                    )?;
                    let busy = nearby.busy_device == Some(device.address);
                    let state = if busy {
                        if device.connected {
                            "Disconnecting…"
                        } else {
                            "Connecting…"
                        }
                    } else if device.connected {
                        "Connected"
                    } else {
                        "Paired"
                    };
                    list.text(state, 58.0, y + 28.0, 12.0, false, ink, 0.7)?;
                    let action = if !device.switchable() {
                        "Settings"
                    } else if device.connected {
                        "Disconnect"
                    } else {
                        "Connect"
                    };
                    let button_w = 92.0;
                    let button_x = w - 14.0 - button_w;
                    let (fill, button_ink) = if device.switchable() && !device.connected {
                        (palette.tile_on, palette.tile_on_ink)
                    } else {
                        (palette.button, ink)
                    };
                    list.rect(button_x, y + 11.0, button_w, 30.0, 15.0, fill)?;
                    list.text_centered(
                        action,
                        button_x + button_w / 2.0,
                        y + 17.0 + 9.0,
                        12.0,
                        true,
                        button_ink,
                        1.0,
                    )?;
                    if !busy {
                        hits.push((
                            Area::new(button_x, y + 11.0, button_w, 30.0),
                            Hit::Device(index),
                        ));
                    }
                    y += 54.0;
                }
                let half = (w - 12.0 - 8.0) / 2.0;
                list.rect(6.0, y + 4.0, half, 38.0, 14.0, palette.button)?;
                list.text_centered(
                    "Add a device",
                    6.0 + half / 2.0,
                    y + 14.0 + 9.0,
                    13.0,
                    true,
                    ink,
                    1.0,
                )?;
                hits.push((
                    Area::new(6.0, y + 4.0, half, 38.0),
                    Hit::Link("ms-settings-connectabledevices:devicediscovery"),
                ));
                list.text_centered(
                    "Bluetooth settings",
                    6.0 + half + 8.0 + half / 2.0,
                    y + 14.0 + 9.0,
                    13.0,
                    true,
                    ink,
                    1.0,
                )?;
                hits.push((
                    Area::new(6.0 + half + 8.0, y + 4.0, half, 38.0),
                    Hit::Link("ms-settings:bluetooth"),
                ));
                y += 48.0;
            }
        }
        let height = y + 6.0;
        // The card, behind the list.
        canvas.rect(x, top, w, height, 22.0, palette.button)?;
        card.SetOffset(windows_numerics::Vector3::new(
            canvas.px(x),
            canvas.px(top),
            0.0,
        ))?;
        canvas.add_container(&card)?;
        for (area, hit) in hits {
            panel
                .hits
                .push((Area::new(area.x + x, area.y + top, area.w, area.h), hit));
        }
        Ok(top + height)
    }

    fn draw_control(&self, canvas: &Canvas<'_>, panel: &mut Panel, width: f32) -> Result<f32> {
        let palette = self.palette();
        let ink = palette.ink;
        let now = Local::now();
        let inner = width - PADDING * 2.0;
        let mut y = PADDING;

        // Header: time and date, settings and power. The hour in red, as
        // on the left pill.
        let hour = now.format("%-I").to_string();
        let minutes = now.format(":%M").to_string();
        canvas.text(&hour, PADDING, y - 4.0, 30.0, true, palette.hour, 1.0)?;
        let hour_w = canvas.measure(&hour, 30.0, true, palette.hour)?.width / canvas.scale;
        canvas.text(&minutes, PADDING + hour_w, y - 4.0, 30.0, true, ink, 1.0)?;
        let time_w = hour_w + canvas.measure(&minutes, 30.0, true, ink)?.width / canvas.scale;
        canvas.text(
            &now.format("%p").to_string(),
            PADDING + time_w + 4.0,
            y + 12.0,
            14.0,
            true,
            ink,
            1.0,
        )?;
        canvas.text(
            &now.format("%A, %-d %B").to_string(),
            PADDING,
            y + 34.0,
            13.0,
            false,
            ink,
            0.75,
        )?;
        for (index, (glyph, hit)) in [(POWER, Hit::Power), (GEAR, Hit::Settings)]
            .into_iter()
            .enumerate()
        {
            let x = width - PADDING - 44.0 - index as f32 * 52.0;
            canvas.rect(x, y + 2.0, 44.0, 44.0, 22.0, palette.button)?;
            canvas.glyph(glyph, x + 22.0, y + 24.0, 1.0, ink, 1.0)?;
            panel.hits.push((Area::new(x, y + 2.0, 44.0, 44.0), hit));
        }
        y += 56.0 + 14.0;

        // What is playing.
        // A drop-down open: the panel keeps to its list, to stay on screen.
        let detail = self.detail;
        if detail.is_none()
            && let Some(track) = self.media.as_ref().and_then(crate::media::Watch::snapshot)
            && !track.title.is_empty()
        {
            y = self.draw_music(canvas, panel, &track, width, y)? + 12.0;
        }

        // Sliders.
        let mut sliders = Vec::new();
        if let Some(level) = self.brightness.level() {
            sliders.push((Slider::Brightness, SUN, "Brightness", level));
        }
        if let Some(volume) = self.volume {
            let glyph = if volume.muted { MUTED } else { SPEAKER };
            sliders.push((Slider::Volume, glyph, "Volume", volume.percent));
        }
        if detail.is_some() {
            sliders.clear();
        }
        for (slider, glyph, name, level) in sliders {
            let area = Area::new(PADDING, y, inner, 50.0);
            canvas.rect(area.x, area.y, area.w, area.h, 25.0, palette.track)?;
            let filled = (area.w * f32::from(level) / 100.0).max(50.0);
            canvas.rect(area.x, area.y, filled, area.h, 25.0, palette.fill)?;
            canvas.glyph(
                glyph,
                area.x + 26.0,
                area.y + 25.0,
                1.0,
                palette.fill_ink,
                1.0,
            )?;
            canvas.text(
                name,
                area.x + 44.0,
                area.y + 15.0,
                14.0,
                true,
                palette.fill_ink,
                1.0,
            )?;
            canvas.text_right(
                &format!("{level}%"),
                area.x + area.w - 18.0,
                area.y + 16.0,
                13.0,
                false,
                ink,
                0.8,
            )?;
            panel.sliders.push((area, slider));
            panel.hits.push((area, Hit::Slider(slider)));
            y += 50.0 + 10.0;
        }
        y += 4.0;

        // Tiles, two to a row.
        let radios = self.radios.state();
        let focus = self.focus_left();
        let on_off = |on: bool| if on { "On" } else { "Off" };
        let tiles: Vec<(char, &str, String, Option<bool>, Hit)> = vec![
            (
                WIFI,
                "Wi-Fi",
                match (radios.wifi, self.network) {
                    (Some(true), Network::Wifi { .. }) => "Connected".to_owned(),
                    (Some(on), _) => on_off(on).to_owned(),
                    (None, _) => "Not available".to_owned(),
                },
                radios.wifi,
                Hit::Switch(Switch::Wifi),
            ),
            (
                BLUETOOTH,
                "Bluetooth",
                radios.bluetooth.map_or("Not available", on_off).to_owned(),
                radios.bluetooth,
                Hit::Switch(Switch::Bluetooth),
            ),
            (
                AIRPLANE,
                "Airplane mode",
                on_off(radios.airplane).to_owned(),
                Some(radios.airplane),
                Hit::Switch(Switch::Airplane),
            ),
            (
                HOTSPOT,
                "Hotspot",
                radios.hotspot.map_or("Not available", on_off).to_owned(),
                radios.hotspot,
                Hit::Switch(Switch::Hotspot),
            ),
            (
                SNIP,
                "Screenshot",
                "Snip an area".to_owned(),
                Some(false),
                Hit::Screenshot,
            ),
            (
                TIMER,
                "Focus",
                focus.map_or_else(
                    || format!("{FOCUS_MINUTES} min"),
                    |left| format!("{:02}:{:02} left", left / 60, left % 60),
                ),
                Some(focus.is_some()),
                Hit::Focus,
            ),
        ];
        let mut tiles = tiles;
        if detail.is_some() {
            tiles.truncate(2);
        }
        let rows = tiles.len().div_ceil(2) as f32;
        let tile_w = (inner - 10.0) / 2.0;
        for (index, (glyph, name, state, on, hit)) in tiles.into_iter().enumerate() {
            let x = PADDING + (index % 2) as f32 * (tile_w + 10.0);
            let ty = y + (index / 2) as f32 * (64.0 + 10.0);
            let active = on == Some(true);
            let (fill, tile_ink) = if active {
                (palette.tile_on, palette.tile_on_ink)
            } else {
                (palette.tile_off, ink)
            };
            canvas.rect(x, ty, tile_w, 64.0, 22.0, fill)?;
            let faded = if on.is_none() { 0.45 } else { 1.0 };
            canvas.glyph(glyph, x + 26.0, ty + 32.0, 1.1, tile_ink, faded)?;
            canvas.text(name, x + 48.0, ty + 13.0, 14.0, true, tile_ink, faded)?;
            canvas.text(
                &state,
                x + 48.0,
                ty + 33.0,
                12.0,
                false,
                tile_ink,
                0.8 * faded,
            )?;
            // Muelle Pro: Wi-Fi and Bluetooth split: the arrow opens their list.
            let expands = match index {
                0 => Some(Detail::Wifi),
                1 => Some(Detail::Bluetooth),
                _ => None,
            };
            match (on.is_some(), expands) {
                (true, Some(expand)) => {
                    let split = x + tile_w - 44.0;
                    let rule = match (active, self.look.light) {
                        (true, true) => rgba(255, 255, 255, 90),
                        (true, false) => rgba(11, 29, 58, 60),
                        (false, _) => palette.rule,
                    };
                    canvas.rect(split, ty + 16.0, 1.0, 32.0, 0.0, rule)?;
                    let arrow = if detail == Some(expand) {
                        CHEVRON_UP
                    } else {
                        CHEVRON_DOWN
                    };
                    canvas.glyph(arrow, split + 22.0, ty + 32.0, 0.7, tile_ink, 1.0)?;
                    panel
                        .hits
                        .push((Area::new(x, ty, tile_w - 44.0, 64.0), hit));
                    panel
                        .hits
                        .push((Area::new(split, ty, 44.0, 64.0), Hit::Expand(expand)));
                }
                (true, None) => panel.hits.push((Area::new(x, ty, tile_w, 64.0), hit)),
                (false, _) => {}
            }
        }
        y += rows * 64.0 + (rows - 1.0) * 10.0 + 14.0;
        if let Some(detail) = detail {
            y = self.draw_detail(canvas, panel, detail, width, y)? + 14.0;
        }

        // AI plans' usage limits.
        if detail.is_none()
            && let Some(usage) = &self.usage
        {
            y = self.draw_usage(canvas, &usage.snapshot(), width, y)?;
        }

        // Battery.
        if let Some(battery) = system::battery() {
            let icon = canvas.gfx.battery_brush(
                battery.percent,
                battery.charging,
                battery.saver,
                canvas.scale,
                ink,
            )?;
            canvas.label(&icon, PADDING + 2.0, y + 4.0, 1.0)?;
            let state = if battery.charging {
                format!("{}% · Charging", battery.percent)
            } else if battery.saver {
                format!("{}% · Energy saver", battery.percent)
            } else {
                format!("{}%", battery.percent)
            };
            canvas.text(&state, PADDING + 36.0, y + 1.0, 13.0, false, ink, 0.8)?;
            y += 20.0 + 4.0;
        } else {
            y -= 14.0;
        }
        Ok(y + PADDING)
    }

    fn draw_music(
        &self,
        canvas: &Canvas<'_>,
        panel: &mut Panel,
        track: &crate::media::Track,
        width: f32,
        y: f32,
    ) -> Result<f32> {
        let palette = self.palette();
        let ink = palette.ink;
        let (x, w, h) = (PADDING, width - PADDING * 2.0, 72.0);
        canvas.rect(x, y, w, h, 22.0, palette.tile_off)?;
        let art = 52.0;
        let (ax, ay) = (x + 10.0, y + (h - art) / 2.0);
        match crate::media::artwork(track) {
            Some(image) => {
                let c = &canvas.gfx.compositor;
                let side = canvas.px(art) as u32;
                let picture = canvas.gfx.icon_brush(image, side)?;
                let radius = canvas.px(14.0);
                let corners = c.CreateNineGridBrush()?;
                corners.SetSource(&canvas.gfx.rounded_mask(radius)?)?;
                corners.SetInsets(radius.ceil() + 1.0)?;
                let masked = c.CreateMaskBrush()?;
                masked.SetSource(&picture)?;
                masked.SetMask(&corners)?;
                canvas.brush(&masked.cast()?, ax, ay, art, art)?;
            }
            None => {
                canvas.rect(ax, ay, art, art, 14.0, rgba(214, 64, 124, 255))?;
                canvas.glyph(MUSIC, ax + art / 2.0, ay + art / 2.0, 1.2, Ink::Light, 1.0)?;
            }
        }
        let text_x = ax + art + 12.0;
        let text_w = (x + w - 100.0 - text_x).max(40.0);
        let title = canvas.gfx.text_brush_fitted(
            &track.title,
            canvas.scale,
            14.0,
            true,
            ink,
            canvas.px(text_w),
        )?;
        canvas.label(&title, text_x, y + 16.0, 1.0)?;
        if !track.artist.is_empty() {
            let artist = canvas.gfx.text_brush_fitted(
                &track.artist,
                canvas.scale,
                12.0,
                false,
                ink,
                canvas.px(text_w),
            )?;
            canvas.label(&artist, text_x, y + 38.0, 0.75)?;
        }
        let buttons = [
            (
                if track.playing { PAUSE } else { PLAY },
                MediaButton::PlayPause,
                track.toggle,
            ),
            (NEXT, MediaButton::Next, track.next),
        ];
        for (index, (glyph, button, enabled)) in buttons.into_iter().enumerate() {
            let bx = x + w - 96.0 + index as f32 * 46.0;
            let by = y + (h - 44.0) / 2.0;
            let opacity = if enabled { 1.0 } else { 0.35 };
            canvas.glyph(glyph, bx + 22.0, by + 22.0, 1.1, ink, opacity)?;
            if enabled {
                panel
                    .hits
                    .push((Area::new(bx, by, 44.0, 44.0), Hit::Media(button)));
            }
        }
        Ok(y + h)
    }

    fn draw_usage(
        &self,
        canvas: &Canvas<'_>,
        snapshot: &crate::usage::Snapshot,
        width: f32,
        y: f32,
    ) -> Result<f32> {
        use crate::usage::{Provider, State};
        let palette = self.palette();
        let ink = palette.ink;
        let shown = snapshot.visible_providers(crate::usage::active_providers());
        let providers: Vec<Provider> = Provider::ALL
            .into_iter()
            .filter(|provider| shown.has(*provider))
            .collect();
        if providers.is_empty() {
            return Ok(y);
        }
        let inner = width - PADDING * 2.0;
        let card_w = (inner - 10.0) / 2.0;
        let card_h = 64.0;
        for (index, provider) in providers.iter().enumerate() {
            let x = PADDING + (index % 2) as f32 * (card_w + 10.0);
            let cy = y + (index / 2) as f32 * (card_h + 10.0);
            canvas.rect(x, cy, card_w, card_h, 18.0, palette.tile_off)?;
            let usage = snapshot.get(*provider);
            canvas.text(provider.name(), x + 12.0, cy + 9.0, 12.0, false, ink, 0.8)?;
            let (percent, window, status) = match (usage.state, usage.main_window()) {
                (State::Ready, Some(window)) => (
                    Some(window.used_percent),
                    window.title(),
                    format!("{}% used", window.used_percent),
                ),
                (State::SignIn, _) => (None, String::new(), "Sign in".to_owned()),
                (State::Loading, _) => (None, String::new(), "Loading".to_owned()),
                _ => (None, String::new(), "Unavailable".to_owned()),
            };
            if !window.is_empty() {
                canvas.text_right(&window, x + card_w - 12.0, cy + 9.0, 12.0, false, ink, 0.8)?;
            }
            let bar_w = card_w - 24.0;
            canvas.rect(x + 12.0, cy + 30.0, bar_w, 6.0, 3.0, palette.track)?;
            if let Some(percent) = percent {
                let filled = (bar_w * f32::from(percent.min(100)) / 100.0).max(6.0);
                let color = if percent >= 90 {
                    rgba(224, 105, 63, 255)
                } else {
                    palette.fill
                };
                canvas.rect(x + 12.0, cy + 30.0, filled, 6.0, 3.0, color)?;
            }
            canvas.text(&status, x + 12.0, cy + 42.0, 12.0, true, ink, 1.0)?;
        }
        let rows = providers.len().div_ceil(2) as f32;
        Ok(y + rows * card_h + (rows - 1.0) * 10.0 + 14.0)
    }

    fn draw_calendar(&self, canvas: &Canvas<'_>, panel: &mut Panel, width: f32) -> Result<f32> {
        let palette = self.palette();
        let ink = palette.ink;
        let inner = width - PADDING * 2.0;
        let mut y = PADDING;

        if let Some(weather) = &self.weather {
            canvas.text(weather, PADDING, y, 15.0, true, ink, 1.0)?;
            y += 24.0;
            canvas.rect(PADDING, y, inner, 1.0, 0.5, palette.rule)?;
            y += 14.0;
        }

        let month = calendar::month(self.month_offset);
        canvas.text(&month.title, PADDING, y + 10.0, 17.0, true, ink, 1.0)?;
        for (index, (glyph, step)) in [(CHEVRON_RIGHT, 1), (CHEVRON_LEFT, -1)]
            .into_iter()
            .enumerate()
        {
            let x = width - PADDING - 40.0 - index as f32 * 44.0;
            canvas.glyph(glyph, x + 20.0, y + 20.0, 0.8, ink, 1.0)?;
            panel.hits.push((
                Area::new(x, y, 40.0, 40.0),
                Hit::Month(self.month_offset + step),
            ));
        }
        y += 48.0;
        let cell = inner / 7.0;
        for (column, name) in calendar::WEEKDAYS.iter().enumerate() {
            canvas.text_centered(
                name,
                PADDING + cell * (column as f32 + 0.5),
                y + 8.0,
                12.0,
                false,
                ink,
                0.7,
            )?;
        }
        y += 22.0;
        let row_h = 38.0;
        let rows = (month.first_column + month.days).div_ceil(7);
        for day in 1..=month.days {
            let slot = month.first_column + day - 1;
            let (column, row) = (slot % 7, slot / 7);
            let cx = PADDING + cell * (column as f32 + 0.5);
            let cy = y + row_h * (row as f32 + 0.5);
            let today = month.today == Some(day);
            if today {
                canvas.rect(cx - 17.0, cy - 17.0, 34.0, 34.0, 17.0, palette.tile_on)?;
            }
            let day_ink = if today { palette.tile_on_ink } else { ink };
            canvas.text_centered(&day.to_string(), cx, cy, 14.0, today, day_ink, 1.0)?;
        }
        y += row_h * rows as f32;

        Ok(y + PADDING)
    }

    fn tray_icons(&self) -> Vec<tray::Icon> {
        self.tray
            .as_ref()
            .map(|tray| tray.snapshot().icons().to_vec())
            .unwrap_or_default()
    }

    fn draw_tray(&self, gfx: &Gfx, canvas: &Canvas<'_>, panel: &mut Panel) -> Result<f32> {
        let icons = self.tray_icons();
        let palette = self.palette();
        if icons.is_empty() {
            canvas.text(
                "No tray icons",
                TRAY_PADDING + 4.0,
                TRAY_PADDING + 2.0,
                13.0,
                false,
                palette.ink,
                0.75,
            )?;
            return Ok(TRAY_PADDING * 2.0 + 20.0);
        }
        let side = (20.0 * self.panel_scale()).round() as u32;
        for (index, icon) in icons.iter().enumerate() {
            let (column, row) = ((index % TRAY_COLUMNS) as f32, (index / TRAY_COLUMNS) as f32);
            let x = TRAY_PADDING + column * (TRAY_CELL + TRAY_GAP);
            let y = TRAY_PADDING + row * (TRAY_CELL + TRAY_GAP);
            canvas.rect(x, y, TRAY_CELL, TRAY_CELL, 14.0, palette.button)?;
            let brush = gfx.icon_brush(&icon.image, side)?;
            canvas.brush(
                &brush.cast()?,
                x + (TRAY_CELL - 20.0) / 2.0,
                y + (TRAY_CELL - 20.0) / 2.0,
                20.0,
                20.0,
            )?;
            panel.hits.push((
                Area::new(x, y, TRAY_CELL, TRAY_CELL),
                Hit::TrayIcon(icon.id),
            ));
        }
        let rows = icons.len().div_ceil(TRAY_COLUMNS) as f32;
        Ok(TRAY_PADDING * 2.0 + rows * TRAY_CELL + (rows - 1.0) * TRAY_GAP)
    }

    /* ------------------------------------------------------------ input */

    /// A message for one of the corners' windows (see `corner_proc`).
    pub fn message(&mut self, gfx: &Gfx, hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Result<()> {
        let scale = if self
            .panel
            .as_ref()
            .is_some_and(|panel| panel.surface.hwnd == hwnd)
        {
            self.panel_scale()
        } else {
            self.scale
        };
        let point = (
            (l.0 & 0xFFFF) as i16 as f32 / scale,
            ((l.0 >> 16) & 0xFFFF) as i16 as f32 / scale,
        );
        match msg {
            WM_TIMER if w.0 == CLOCK_TIMER => self.tick(gfx),
            WM_TIMER if w.0 == OUTSIDE_TIMER => self.check_outside(gfx),
            WM_TIMER if w.0 == EDGE_TIMER => self.poll_edges(gfx),
            AUDIO_CHANGED => {
                if let Some(audio) = &mut self.audio {
                    self.volume = audio.volume();
                }
                self.refresh(gfx, Kind::Control)
            }
            NETWORK_CHANGED => {
                self.network = muelle_shell::status::network();
                self.radios.refresh();
                self.draw_pills(gfx)
            }
            BLUETOOTH_CHANGED => {
                self.radios.refresh();
                Ok(())
            }
            PRIVACY_CHANGED => {
                if let Some(watch) = &mut self.privacy_watch {
                    let _ = watch.arm();
                }
                self.privacy = muelle_shell::status::privacy();
                self.draw_pills(gfx)
            }
            NEARBY_CHANGED if self.detail.is_some() => self.redraw_open(gfx),
            NEARBY_CHANGED => Ok(()),
            WM_CHAR if self.typing => self.type_char(gfx, hwnd, w.0 as u32),
            WM_CHAR => Ok(()),
            RADIOS_CHANGED | BRIGHTNESS_CHANGED | MEDIA_CHANGED | USAGE_CHANGED => {
                self.refresh(gfx, Kind::Control)
            }
            WM_HOTKEY if w.0 == HOTKEY_CONTROL as usize => self.toggle(gfx, Kind::Control),
            WM_HOTKEY if w.0 == HOTKEY_CALENDAR as usize && self.options.calendar => {
                self.toggle(gfx, Kind::Calendar)
            }
            TRAY_CHANGED | TRAY_REGISTRY_CHANGED => {
                if msg == TRAY_REGISTRY_CHANGED
                    && let Some(watch) = &mut self.tray_registry
                {
                    let _ = watch.arm();
                    // A new app's icon: shown on the hidden taskbar too.
                    if self.options.tray {
                        tray::promote_all();
                    }
                }
                if let Some(tray) = &self.tray {
                    tray.refresh();
                }
                self.refresh(gfx, Kind::Tray)
            }
            WM_LBUTTONUP if hwnd == self.left.hwnd && point.0 < self.search_until => {
                self.close_panel();
                launcher::open_search();
                self.draw_pills(gfx)
            }
            WM_LBUTTONUP if hwnd == self.left.hwnd => self.toggle(gfx, Kind::Calendar),
            WM_LBUTTONUP if hwnd == self.right.hwnd && point.0 >= self.bell_from => {
                self.close_panel();
                launcher::open_notifications();
                self.draw_pills(gfx)
            }
            WM_LBUTTONUP if hwnd == self.right.hwnd => self.toggle(gfx, Kind::Control),
            WM_LBUTTONUP if hwnd == self.tray_button.hwnd => {
                if let Some(tray) = &self.tray {
                    tray.refresh();
                }
                self.toggle(gfx, Kind::Tray)
            }
            WM_LBUTTONDOWN => self.press(gfx, hwnd, point),
            WM_MOUSEMOVE => self.drag(gfx, point),
            WM_LBUTTONUP => self.release(gfx, hwnd, point, false),
            WM_RBUTTONUP => self.release(gfx, hwnd, point, true),
            _ => Ok(()),
        }
    }

    /// Redraws the panel of `kind` if it is open.
    fn refresh(&mut self, gfx: &Gfx, kind: Kind) -> Result<()> {
        if kind == Kind::Control {
            self.draw_pills(gfx)?;
        }
        if self.panel.as_ref().is_some_and(|panel| panel.kind == kind) && self.dragging.is_none() {
            self.open(gfx, kind)?;
        }
        Ok(())
    }

    fn tick(&mut self, gfx: &Gfx) -> Result<()> {
        let now = Local::now();
        let minute = now.hour() * 60 + now.minute();
        let look = appearance::current();
        let focus_running = self.focus_until.is_some();
        if focus_running && self.focus_left().is_none() {
            self.focus_until = None;
            self.cue = Some(crate::mascot::Act::Fresh);
        }
        if look != self.look {
            self.look = look;
            return self.relayout(gfx);
        }
        let language = system::input_language();
        let language_changed = language != self.language;
        self.language = language;
        if focus_running || language_changed || self.drawn_minute != Some(minute) {
            self.draw_pills(gfx)?;
            if self
                .panel
                .as_ref()
                .is_some_and(|panel| panel.kind == Kind::Control)
                && self.dragging.is_none()
            {
                self.open(gfx, Kind::Control)?;
            }
        }
        Ok(())
    }

    /// Closes the panel when a click lands anywhere else, or on Escape.
    fn check_outside(&mut self, _gfx: &Gfx) -> Result<()> {
        let Some(panel) = &self.panel else {
            return Ok(());
        };
        // SAFETY: Reading the global key state and cursor position.
        let (pressed, escape, cursor) = unsafe {
            let mut cursor = POINT::default();
            let _ = GetCursorPos(&mut cursor);
            (
                GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0
                    || GetAsyncKeyState(i32::from(VK_RBUTTON.0)) < 0,
                GetAsyncKeyState(i32::from(VK_ESCAPE.0)) < 0,
                cursor,
            )
        };
        let rect = panel.surface.rect;
        let glass = panel.glass;
        let inside_panel = {
            let x = (cursor.x - rect.left) as f32 / self.panel_scale();
            let y = (cursor.y - rect.top) as f32 / self.panel_scale();
            panel.surface.contains_screen(cursor) && glass.contains(x, y)
        };
        let on_pill = self.left.contains_screen(cursor)
            || self.right.contains_screen(cursor)
            || self.tray_button.contains_screen(cursor);
        let escape = escape && !std::mem::replace(&mut self.escape_was_down, escape);
        if escape && self.picked.is_some() {
            // Escape first leaves the password, then closes the panel.
            self.picked = None;
            self.password.clear();
            self.typing = false;
            return self.redraw_open(_gfx);
        }
        if escape || (pressed && !inside_panel && !on_pill && self.dragging.is_none()) {
            self.close_panel();
            // Redrawn by the next clock tick; keeps this path free of
            // drawing errors while Windows handles the click elsewhere.
            self.drawn_minute = None;
        }
        Ok(())
    }

    fn panel_hit(&self, hwnd: HWND, (x, y): (f32, f32)) -> Option<Hit> {
        let panel = self
            .panel
            .as_ref()
            .filter(|panel| panel.surface.hwnd == hwnd)?;
        panel
            .hits
            .iter()
            .find(|(area, _)| area.contains(x, y))
            .map(|(_, hit)| *hit)
    }

    fn press(&mut self, gfx: &Gfx, hwnd: HWND, point: (f32, f32)) -> Result<()> {
        if let Some(Hit::Slider(slider)) = self.panel_hit(hwnd, point) {
            let area = self
                .panel
                .as_ref()
                .and_then(|panel| panel.sliders.iter().find(|(_, s)| *s == slider))
                .map(|(area, _)| *area);
            if let Some(area) = area {
                self.dragging = Some((slider, area));
                // SAFETY: Our window keeps the mouse while the slider moves.
                unsafe {
                    SetCapture(hwnd);
                }
                self.slide(slider, area, point.0);
                return self.redraw_open(gfx);
            }
        }
        Ok(())
    }

    fn drag(&mut self, gfx: &Gfx, point: (f32, f32)) -> Result<()> {
        if let Some((slider, area)) = self.dragging {
            self.slide(slider, area, point.0);
            // Redrawing the panel draws its text again: often enough for
            // the slider to follow the pointer, no more.
            if self.drag_drawn.elapsed() >= Duration::from_millis(40) {
                self.drag_drawn = Instant::now();
                return self.redraw_open(gfx);
            }
        }
        Ok(())
    }

    fn slide(&mut self, slider: Slider, area: Area, x: f32) {
        let percent = (((x - area.x) / area.w).clamp(0.0, 1.0) * 100.0).round() as u8;
        match slider {
            Slider::Brightness => self.brightness.set(percent),
            Slider::Volume => {
                if let Some(audio) = &mut self.audio {
                    let _ = audio.set_percent(percent);
                    self.volume = audio.volume();
                }
            }
        }
    }

    fn redraw_open(&mut self, gfx: &Gfx) -> Result<()> {
        if let Some(kind) = self.panel.as_ref().map(|panel| panel.kind) {
            self.open(gfx, kind)?;
        }
        Ok(())
    }

    fn release(&mut self, gfx: &Gfx, hwnd: HWND, point: (f32, f32), context: bool) -> Result<()> {
        if self.dragging.take().is_some() {
            // SAFETY: Releases the capture taken in `press`.
            unsafe {
                let _ = ReleaseCapture();
            }
            return self.redraw_open(gfx);
        }
        let Some(hit) = self.panel_hit(hwnd, point) else {
            return Ok(());
        };
        match hit {
            Hit::TrayIcon(id) => {
                self.close_panel();
                if let Some(tray) = &self.tray {
                    tray.invoke(id, context);
                }
                return self.draw_pills(gfx);
            }
            _ if context => return Ok(()),
            Hit::Settings => {
                self.close_panel();
                let _ = launcher::open("ms-settings:");
            }
            Hit::Power => {
                self.close_panel();
                launcher::open_power_settings();
            }
            Hit::Screenshot => {
                self.close_panel();
                let _ = launcher::open("ms-screenclip:");
            }
            Hit::Switch(switch) => {
                if switch == Switch::Airplane {
                    self.cue = Some(if self.radios.state().airplane {
                        crate::mascot::Act::Online
                    } else {
                        crate::mascot::Act::Sleepy
                    });
                }
                self.radios.flip(switch);
                return Ok(());
            }
            Hit::Focus => {
                self.focus_until = if self.focus_until.is_some() {
                    None
                } else {
                    Some(Instant::now() + Duration::from_secs(FOCUS_MINUTES * 60))
                };
                self.redraw_open(gfx)?;
            }
            Hit::Month(offset) => {
                self.month_offset = offset;
                self.redraw_open(gfx)?;
            }
            Hit::Media(button) => {
                if let Some(media) = &self.media
                    && let Some(track) = media.snapshot()
                {
                    let control = match button {
                        MediaButton::PlayPause => crate::media::Control::PlayPause,
                        MediaButton::Next => crate::media::Control::Next,
                    };
                    media.send(&track, control);
                }
                return Ok(());
            }
            Hit::Slider(_) => {}
            Hit::Expand(detail) => {
                self.picked = None;
                self.password.clear();
                self.typing = false;
                if self.detail == Some(detail) {
                    self.detail = None;
                } else {
                    self.detail = Some(detail);
                    match detail {
                        Detail::Wifi => self.nearby.scan_wifi(),
                        Detail::Bluetooth => self.nearby.list_devices(),
                    }
                }
                return self.redraw_open(gfx);
            }
            Hit::Rescan => {
                self.nearby.scan_wifi();
                return self.redraw_open(gfx);
            }
            Hit::Network(index) => {
                let Some(network) = self.nearby.snapshot().networks.get(index).cloned() else {
                    return Ok(());
                };
                self.password.clear();
                if self.picked.as_deref() == Some(network.ssid.as_str()) {
                    self.picked = None;
                    self.typing = false;
                } else {
                    self.picked = Some(network.ssid.clone());
                    self.typing = false;
                    if needs_password(&network) {
                        self.start_typing(hwnd);
                    }
                }
                return self.redraw_open(gfx);
            }
            Hit::Password => {
                self.start_typing(hwnd);
                return self.redraw_open(gfx);
            }
            Hit::CancelJoin => {
                self.picked = None;
                self.password.clear();
                self.typing = false;
                return self.redraw_open(gfx);
            }
            Hit::Join(index) => {
                if let Some(network) = self.nearby.snapshot().networks.get(index).cloned() {
                    self.join(&network);
                }
                return self.redraw_open(gfx);
            }
            Hit::Device(index) => {
                if let Some(device) = self.nearby.snapshot().devices.get(index).cloned() {
                    if device.switchable() {
                        self.nearby.switch_device(device.address, !device.connected);
                    } else {
                        self.close_panel();
                        let _ = launcher::open("ms-settings:bluetooth");
                    }
                }
                return self.redraw_open(gfx);
            }
            Hit::Link(page) => {
                self.close_panel();
                let _ = launcher::open(page);
            }
        }
        self.draw_pills(gfx)
    }
}

/// A container for a drop-down's list, placed once its card is drawn.
fn gfx_card(canvas: &Canvas<'_>) -> Result<windows::UI::Composition::ContainerVisual> {
    Ok(canvas.gfx.compositor.CreateContainerVisual()?)
}

/// `text` cut to `most` characters with an ellipsis.
fn shorten(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        text.to_owned()
    } else {
        let mut cut: String = text.chars().take(most - 1).collect();
        cut.push('…');
        cut
    }
}

/// Muelle Pro: the Wi-Fi list's password and joining.
impl Corners {
    /// Connects to the network picked, disconnects it if connected, or opens
    /// Windows' own list for a network we cannot join (enterprise sign-in).
    fn join(&mut self, network: &nearby::Network) {
        if network.connected {
            self.nearby.disconnect_wifi();
        } else if !network.joinable && network.profile.is_none() {
            self.close_panel();
            let _ = launcher::open("ms-availablenetworks:");
            return;
        } else if needs_password(network) {
            if self.password.chars().count() < 8 {
                // Too short for a Wi-Fi password: keep typing.
                return;
            }
            self.nearby
                .connect(network.clone(), Some(self.password.clone()));
        } else {
            self.nearby.connect(network.clone(), None);
        }
        self.picked = None;
        self.password.clear();
        self.typing = false;
    }

    /// Gives the panel the keyboard: it is made not to take it, so clicks
    /// elsewhere keep their window in front.
    fn start_typing(&mut self, hwnd: HWND) {
        self.typing = true;
        // SAFETY: Our own panel window, after the user clicked it.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style & !(WS_EX_NOACTIVATE.0 as isize));
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
        }
    }

    fn type_char(&mut self, gfx: &Gfx, hwnd: HWND, code: u32) -> Result<()> {
        match code {
            // Backspace.
            0x08 => {
                self.password.pop();
            }
            // Enter: connect.
            0x0D => {
                let picked = self.picked.clone();
                let snapshot = self.nearby.snapshot();
                if let Some(network) = snapshot
                    .networks
                    .iter()
                    .find(|n| Some(&n.ssid) == picked.as_ref())
                {
                    self.join(network);
                }
            }
            // Ctrl+V.
            0x16 => {
                if let Some(text) = clipboard_text(hwnd) {
                    self.password
                        .extend(text.chars().filter(|c| !c.is_control()));
                }
            }
            code => {
                if let Some(c) = char::from_u32(code).filter(|c| !c.is_control()) {
                    self.password.push(c);
                }
            }
        }
        // A WPA password is at most 63 characters.
        while self.password.chars().count() > 63 {
            self.password.pop();
        }
        self.redraw_open(gfx)
    }
}

fn needs_password(network: &nearby::Network) -> bool {
    network.secure && network.profile.is_none() && network.joinable && !network.connected
}

/// The clipboard's text, for pasting a password.
fn clipboard_text(hwnd: HWND) -> Option<String> {
    use windows::Win32::{
        Foundation::HGLOBAL,
        System::{
            DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard},
            Memory::{GlobalLock, GlobalUnlock},
        },
    };
    // SAFETY: The clipboard is opened and closed here; the text is copied
    // out while its memory is locked.
    unsafe {
        OpenClipboard(Some(hwnd)).ok()?;
        // CF_UNICODETEXT.
        let text = GetClipboardData(13).ok().and_then(|data| {
            let memory = HGLOBAL(data.0);
            let pointer = GlobalLock(memory) as *const u16;
            if pointer.is_null() {
                return None;
            }
            let mut length = 0;
            while *pointer.add(length) != 0 && length < 1024 {
                length += 1;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(pointer, length));
            let _ = GlobalUnlock(memory);
            Some(text)
        });
        let _ = CloseClipboard();
        text
    }
}

impl Drop for Corners {
    fn drop(&mut self) {
        self.close_panel();
        // SAFETY: The left pill's window owns the clock timer and hot keys.
        unsafe {
            let _ = KillTimer(Some(self.left.hwnd), CLOCK_TIMER);
            let _ = KillTimer(Some(self.left.hwnd), EDGE_TIMER);
            if self.hotkeys {
                let _ = UnregisterHotKey(Some(self.left.hwnd), HOTKEY_CONTROL);
                let _ = UnregisterHotKey(Some(self.left.hwnd), HOTKEY_CALENDAR);
            }
        }
    }
}

const TRAY_COLUMNS: usize = 5;
const TRAY_CELL: f32 = 44.0;
const TRAY_GAP: f32 = 6.0;
const TRAY_PADDING: f32 = 12.0;

fn tray_width(count: usize) -> f32 {
    let columns = count.clamp(4, TRAY_COLUMNS) as f32;
    TRAY_PADDING * 2.0 + columns * TRAY_CELL + (columns - 1.0) * TRAY_GAP
}

/// A pill's glass: fully rounded, brighter while its panel is open.
fn pill_glass(canvas: &Canvas<'_>, theme: &Theme, w: f32, h: f32, active: bool) -> Result<()> {
    let glass = theme.panel(
        canvas.gfx,
        Vector2::new(canvas.px(w), canvas.px(h)),
        canvas.px(h / 2.0),
        canvas.scale,
    )?;
    canvas.add_container(&glass)?;
    if active {
        let tint = if theme.light {
            rgba(255, 255, 255, 110)
        } else {
            rgba(255, 255, 255, 40)
        };
        canvas.rect(0.0, 0.0, w, h, h / 2.0, tint)?;
    }
    Ok(())
}

unsafe extern "system" fn corner_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // A panel's shadow room lets clicks through to what is under it.
        WM_NCHITTEST => {
            // SAFETY: Default processing for our own window.
            let hit = unsafe { DefWindowProcW(hwnd, msg, w, l) };
            let point = POINT {
                x: (l.0 & 0xFFFF) as i16 as i32,
                y: ((l.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            if !app::corners_hit_test(hwnd, point) {
                return LRESULT(HTTRANSPARENT as isize);
            }
            return hit;
        }
        WM_TIMER | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE | WM_RBUTTONUP => {
            app::corners_message(hwnd, msg, w, l);
        }
        AUDIO_CHANGED..=NEARBY_CHANGED | WM_HOTKEY | WM_CHAR => {
            app::corners_message(hwnd, msg, w, l)
        }
        // SAFETY: Default processing for our own window.
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
    LRESULT(0)
}

impl Corners {
    /// Whether a screen point belongs to the content of window `hwnd`
    /// (false over a panel's shadow room).
    pub fn hit_test(&self, hwnd: HWND, point: POINT) -> bool {
        match &self.panel {
            Some(panel) if panel.surface.hwnd == hwnd => {
                let x = (point.x - panel.surface.rect.left) as f32 / self.panel_scale();
                let y = (point.y - panel.surface.rect.top) as f32 / self.panel_scale();
                panel.glass.contains(x, y)
            }
            _ => true,
        }
    }
}
