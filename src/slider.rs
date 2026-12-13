use std::io;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::UI::Controls::{
    TB_THUMBTRACK, TBM_GETCHANNELRECT, TBM_GETRANGEMAX, TBM_GETTHUMBRECT, TBM_SETPOS,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetParent, WM_HSCROLL, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_NCDESTROY,
};

use crate::panel::TBM_GETPOS;
use crate::win32::{last_error, send};

const TRACK_CLICK_SUBCLASS: usize = 1;

/// Añade el salto por clic al deslizador, manteniendo el arrastre y teclado nativos.
pub fn enable_track_clicks(slider: HWND) -> io::Result<()> {
    if unsafe { SetWindowSubclass(slider, Some(slider_proc), TRACK_CLICK_SUBCLASS, 0) } == 0 {
        return Err(last_error("No se pudo configurar el clic en el deslizador"));
    }
    Ok(())
}

/// Coloca el cursor al pulsar la pista y entrega la pulsación al control para iniciar el arrastre.
unsafe extern "system" fn slider_proc(
    slider: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if message == WM_NCDESTROY {
        unsafe { RemoveWindowSubclass(slider, Some(slider_proc), id) };
    }
    let lparam = if matches!(message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK)
        && unsafe { IsWindowEnabled(slider) } != 0
    {
        jump_to_click(slider, lparam)
    } else {
        lparam
    };
    unsafe { DefSubclassProc(slider, message, wparam, lparam) }
}

/// Convierte el clic a una posición de la escala y devuelve las coordenadas del cursor nativo.
fn jump_to_click(slider: HWND, coords: LPARAM) -> LPARAM {
    let click = POINT {
        x: coords as i16 as i32,
        y: (coords >> 16) as i16 as i32,
    };
    let mut thumb = RECT::default();
    send(
        slider,
        TBM_GETTHUMBRECT,
        0,
        (&mut thumb as *mut RECT) as LPARAM,
    );
    if (thumb.left..thumb.right).contains(&click.x) && (thumb.top..thumb.bottom).contains(&click.y)
    {
        return coords;
    }

    let mut channel = RECT::default();
    send(
        slider,
        TBM_GETCHANNELRECT,
        0,
        (&mut channel as *mut RECT) as LPARAM,
    );
    let width = thumb.right - thumb.left;
    let start = channel.left + width / 2;
    let travel = channel.right - channel.left - width;
    if travel <= 0 {
        return coords;
    }
    let maximum = send(slider, TBM_GETRANGEMAX, 0, 0);
    let offset = (click.x - start).clamp(0, travel) as isize;
    let position = (offset * maximum + travel as isize / 2) / travel as isize;
    if send(slider, TBM_GETPOS, 0, 0) != position {
        send(slider, TBM_SETPOS, 1, position);
        let parent = unsafe { GetParent(slider) };
        send(
            parent,
            WM_HSCROLL,
            (position as usize) << 16 | TB_THUMBTRACK as usize,
            slider as LPARAM,
        );
        send(
            slider,
            TBM_GETTHUMBRECT,
            0,
            (&mut thumb as *mut RECT) as LPARAM,
        );
    }

    // El control recibe la pulsación sobre el cursor que acaba de moverse.
    let x = (thumb.left + thumb.right) / 2;
    let y = (thumb.top + thumb.bottom) / 2;
    (y as u16 as LPARAM) << 16 | x as u16 as LPARAM
}
