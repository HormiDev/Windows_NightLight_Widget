#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod appearance;
mod menu_theme;
mod night_light;
mod panel;
mod slider;
mod tray;
mod win32;

use std::io;
use std::ptr;

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows_sys::w;

use win32::{last_error, wide};

const APP_NAME: &str = "Windows NightLight Widget";

/// Abre el widget. Al iniciar sesión deja la instancia en la bandeja.
fn main() {
    let startup = std::env::args_os().skip(1).any(|arg| arg == "--startup");
    let result = acquire_instance().and_then(|instance| match instance {
        Some(_instance) => app::run(startup),
        None if !startup => {
            tray::reopen_existing();
            Ok(())
        }
        None => Ok(()),
    });
    if let Err(error) = result {
        unsafe {
            MessageBoxW(
                ptr::null_mut(),
                wide(&error.to_string()).as_ptr(),
                wide(APP_NAME).as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

struct Instance(HANDLE);

/// Devuelve el identificador de instancia compartido con las versiones anteriores.
fn acquire_instance() -> io::Result<Option<Instance>> {
    let handle = unsafe { CreateMutexW(ptr::null(), 0, w!("Local\\LuzNocturna.Instance")) };
    let error = unsafe { GetLastError() };
    if handle.is_null() {
        return Err(last_error("No se pudo iniciar Windows NightLight Widget"));
    }
    let instance = Instance(handle);
    if error == ERROR_ALREADY_EXISTS {
        return Ok(None);
    }
    Ok(Some(instance))
}

impl Drop for Instance {
    /// Libera el identificador para que la aplicación pueda abrirse de nuevo.
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}
