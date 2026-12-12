//! Salidas de audio: cuáles hay, cuál es la de por defecto, cambiarla y su volumen (para la tarjeta de
//! la isla). Cambiar la salida por defecto no tiene API pública: se usa la misma interfaz (no documentada,
//! estable desde Windows 7) que usan el propio Windows y herramientas como EarTrumpet o SoundSwitch.

use super::*;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::STGM_READ;

/// Una salida: id del dispositivo, nombre y si es la de por defecto.
#[derive(Clone, PartialEq, Debug)]
pub struct Output { pub id: String, pub name: String, pub default: bool }

/// Icono de cada salida según su nombre (auriculares, pantalla o altavoces).
pub fn glyph(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if ["auricular", "headphone", "headset", "airpods", "buds", "cascos"].iter().any(|k| n.contains(k)) { "\u{E7F6}" }
    else if ["hdmi", "display", "monitor", "pantalla", "tv", "nvidia", "amd high definition"].iter().any(|k| n.contains(k)) { "\u{E7F4}" }
    else { "\u{E7F5}" }
}

pub fn outputs() -> Vec<Output> {
    if sys::demo() {
        return vec![
            Output { id: "a".into(), name: "Altavoces (Realtek Audio)".into(), default: false },
            Output { id: "b".into(), name: "Auriculares (Sony WH-1000XM5)".into(), default: true },
            Output { id: "c".into(), name: "LG ULTRAGEAR (NVIDIA High Definition Audio)".into(), default: false },
        ];
    }
    let mut out = Vec::new();
    unsafe {
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return out };
        let def = en.GetDefaultAudioEndpoint(eRender, eConsole).ok().and_then(|d| d.GetId().ok()).map(|p| { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s }).unwrap_or_default();
        let Ok(col) = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else { return out };
        for i in 0..col.GetCount().unwrap_or(0) {
            let Ok(d) = col.Item(i) else { continue };
            let Ok(p) = d.GetId() else { continue };
            let id = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as _));
            let name = d.OpenPropertyStore(STGM_READ).ok().and_then(|ps| ps.GetValue(&PKEY_Device_FriendlyName).ok()).map(|v| v.to_string()).unwrap_or_default();
            out.push(Output { default: id == def, id, name });
        }
    }
    out
}

/// Hace de `id` la salida por defecto (para todo: multimedia, consola y comunicaciones).
pub fn set_default(id: &str) {
    if sys::demo() { return; }
    use windows::core::{Interface, GUID, IUnknown};
    // CLSID_PolicyConfigClient e IID_IPolicyConfig (Windows 7 en adelante)
    const CLSID: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    unsafe {
        let Ok(unk) = CoCreateInstance::<_, IUnknown>(&CLSID, None, CLSCTX_ALL) else { return };
        let mut pc: *mut core::ffi::c_void = std::ptr::null_mut();
        if unk.query(&IID, &mut pc).is_err() || pc.is_null() { return; }
        // SetDefaultEndpoint es el método 11 de la interfaz (tras los 3 de IUnknown): posición 13 de la tabla
        type SetDefault = unsafe extern "system" fn(*mut core::ffi::c_void, PCWSTR, ERole) -> windows::core::HRESULT;
        type Release = unsafe extern "system" fn(*mut core::ffi::c_void) -> u32;
        let vt = *(pc as *const *const usize);
        let set: SetDefault = std::mem::transmute(*vt.add(13));
        let w = HSTRING::from(id);
        for role in [eConsole, eMultimedia, eCommunications] { let _ = set(pc, PCWSTR(w.as_ptr()), role); }
        let rel: Release = std::mem::transmute(*vt.add(2));
        rel(pc);
    }
}

fn endpoint() -> Option<IAudioEndpointVolume> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?.Activate(CLSCTX_ALL, None).ok()
    }
}

/// Volumen (0..1) y silencio de la salida por defecto.
pub fn volume() -> (f32, bool) {
    if sys::demo() { return (0.62, false); }
    endpoint().map(|v| unsafe { (v.GetMasterVolumeLevelScalar().unwrap_or(0.0), v.GetMute().map(|b| b.as_bool()).unwrap_or(false)) }).unwrap_or((0.0, false))
}

pub fn set_volume(x: f32) {
    if let Some(v) = endpoint() { unsafe { let _ = v.SetMasterVolumeLevelScalar(x.clamp(0.0, 1.0), std::ptr::null()); if x > 0.0 { let _ = v.SetMute(false, std::ptr::null()); } } }
}

pub fn toggle_mute() {
    if let Some(v) = endpoint() { unsafe { let m = v.GetMute().map(|b| b.as_bool()).unwrap_or(false); let _ = v.SetMute(!m, std::ptr::null()); } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iconos_de_las_salidas() {
        assert_eq!(glyph("Auriculares (Sony WH-1000XM5)"), "\u{E7F6}");
        assert_eq!(glyph("Headset Earphone (AirPods)"), "\u{E7F6}");
        assert_eq!(glyph("LG ULTRAGEAR (NVIDIA High Definition Audio)"), "\u{E7F4}");
        assert_eq!(glyph("Altavoces (Realtek(R) Audio)"), "\u{E7F5}");
    }
}

// ---------------------------------------------------------------- salida de cada app
// Windows deja elegir la salida de cada app (Configuración → Sonido → Mezclador de volumen) con una interfaz
// interna, `IAudioPolicyConfigFactory` de «Windows.Media.Internal.AudioPolicyConfig`, la misma que usa EarTrumpet.
// Su IID cambió en Windows 10 21H2 (build 19044); antes era otro. Lo que se elige se guarda por ejecutable.
const RENDER_PRE: &str = r"\\?\SWD#MMDEVAPI#";
const RENDER_POST: &str = "#{e6327cad-dcec-4949-ae8a-991e976a79d2}";

/// «{0.0.0.00000000}.{guid}» ⇄ la forma larga que usa esa interfaz.
pub fn id_largo(id: &str) -> String { format!("{RENDER_PRE}{id}{RENDER_POST}") }
pub fn id_corto(s: &str) -> String { s.strip_prefix(RENDER_PRE).unwrap_or(s).strip_suffix(RENDER_POST).unwrap_or(s.strip_prefix(RENDER_PRE).unwrap_or(s)).to_string() }

fn policy() -> Option<windows::core::IUnknown> {
    use windows::core::{GUID, IUnknown, Interface};
    let build: u32 = crate::deskv3::reg_sz(windows::Win32::System::Registry::HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").and_then(|b| b.parse().ok()).unwrap_or(0);
    let iid = if build >= 19044 { GUID::from_u128(0xab3d4648_e242_459f_b02f_541c70306324) } else { GUID::from_u128(0x2a59116d_6c4f_45e0_a74f_707e3fef9258) };
    unsafe {
        let name = HSTRING::from("Windows.Media.Internal.AudioPolicyConfig");
        let unk: IUnknown = windows::Win32::System::WinRT::RoGetActivationFactory(&name).ok()?;
        let mut p: *mut core::ffi::c_void = std::ptr::null_mut();
        if unk.query(&iid, &mut p).is_err() || p.is_null() { return None; }
        Some(IUnknown::from_raw(p))
    }
}

/// Salida elegida para el proceso `pid` (id corto), o `None` si usa la predeterminada.
/// Último error de la interfaz (para la autoprueba).
static ULTIMO_HR: std::sync::Mutex<i32> = std::sync::Mutex::new(0);

pub fn de_app(pid: u32) -> Option<String> {
    use windows::core::Interface;
    let f = policy()?;
    unsafe {
        // GetPersistedDefaultAudioEndpoint: método 26 de la tabla (tras los 6 de IInspectable)
        type Get = unsafe extern "system" fn(*mut core::ffi::c_void, u32, EDataFlow, ERole, *mut *mut core::ffi::c_void) -> windows::core::HRESULT;
        let vt = *(f.as_raw() as *const *const usize);
        let get: Get = std::mem::transmute(*vt.add(26));
        let mut h: *mut core::ffi::c_void = std::ptr::null_mut();
        let hr = get(f.as_raw(), pid, eRender, eMultimedia, &mut h);
        if hr.is_err() { *ULTIMO_HR.lock().unwrap() = hr.0; }
        if hr.is_err() || h.is_null() { return None; }
        let s: HSTRING = std::mem::transmute(h);
        let s = s.to_string();
        (!s.is_empty()).then(|| id_corto(&s))
    }
}

/// Manda el sonido de los procesos `pids` a la salida `id` (`None`: la predeterminada).
pub fn poner_a_app(pids: &[u32], id: Option<&str>) -> bool {
    use windows::core::Interface;
    if sys::demo() { return true; }
    let Some(f) = policy() else { return false };
    let mut ok = true;
    unsafe {
        // SetPersistedDefaultAudioEndpoint: método 25
        type Set = unsafe extern "system" fn(*mut core::ffi::c_void, u32, EDataFlow, ERole, *mut core::ffi::c_void) -> windows::core::HRESULT;
        let vt = *(f.as_raw() as *const *const usize);
        let set: Set = std::mem::transmute(*vt.add(25));
        let h = id.map(|i| HSTRING::from(id_largo(i)));
        let raw = h.as_ref().map(|h| std::mem::transmute_copy::<HSTRING, *mut core::ffi::c_void>(h)).unwrap_or(std::ptr::null_mut());
        for &pid in pids {
            for role in [eMultimedia, eConsole] { let hr = set(f.as_raw(), pid, eRender, role, raw); if hr.is_err() { *ULTIMO_HR.lock().unwrap() = hr.0; } ok &= hr.is_ok(); }
        }
    }
    ok
}

#[cfg(test)]
mod tests_salida {
    #[test]
    fn el_id_de_la_salida_va_y_vuelve() {
        let id = "{0.0.0.00000000}.{11111111-2222-3333-4444-555555555555}";
        assert_eq!(super::id_corto(&super::id_largo(id)), id);
        assert_eq!(super::id_corto(id), id);
    }
}

/// `MACBAR_SALIDATEST=<pid>`: lee la salida del proceso, la pone en la predeterminada, la vuelve a leer y la
/// deja como estaba. Escribe el resultado en `%TEMP%\glassbar_salida.txt`. Úsalo con un proceso de prueba.
pub fn prueba_salida(pid: u32) {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let mut log = String::new();
    if pid == 0 {
        // Solo lectura: la salida de cada proceso con sesiÃ³n de audio
        unsafe {
            use windows::core::Interface;
            if let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) {
                if let Ok(mgr) = en.GetDefaultAudioEndpoint(eRender, eConsole).and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)) {
                    if let Ok(list) = mgr.GetSessionEnumerator() {
                        for i in 0..list.GetCount().unwrap_or(0) {
                            let Ok(c2) = list.GetSession(i).and_then(|c| c.cast::<IAudioSessionControl2>()) else { continue };
                            let p = c2.GetProcessId().unwrap_or(0);
                            *ULTIMO_HR.lock().unwrap() = 0;
                            let r = de_app(p);
                            log += &format!("pid {p}: {} hr={:#x}\n", r.is_some(), *ULTIMO_HR.lock().unwrap());
                        }
                    }
                }
            }
        }
        let _ = std::fs::write(std::env::temp_dir().join("glassbar_salida.txt"), log);
        return;
    }
    log += &format!("interfaz: {}\n", policy().is_some());
    let antes = de_app(pid);
    log += &format!("antes: {antes:?} hr={:#x}\n", *ULTIMO_HR.lock().unwrap());
    let def = outputs().into_iter().find(|o| o.default).map(|o| o.id);
    log += &format!("predeterminada: {}\n", def.is_some());
    if let Some(d) = &def {
        let set = std::env::var("MACBAR_DEMO").is_err() && poner_a_app(&[pid], Some(d));
        log += &format!("poner: {set} hr={:#x}\n", *ULTIMO_HR.lock().unwrap());
        log += &format!("leida: {}\n", de_app(pid).as_deref() == Some(d.as_str()));
        poner_a_app(&[pid], antes.as_deref());
        log += &format!("despues: {:?}\n", de_app(pid));
    }
    let _ = std::fs::write(std::env::temp_dir().join("glassbar_salida.txt"), log);
}
