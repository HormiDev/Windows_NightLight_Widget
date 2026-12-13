use std::{mem, ptr};

use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE, HWND};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::Win32::System::SystemInformation::{GetVersionExW, OSVERSIONINFOW};
use windows_sys::w;

use crate::appearance::SystemTheme;

type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
type AllowDarkModeForWindow = unsafe extern "system" fn(HWND, bool) -> bool;
type FlushMenuThemes = unsafe extern "system" fn();

const DEFAULT: i32 = 0;
const FORCE_DARK: i32 = 2;
const FORCE_LIGHT: i32 = 3;
const ALLOW_DARK_WINDOW_ORDINAL: usize = 133;
const SET_APP_MODE_ORDINAL: usize = 135;
const FLUSH_MENUS_ORDINAL: usize = 136;

pub struct MenuTheme {
    module: HMODULE,
    set_mode: SetPreferredAppMode,
    allow_dark: AllowDarkModeForWindow,
    flush: FlushMenuThemes,
}
type OrdinalProc = unsafe extern "system" fn() -> isize;

impl MenuTheme {
    /// Carga las funciones opcionales de tema de menú disponibles desde Windows 10 1903.
    pub fn load() -> Option<Self> {
        let mut version = OSVERSIONINFOW {
            dwOSVersionInfoSize: mem::size_of::<OSVERSIONINFOW>() as u32,
            ..Default::default()
        };
        if unsafe { GetVersionExW(&mut version) } == 0 || version.dwBuildNumber < 18362 {
            return None;
        }
        unsafe {
            // uxtheme expone estos puntos de entrada por ordinal, sin importarlos al iniciar.
            let module = LoadLibraryExW(
                w!("uxtheme.dll"),
                ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if module.is_null() {
                return None;
            }
            let set_mode = GetProcAddress(module, SET_APP_MODE_ORDINAL as *const u8);
            let allow_dark = GetProcAddress(module, ALLOW_DARK_WINDOW_ORDINAL as *const u8);
            let flush = GetProcAddress(module, FLUSH_MENUS_ORDINAL as *const u8);
            match (set_mode, allow_dark, flush) {
                (Some(set_mode), Some(allow_dark), Some(flush)) => Some(Self {
                    module,
                    set_mode: mem::transmute::<OrdinalProc, SetPreferredAppMode>(set_mode),
                    allow_dark: mem::transmute::<OrdinalProc, AllowDarkModeForWindow>(allow_dark),
                    flush: mem::transmute::<OrdinalProc, FlushMenuThemes>(flush),
                }),
                _ => {
                    FreeLibrary(module);
                    None
                }
            }
        }
    }

    /// Aplica el tema indicado al menú nativo del propietario sin modificar Windows.
    pub fn apply(&self, owner: HWND, theme: SystemTheme) {
        let mode = match theme {
            SystemTheme::Light => FORCE_LIGHT,
            SystemTheme::Dark => FORCE_DARK,
            SystemTheme::HighContrast => DEFAULT,
        };
        unsafe {
            (self.set_mode)(mode);
            (self.allow_dark)(owner, mode == FORCE_DARK);
            (self.flush)();
        }
    }
}

impl Drop for MenuTheme {
    /// Libera la referencia a uxtheme al destruir la bandeja.
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.module) };
    }
}
