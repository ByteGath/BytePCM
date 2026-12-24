// SPDX-License-Identifier: AGPL-3.0-only

//! Windows thumbnail controls for the one main window. The UI thread owns
//! the subclass, COM interface and icons. Playback stays on the existing worker.
use crate::transport::{Control, Transport};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use tauri::{AppHandle, Manager};
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::{
            Shell::{
                DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass,
                TaskbarList, THBF_DISABLED, THBF_ENABLED, THBN_CLICKED, THB_FLAGS, THB_ICON,
                THB_TOOLTIP, THUMBBUTTON,
            },
            WindowsAndMessaging::{
                CreateIcon, DestroyIcon, RegisterWindowMessageW, HICON, WM_COMMAND, WM_NCDESTROY,
            },
        },
    },
};

const PREVIOUS: u32 = 0x4250;
const TOGGLE: u32 = PREVIOUS + 1;
const NEXT: u32 = PREVIOUS + 2;
const SUBCLASS: usize = 0x4250;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Empty,
    Paused,
    Playing,
    Loading,
}

impl Mode {
    pub(super) fn from_session(selected: bool, playing: bool, loading: bool) -> Self {
        if !selected {
            Self::Empty
        } else if loading {
            Self::Loading
        } else if playing {
            Self::Playing
        } else {
            Self::Paused
        }
    }

    fn middle(self) -> (Glyph, &'static str) {
        match self {
            Self::Empty | Self::Paused => (Glyph::Play, "Play"),
            Self::Playing => (Glyph::Pause, "Pause"),
            Self::Loading => (Glyph::Cancel, "Cancel loading"),
        }
    }
}

fn clicked(param: WPARAM) -> Option<Control> {
    let word = param.0 as u32;
    if word >> 16 != THBN_CLICKED {
        return None;
    }
    match word & 0xffff {
        PREVIOUS => Some(Control::Previous),
        TOGGLE => Some(Control::Toggle),
        NEXT => Some(Control::Next),
        _ => None,
    }
}

// A two-tone outline keeps the symbols legible on light and dark taskbars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Glyph {
    Previous,
    Play,
    Pause,
    Cancel,
    Next,
}

impl Glyph {
    fn inside(self, x: i32, y: i32) -> bool {
        let x = if self == Self::Previous { 31 - x } else { x };
        let distance = (2 * y - 31).abs();
        match self {
            Self::Play => x >= 8 && 4 * distance <= 5 * (26 - x),
            Self::Pause => distance < 20 && ((8..14).contains(&x) || (18..24).contains(&x)),
            Self::Cancel => distance < 16 && (8..24).contains(&x),
            Self::Previous | Self::Next => {
                (x >= 5 && 4 * distance <= 5 * (21 - x)) || (distance < 20 && (22..27).contains(&x))
            }
        }
    }

    fn icon(self) -> Result<Icon> {
        let mut mask = [0xffu8; 32 * 4];
        let mut pixels = [0u8; 32 * 32 * 4];
        for y in 0..32 {
            for x in 0..32 {
                let color = if self.inside(x, y) {
                    [255, 255, 255, 255]
                } else if (-1..=1).any(|dy| (-1..=1).any(|dx| self.inside(x + dx, y + dy))) {
                    [38, 31, 29, 255]
                } else {
                    continue;
                };
                let i = (32 * y + x) as usize;
                mask[i / 8] &= !(0x80 >> (i % 8));
                pixels[4 * i..4 * i + 4].copy_from_slice(&color);
            }
        }
        // SAFETY: 32 aligned rows of 1-bit AND mask and 32-bit BGRA pixels.
        // CreateIcon copies both buffers before returning.
        unsafe { CreateIcon(None, 32, 32, 1, 32, mask.as_ptr(), pixels.as_ptr()).map(Icon) }
    }
}

struct Icon(HICON);
impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: Owned handle from CreateIcon. Explorer copies it on submission.
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}

fn button(id: u32, icon: &Icon, text: &str, enabled: bool) -> THUMBBUTTON {
    let mut b = THUMBBUTTON {
        dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
        iId: id,
        hIcon: icon.0,
        dwFlags: if enabled { THBF_ENABLED } else { THBF_DISABLED },
        ..Default::default()
    };
    for (dest, unit) in b.szTip.iter_mut().take(259).zip(text.encode_utf16()) {
        *dest = unit;
    }
    b
}

struct Toolbar {
    hwnd: HWND,
    app: AppHandle,
    ready_message: u32,
    shell: RefCell<Option<ITaskbarList3>>,
    displayed: Cell<Option<Mode>>,
}

thread_local! {
    static TOOLBAR: RefCell<Option<Rc<Toolbar>>> = const { RefCell::new(None) };
}

// Never borrow the thread-local slot across a call into the shell. COM may
// dispatch another window message before the original call returns.
fn current() -> Option<Rc<Toolbar>> {
    TOOLBAR.with(|slot| slot.borrow().clone())
}

pub(super) fn install(hwnd: HWND, app: AppHandle) {
    // SAFETY: the Tauri setup callback owns this thread's main window. No
    // borrowed pointers are passed to the subclass or kept by Windows.
    unsafe {
        let ready_message = RegisterWindowMessageW(w!("TaskbarButtonCreated"));
        if ready_message != 0 && SetWindowSubclass(hwnd, Some(window_proc), SUBCLASS, 0).as_bool() {
            let bar = Toolbar {
                hwnd,
                app,
                ready_message,
                shell: RefCell::new(None),
                displayed: Cell::new(None),
            };
            TOOLBAR.with(|slot| slot.replace(Some(Rc::new(bar))));
        }
    }
}

unsafe fn connect() -> Result<ITaskbarList3> {
    // SAFETY: Tauri initializes COM on the GUI thread before building the WebView.
    let shell: ITaskbarList3 =
        unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)? };
    unsafe { shell.HrInit()? };
    Ok(shell)
}

impl Toolbar {
    fn sync(&self) -> Result<()> {
        let Some(player) = self.app.try_state::<Transport>() else {
            return Ok(());
        };
        let mode = player.taskbar_mode();
        let previous = self.displayed.get();
        if previous == Some(mode) {
            return Ok(());
        }
        let Some(shell) = self.shell.borrow().clone() else {
            return Ok(());
        };
        let (glyph, tip) = mode.middle();
        let icons = [Glyph::Previous.icon()?, glyph.icon()?, Glyph::Next.icon()?];
        let enabled = mode != Mode::Empty;
        let buttons = [
            button(PREVIOUS, &icons[0], "Previous track", enabled),
            button(TOGGLE, &icons[1], tip, enabled),
            button(NEXT, &icons[2], "Next track", enabled),
        ];
        // SAFETY: all icons and tooltips outlive this synchronous UI-thread call.
        // Windows permits adding the buttons only once per taskbar creation.
        unsafe {
            if previous.is_some() {
                shell.ThumbBarUpdateButtons(self.hwnd, &buttons)?;
            } else {
                shell.ThumbBarAddButtons(self.hwnd, &buttons)?;
            }
        }
        self.displayed.set(Some(mode));
        Ok(())
    }
}

pub(super) fn refresh() {
    if let Some(bar) = current() {
        // Explorer can be unavailable. The in-app controls remain independent.
        let _ = bar.sync();
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if let Some(bar) = current().filter(|bar| bar.hwnd == hwnd) {
        if msg == WM_NCDESTROY {
            // SAFETY: this is our exact HWND, callback and subclass ID.
            unsafe {
                let _ = RemoveWindowSubclass(hwnd, Some(window_proc), id);
            }
            TOOLBAR.with(|slot| slot.take());
        } else if msg == bar.ready_message {
            // Explorer also sends this after it restarts.
            bar.displayed.set(None);
            bar.shell.replace(unsafe { connect() }.ok());
            let _ = bar.sync();
        } else if msg == WM_COMMAND {
            if let Some(command) = clicked(wp) {
                if let Some(player) = bar.app.try_state::<Transport>() {
                    if player.taskbar_mode() != Mode::Empty {
                        let _ = player.send(command);
                    }
                }
                return LRESULT(0);
            }
        }
    }
    // SAFETY: forward all unrelated messages unchanged along the subclass chain.
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

// Opt-in WebView test only. Wait for a real Explorer registration, then feed
// its click messages to the same window without reading or controlling other apps.
#[cfg(test)]
pub(super) fn exercise(action: &str) -> std::result::Result<&'static str, String> {
    use windows::Win32::UI::WindowsAndMessaging::SendMessageW;
    let bar = current().ok_or("No thumbnail listener on the GUI thread")?;
    let status = match bar.displayed.get() {
        None => "pending",
        Some(Mode::Empty) => "empty",
        Some(Mode::Paused) => "paused",
        Some(Mode::Playing) => "playing",
        Some(Mode::Loading) => "loading",
    };
    let id = match action {
        "status" => return Ok(status),
        "previous" => PREVIOUS,
        "toggle" => TOGGLE,
        "next" => NEXT,
        _ => return Err("Invalid test control".into()),
    };
    let param = WPARAM(((THBN_CLICKED << 16) | id) as usize);
    // SAFETY: this test's own HWND and a value-only command.
    unsafe {
        SendMessageW(bar.hwnd, WM_COMMAND, Some(param), None);
    }
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_thumbnail_notifications_are_commands() {
        let click = |id: u32| clicked(WPARAM(((THBN_CLICKED << 16) | id) as usize));
        assert!(matches!(click(PREVIOUS), Some(Control::Previous)));
        assert!(matches!(click(TOGGLE), Some(Control::Toggle)));
        assert!(matches!(click(NEXT), Some(Control::Next)));
        assert!(click(NEXT + 1).is_none());
        assert!(clicked(WPARAM(TOGGLE as usize)).is_none());
        assert!(clicked(WPARAM((1 << 16) | PREVIOUS as usize)).is_none());
    }

    #[test]
    fn shell_buttons_match_the_worker_including_pending_loads() {
        let mode = Mode::from_session;
        assert_eq!(mode(false, false, false), Mode::Empty);
        assert_eq!(mode(true, false, false), Mode::Paused);
        assert_eq!(mode(true, false, false).middle(), (Glyph::Play, "Play"));
        assert_eq!(mode(true, true, false).middle(), (Glyph::Pause, "Pause"));
        assert_eq!(
            mode(true, false, true).middle(),
            (Glyph::Cancel, "Cancel loading")
        );
        assert_eq!(mode(false, true, true), Mode::Empty);
    }

    #[test]
    fn native_icons_and_tooltips_are_valid() {
        for (glyph, label) in [
            (Glyph::Previous, "Previous track"),
            (Glyph::Play, "Play"),
            (Glyph::Pause, "Pause"),
            (Glyph::Cancel, "Cancel loading"),
            (Glyph::Next, "Next track"),
        ] {
            let icon = glyph.icon().unwrap();
            assert!(!icon.0.is_invalid());
            for enabled in [false, true] {
                let b = button(TOGGLE, &icon, label, enabled);
                assert_eq!(b.dwFlags.contains(THBF_DISABLED), !enabled);
                let end = b.szTip.iter().position(|&u| u == 0).unwrap();
                assert_eq!(String::from_utf16(&b.szTip[..end]).unwrap(), label);
            }
        }
    }
}
