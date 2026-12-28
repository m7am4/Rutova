//! Tells screen readers what the panel shows.
#![allow(non_upper_case_globals)]

use std::sync::{Arc, Mutex};
use windows::core::{implement, IUnknown, BSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    IRawElementProviderSimple, IRawElementProviderSimple_Impl, IValueProvider, IValueProvider_Impl,
    NotificationKind_ItemAdded, NotificationProcessing_MostRecent, ProviderOptions,
    ProviderOptions_ServerSideProvider, UIA_ControlTypePropertyId, UIA_EditControlTypeId,
    UIA_HasKeyboardFocusPropertyId, UIA_IsKeyboardFocusablePropertyId, UIA_NamePropertyId, UIA_ValuePatternId,
    UiaClientsAreListening, UiaHostProviderFromHwnd, UiaRaiseNotificationEvent, UiaReturnRawElementProvider,
    UIA_PATTERN_ID, UIA_PROPERTY_ID,
};

type Shared = Arc<Mutex<String>>;

#[implement(IRawElementProviderSimple, IValueProvider)]
struct SearchBox {
    window: isize,
    text: Shared,
}

impl IRawElementProviderSimple_Impl for SearchBox_Impl {
    fn ProviderOptions(&self) -> windows::core::Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> windows::core::Result<IUnknown> {
        if pattern == UIA_ValuePatternId {
            let value: IValueProvider = SearchBox { window: self.window, text: self.text.clone() }.into();
            return windows::core::Interface::cast(&value);
        }
        Err(windows::core::Error::empty())
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> windows::core::Result<VARIANT> {
        Ok(match property {
            UIA_NamePropertyId => VARIANT::from("Rutova Search"),
            UIA_ControlTypePropertyId => VARIANT::from(UIA_EditControlTypeId.0),
            UIA_HasKeyboardFocusPropertyId | UIA_IsKeyboardFocusablePropertyId => VARIANT::from(true),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> windows::core::Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(HWND(self.window as _)) }
    }
}

impl IValueProvider_Impl for SearchBox_Impl {
    fn SetValue(&self, _: &windows::core::PCWSTR) -> windows::core::Result<()> {
        Err(windows::core::Error::empty())
    }

    fn Value(&self) -> windows::core::Result<BSTR> {
        Ok(BSTR::from(self.text.lock().map(|t| t.clone()).unwrap_or_default()))
    }

    fn IsReadOnly(&self) -> windows::core::Result<windows::core::BOOL> {
        Ok(true.into())
    }
}

pub struct Reader {
    provider: IRawElementProviderSimple,
    text: Shared,
    last: String,
}

impl Reader {
    pub fn new(window: HWND) -> Self {
        let text = Shared::default();
        let provider = SearchBox { window: window.0 as isize, text: text.clone() }.into();
        Self { provider, text, last: String::new() }
    }

    /// Answer to `WM_GETOBJECT`.
    pub fn object(&self, window: HWND, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { UiaReturnRawElementProvider(window, w, l, &self.provider) }
    }

    pub fn update(&mut self, typed: &str, picked: String) {
        if !unsafe { UiaClientsAreListening() }.as_bool() {
            return;
        }
        if let Ok(mut text) = self.text.lock() {
            if *text != typed {
                *text = typed.into();
            }
        }
        if picked != self.last && !picked.is_empty() {
            let _ = unsafe {
                UiaRaiseNotificationEvent(
                    &self.provider,
                    NotificationKind_ItemAdded,
                    NotificationProcessing_MostRecent,
                    &BSTR::from(picked.as_str()),
                    &BSTR::from("picked"),
                )
            };
        }
        self.last = picked;
    }

    pub fn forget(&mut self) {
        self.last.clear();
        if let Ok(mut text) = self.text.lock() {
            text.clear();
        }
    }
}
