//! What a screen reader is told: every button and row with its name, where it is, and that it can be pressed.

#![allow(clippy::upper_case_acronyms, non_upper_case_globals)]
use crate::ui::{Role, Ui, Widget};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Somebody pressed a button without a mouse. Behind it comes which one.
pub const PRESSED: u32 = WM_APP + 7;

struct Page {
    scale: f32,
    all: Vec<Widget>,
    focus: u64,
}

static ASKED: AtomicBool = AtomicBool::new(false);
static PAGES: Mutex<BTreeMap<isize, Page>> = Mutex::new(BTreeMap::new());

/// Somebody has the window read to them. Then the buttons that hide must stay in the list, although nobody sees them.
pub fn asked() -> bool {
    ASKED.load(Ordering::Relaxed)
}

/// After each picture of the window. Costs nothing as long as nobody asks.
pub fn keep(hwnd: HWND, ui: &Ui) {
    if !ASKED.load(Ordering::Relaxed) {
        return;
    }
    let all = ui.shown.iter().filter(|w| w.role != Role::Ground && w.rect.w > 0.0 && w.rect.h > 0.0).cloned().collect();
    let page = Page { scale: crate::window::scale(hwnd), all, focus: ui.focus };
    let old = PAGES.lock().unwrap().insert(hwnd.0 as isize, page).map_or(0, |p| p.focus);
    unsafe {
        if old != ui.focus && UiaClientsAreListening().as_bool() {
            let who: IRawElementProviderSimple =
                if ui.focus == 0 { Root(hwnd.0 as isize).into() } else { Part(hwnd.0 as isize, ui.focus).into() };
            let _ = UiaRaiseAutomationEvent(&who, UIA_AutomationFocusChangedEventId);
        }
    }
}

pub fn answer(hwnd: HWND, w: WPARAM, l: LPARAM, ui: &Ui) -> Option<LRESULT> {
    if l.0 as i32 != UiaRootObjectId {
        return None;
    }
    if !ASKED.swap(true, Ordering::Relaxed) {
        // Once more, with the buttons that hide.
        crate::app::wake();
    }
    keep(hwnd, ui);
    let root: IRawElementProviderSimple = Root(hwnd.0 as isize).into();
    Some(unsafe { UiaReturnRawElementProvider(hwnd, w, l, &root) })
}

fn page<T>(h: isize, f: impl FnOnce(&Page) -> Option<T>) -> Option<T> {
    PAGES.lock().unwrap().get(&h).and_then(f)
}

fn none<T>() -> Result<T> {
    Err(Error::empty())
}

fn text(s: &str) -> VARIANT {
    VARIANT::from(BSTR::from(s))
}

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root(isize);

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IInvokeProvider, IToggleProvider)]
struct Part(isize, u64);

impl Part {
    fn get<T>(&self, f: impl FnOnce(&Widget) -> T) -> Option<T> {
        page(self.0, |p| p.all.iter().find(|w| w.id == self.1).map(f))
    }

    fn press(&self) -> Result<()> {
        unsafe { PostMessageW(Some(HWND(self.0 as *mut _)), PRESSED, WPARAM(self.1 as usize), LPARAM(0)) }
    }
}

fn on_screen(h: isize, x: f32, y: f32, w: f32, hi: f32) -> UiaRect {
    let s = page(h, |p| Some(p.scale)).unwrap_or(1.0) as f64;
    let mut p = POINT::default();
    unsafe {
        let _ = ClientToScreen(HWND(h as *mut _), &mut p);
    }
    UiaRect {
        left: p.x as f64 + x as f64 * s,
        top: p.y as f64 + y as f64 * s,
        width: w as f64 * s,
        height: hi as f64 * s,
    }
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    fn GetPatternProvider(&self, _id: UIA_PATTERN_ID) -> Result<IUnknown> {
        none()
    }
    fn GetPropertyValue(&self, _id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        // The name and all else are those of the window.
        Ok(VARIANT::default())
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(HWND(self.0 as *mut _)) }
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, to: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let id = page(self.0, |p| match to {
            NavigateDirection_FirstChild => p.all.first().map(|w| w.id),
            NavigateDirection_LastChild => p.all.last().map(|w| w.id),
            _ => None,
        });
        id.map_or_else(none, |i| Ok(Part(self.0, i).into()))
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        none()
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let (w, h) = crate::window::client(HWND(self.0 as *mut _));
        let s = page(self.0, |p| Some(p.scale)).unwrap_or(1.0);
        Ok(on_screen(self.0, 0.0, 0.0, w as f32 / s, h as f32 / s))
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        none()
    }
    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root(self.0).into())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let o = on_screen(self.0, 0.0, 0.0, 0.0, 0.0);
        let id = page(self.0, |p| {
            let (x, y) = ((x - o.left) as f32 / p.scale, (y - o.top) as f32 / p.scale);
            p.all.iter().rev().find(|w| w.rect.has(x, y)).map(|w| w.id)
        });
        Ok(id.map_or_else(|| Root(self.0).into(), |i| Part(self.0, i).into()))
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        match page(self.0, |p| Some(p.focus)).unwrap_or(0) {
            0 => none(),
            i => Ok(Part(self.0, i).into()),
        }
    }
}

impl IRawElementProviderSimple_Impl for Part_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    fn GetPatternProvider(&self, id: UIA_PATTERN_ID) -> Result<IUnknown> {
        let role = self.get(|w| w.role);
        let switch = role == Some(Role::Switch);
        if id == UIA_TogglePatternId && switch
            || id == UIA_InvokePatternId
                && !switch
                && !matches!(role, None | Some(Role::Text | Role::Field | Role::Slider))
        {
            return Part(self.0, self.1).cast_unknown();
        }
        none()
    }
    #[allow(non_upper_case_globals)]
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let focus = page(self.0, |p| Some(p.focus)) == Some(self.1);
        let v = self.get(|w| match id {
            UIA_NamePropertyId => text(&w.name),
            UIA_ControlTypePropertyId => VARIANT::from(
                match w.role {
                    Role::Button | Role::Switch => UIA_ButtonControlTypeId,
                    Role::Slider => UIA_SliderControlTypeId,
                    Role::Field => UIA_EditControlTypeId,
                    Role::Row => UIA_ListItemControlTypeId,
                    Role::Menu => UIA_MenuItemControlTypeId,
                    Role::Page => UIA_TabItemControlTypeId,
                    Role::Link => UIA_HyperlinkControlTypeId,
                    _ => UIA_TextControlTypeId,
                }
                .0,
            ),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(w.role != Role::Text),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(focus),
            UIA_IsEnabledPropertyId | UIA_IsContentElementPropertyId | UIA_IsControlElementPropertyId => {
                VARIANT::from(true)
            }
            _ => VARIANT::default(),
        });
        Ok(v.unwrap_or_default())
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        none()
    }
}

impl Part {
    fn cast_unknown(self) -> Result<IUnknown> {
        let s: IRawElementProviderSimple = self.into();
        s.cast()
    }
}

impl IRawElementProviderFragment_Impl for Part_Impl {
    fn Navigate(&self, to: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if to == NavigateDirection_Parent {
            return Ok(Root(self.0).into());
        }
        let id = page(self.0, |p| {
            let i = p.all.iter().position(|w| w.id == self.1)?;
            match to {
                NavigateDirection_NextSibling => p.all.get(i + 1),
                NavigateDirection_PreviousSibling => p.all.get(i.checked_sub(1)?),
                _ => None,
            }
            .map(|w| w.id)
        });
        id.map_or_else(none, |i| Ok(Part(self.0, i).into()))
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        unsafe {
            let a = SafeArrayCreateVector(VT_I4, 0, 3);
            for (i, v) in [UiaAppendRuntimeId as i32, self.1 as i32, (self.1 >> 32) as i32].iter().enumerate() {
                SafeArrayPutElement(a, &(i as i32), v as *const i32 as *const _)?;
            }
            Ok(a)
        }
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let r = self.get(|w| w.rect).unwrap_or_default();
        Ok(on_screen(self.0, r.x, r.y, r.w, r.h))
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        none()
    }
    fn SetFocus(&self) -> Result<()> {
        unsafe { PostMessageW(Some(HWND(self.0 as *mut _)), PRESSED, WPARAM(self.1 as usize), LPARAM(1)) }
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root(self.0).into())
    }
}

impl IInvokeProvider_Impl for Part_Impl {
    fn Invoke(&self) -> Result<()> {
        self.press()
    }
}

impl IToggleProvider_Impl for Part_Impl {
    fn Toggle(&self) -> Result<()> {
        self.press()
    }
    fn ToggleState(&self) -> Result<ToggleState> {
        Ok(if self.get(|w| w.on).flatten() == Some(true) { ToggleState_On } else { ToggleState_Off })
    }
}
