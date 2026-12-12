//! Windows' own toasts (WinRT `ToastNotification`), shown under omnia's app id.
//!
//! A toast's clicks and buttons reach omnia two ways: the toast object's `Activated` event while omnia runs (each
//! shown toast is kept until it's used, so its handlers stay alive), and omnia's COM activator class
//! ([`ACTIVATOR_CLSID`], registered under the app id as its `CustomActivator`), which Windows calls in the running
//! omnia or starts omnia for (`omnia.exe -ToastActivated`) when it isn't running. Both carry the toast's arguments;
//! `dispatch` acts on each once.

use std::sync::{LazyLock, Mutex};

use anyhow::{Context, Result};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::{IPropertyValue, TypedEventHandler};
use windows::UI::Notifications::{
    ToastActivatedEventArgs, ToastFailedEventArgs, ToastNotification, ToastNotificationManager,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegGetValueW, RegSetValueExW,
};
use windows::Win32::Foundation::{CLASS_E_NOAGGREGATION, E_POINTER};
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoInitializeEx, CoRegisterClassObject, IClassFactory,
    IClassFactory_Impl, REGCLS_MULTIPLEUSE,
};
use windows::Win32::UI::Notifications::{
    INotificationActivationCallback, INotificationActivationCallback_Impl, NOTIFICATION_USER_INPUT_DATA,
};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::core::{BOOL, GUID, HSTRING, IInspectable, IUnknown, Interface, PCWSTR, Ref, implement};

use super::bounded::Bounded;
use super::{APP_ID, TOAST_ACTIVATED, ToastSpec, dispatch, toast_xml};

/// omnia's toast activator class. Never change it: toasts already shown name it.
const ACTIVATOR_CLSID: GUID = GUID::from_u128(0x38e18f5f_daf9_437d_b7b1_e14658ef17fe);

/// How many shown toasts are kept for their handlers. Toasts the user never touched would pile up over a long run, so
/// past this the oldest are let go (they can still be clicked: the COM activator hears it).
const MAX_SHOWN: usize = 200;

/// Shown toasts by tag (see [`short_id`]), kept alive for their event handlers.
static SHOWN: LazyLock<Mutex<Bounded<String, ToastNotification>>> = LazyLock::new(|| Mutex::new(Bounded::new(MAX_SHOWN)));

pub fn init() {
    if let Err(e) = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_ID)) } {
        tracing::warn!("Couldn't set the app id: {e}");
    }
}

pub fn register(display_name: &str, icon: Option<&std::path::Path>) {
    let clsid = format!("{{{ACTIVATOR_CLSID:?}}}");
    let mut values = vec![("DisplayName", display_name.to_owned()), ("CustomActivator", clsid.clone())];
    if let Some(icon) = icon {
        values.push(("IconUri", icon.display().to_string()));
    }
    set_values(&format!(r"Software\Classes\AppUserModelId\{APP_ID}"), &values);
    // The activator: this executable, as a local COM server (written on every start, so it follows the install).
    match std::env::current_exe() {
        Ok(exe) => set_values(
            &format!(r"Software\Classes\CLSID\{clsid}\LocalServer32"),
            &[("", format!("\"{}\" {TOAST_ACTIVATED}", exe.display()))],
        ),
        Err(e) => tracing::warn!("No toast activator (where is omnia?): {e}"),
    }
}

/// Sets string `values` under `HKCU\<path>`, making the key if needed ("" is the key's default value).
fn set_values(path: &str, values: &[(&str, String)]) {
    let mut key = HKEY::default();
    let created = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
    };
    if created.is_err() {
        tracing::warn!("Couldn't write {path}: {created:?}");
        return;
    }
    for (name, value) in values {
        // REG_SZ: UTF-16 with its terminating zero, as bytes.
        let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes: Vec<u8> = wide.iter().flat_map(|c| c.to_le_bytes()).collect();
        let wide_name = HSTRING::from(*name);
        let name_ptr = if name.is_empty() { PCWSTR::null() } else { PCWSTR(wide_name.as_ptr()) };
        let result = unsafe { RegSetValueExW(key, name_ptr, None, REG_SZ, Some(&bytes)) };
        if result.is_err() {
            tracing::warn!("Couldn't set {path}\\{name:?}: {result:?}");
        }
    }
    unsafe {
        let _ = RegCloseKey(key);
    }
}

/// The toast activator's class object, which makes [`Activator`]s.
#[implement(IClassFactory)]
struct ActivatorFactory;

impl IClassFactory_Impl for ActivatorFactory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        object: *mut *mut core::ffi::c_void,
    ) -> windows::core::Result<()> {
        // COM's rules: no out pointer is E_POINTER; otherwise it's set to null before any failure.
        if object.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: checked non-null above; the caller gives a pointer it owns for the interface.
        unsafe { *object = std::ptr::null_mut() };
        if iid.is_null() {
            return Err(E_POINTER.into());
        }
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let activator: INotificationActivationCallback = Activator.into();
        // SAFETY: both pointers were checked non-null; `query` writes the interface (or null) through `object`.
        unsafe { activator.query(iid, object).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> windows::core::Result<()> {
        Ok(())
    }
}

/// What Windows calls when a toast is used: its arguments and the reply box's text.
#[implement(INotificationActivationCallback)]
struct Activator;

impl INotificationActivationCallback_Impl for Activator_Impl {
    fn Activate(
        &self,
        _app_id: &PCWSTR,
        arguments: &PCWSTR,
        data: *const NOTIFICATION_USER_INPUT_DATA,
        count: u32,
    ) -> windows::core::Result<()> {
        let read = |text: PCWSTR| if text.is_null() { String::new() } else { unsafe { text.to_string() }.unwrap_or_default() };
        let arguments = read(*arguments);
        let inputs = if data.is_null() { &[][..] } else { unsafe { std::slice::from_raw_parts(data, count as usize) } };
        let reply = inputs.iter().find(|input| read(input.Key) == "reply").map(|input| read(input.Value));
        dispatch(&arguments, reply);
        Ok(())
    }
}

pub fn listen_for_activations() {
    unsafe {
        // Already set up by the window in most cases (S_FALSE); a thread in the other apartment can't change.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let factory: IClassFactory = ActivatorFactory.into();
        match CoRegisterClassObject(&ACTIVATOR_CLSID, &factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE) {
            // The registration lasts as long as the process; the factory is kept alive by COM.
            Ok(_cookie) => {}
            Err(e) => tracing::warn!("Toasts used after omnia restarts won't reach it: {e}"),
        }
    }
}

/// Windows' build number (`CurrentBuildNumber`, 22000 and up is Windows 11), if it can be read.
pub fn build_number() -> Option<u32> {
    let mut buffer = [0u16; 32];
    let mut size = (buffer.len() * 2) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
            &HSTRING::from("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if result.is_err() {
        return None;
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..len]).trim().parse().ok()
}

/// Windows allows tags and groups of at most 64 characters; Matrix ids can be longer.
fn short_id(id: &str) -> String {
    // FNV-1a: stable across runs, unlike std's hasher.
    let hash = id.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
    format!("{hash:016x}")
}

pub fn show(spec: ToastSpec) -> Result<()> {
    let document = XmlDocument::new()?;
    document.LoadXml(&HSTRING::from(toast_xml(&spec))).context("reading the toast's XML")?;
    let toast = ToastNotification::CreateToastNotification(&document)?;
    let tag = short_id(&spec.tag);
    toast.SetTag(&HSTRING::from(&tag))?;
    toast.SetGroup(&HSTRING::from(short_id(&spec.group)))?;

    let activated_tag = tag.clone();
    toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, args| {
        SHOWN.lock().unwrap_or_else(|e| e.into_inner()).remove(&activated_tag);
        let Some(args) = args.as_ref().and_then(|a| a.cast::<ToastActivatedEventArgs>().ok()) else { return Ok(()) };
        let arguments = args.Arguments().map(|a| a.to_string_lossy()).unwrap_or_default();
        let reply = args
            .UserInput()
            .and_then(|input| input.Lookup(&HSTRING::from("reply")))
            .and_then(|value| value.cast::<IPropertyValue>())
            .and_then(|value| value.GetString())
            .map(|text| text.to_string_lossy())
            .ok();
        dispatch(&arguments, reply);
        Ok(())
    }))?;
    let failed_tag = tag.clone();
    toast.Failed(&TypedEventHandler::<ToastNotification, ToastFailedEventArgs>::new(move |_, args| {
        SHOWN.lock().unwrap_or_else(|e| e.into_inner()).remove(&failed_tag);
        let code = args.as_ref().and_then(|a| a.ErrorCode().ok()).map(|c| c.0).unwrap_or_default();
        tracing::warn!("A toast failed: {code:#x}");
        Ok(())
    }))?;

    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))
        .context("getting the toast notifier (is omnia installed?)")?;
    // Only the oldest are let go past the limit, so the toasts just shown keep their handlers.
    let let_go = SHOWN.lock().unwrap_or_else(|e| e.into_inner()).insert(tag, toast.clone());
    drop(let_go);
    notifier.Show(&toast).context("showing the toast")?;
    Ok(())
}

pub fn clear_group(group: &str) {
    let result = ToastNotificationManager::History()
        .and_then(|history| history.RemoveGroupWithId(&HSTRING::from(short_id(group)), &HSTRING::from(APP_ID)));
    if let Err(e) = result {
        tracing::debug!("Couldn't take down a chat's toasts: {e}");
    }
}
