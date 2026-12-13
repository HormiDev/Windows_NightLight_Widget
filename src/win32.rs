use std::io;

use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, SetWindowTextW};

pub const ICON_RESOURCE: usize = 101;

/// Convierte texto dinámico en una cadena UTF-16 terminada en cero para Win32.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Envía un mensaje síncrono a una ventana propia y devuelve su respuesta.
pub fn send(window: HWND, message: u32, first: WPARAM, second: LPARAM) -> isize {
    unsafe { SendMessageW(window, message, first, second) }
}

/// Cambia el texto de un control perteneciente al hilo de interfaz.
pub fn set_text(window: HWND, text: &str) {
    unsafe { SetWindowTextW(window, wide(text).as_ptr()) };
}

/// Devuelve un error con el nombre de la operación Win32 que falló.
pub fn last_error(operation: &'static str) -> io::Error {
    io::Error::other(format!("{operation} ({})", io::Error::last_os_error()))
}
