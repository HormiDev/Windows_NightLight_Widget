use std::{cell::Cell, mem, ptr};

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, IsWindowEnabled};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::{core::PCWSTR, w};

use crate::panel::{
    MOON_BUTTON_ID, MOON_ICON_SIZE, SETTINGS_BUTTON_ID, SLIDER_ID, STATUS_ID, scale,
};
use crate::win32::send;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Palette {
    surface: COLORREF,
    text: COLORREF,
    secondary: COLORREF,
    track: COLORREF,
    accent: COLORREF,
}

thread_local! {
    static COLORS: Cell<Palette> = Cell::new(system_palette());
}

/// Lee un DWORD de personalización del usuario o devuelve None si falta.
fn preference(path: PCWSTR, name: PCWSTR) -> Option<u32> {
    let mut value = 0u32;
    let mut size = mem::size_of_val(&value) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            path,
            name,
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    (result == 0).then_some(value)
}

#[derive(Clone, Copy)]
pub enum SystemTheme {
    Light,
    Dark,
    HighContrast,
}

/// Lee el tema de la barra de tareas y da prioridad al alto contraste.
pub fn system_theme() -> SystemTheme {
    let mut hc = HIGHCONTRASTW {
        cbSize: mem::size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    if unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            (&mut hc as *mut HIGHCONTRASTW).cast(),
            0,
        )
    } != 0
        && hc.dwFlags & HCF_HIGHCONTRASTON != 0
    {
        return SystemTheme::HighContrast;
    }
    let light = preference(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        w!("SystemUsesLightTheme"),
    )
    .unwrap_or(1)
        != 0;
    if light {
        SystemTheme::Light
    } else {
        SystemTheme::Dark
    }
}

/// Devuelve los colores del panel a partir del tema de Windows.
fn system_palette() -> Palette {
    let light = match system_theme() {
        SystemTheme::Light => true,
        SystemTheme::Dark => false,
        SystemTheme::HighContrast => unsafe {
            return Palette {
                surface: GetSysColor(COLOR_WINDOW),
                text: GetSysColor(COLOR_WINDOWTEXT),
                secondary: GetSysColor(COLOR_WINDOWTEXT),
                track: GetSysColor(COLOR_GRAYTEXT),
                accent: GetSysColor(COLOR_HIGHLIGHT),
            };
        },
    };
    let accent = preference(w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor"))
        .unwrap_or_else(|| unsafe { GetSysColor(COLOR_HIGHLIGHT) })
        & 0x00ff_ffff;
    palette_for_mode(light, accent)
}

/// Construye la paleta clara u oscura con un acento legible sobre el fondo elegido.
fn palette_for_mode(light: bool, accent: COLORREF) -> Palette {
    let (surface, text, secondary, track) = if light {
        (0xf3f3f3, 0x181818, 0x4c4c4c, 0x797979)
    } else {
        (0x252525, 0xffffff, 0xcecece, 0x909090)
    };
    let brightness = ((accent & 255) * 30 + ((accent >> 8) & 255) * 59 + (accent >> 16) * 11) / 100;
    let accent = match (light, brightness) {
        (true, 166..) => (accent >> 1) & 0x7f7f7f,
        (false, 0..=88) => ((accent >> 1) & 0x7f7f7f) + 0x808080,
        _ => accent,
    };
    Palette {
        surface,
        text,
        secondary,
        track,
        accent,
    }
}

/// Actualiza los colores del panel indicado y repinta sus controles cuando cambian.
pub fn refresh(window: HWND) {
    let colors = system_palette();
    if COLORS.replace(colors) != colors {
        unsafe {
            RedrawWindow(
                window,
                ptr::null(),
                ptr::null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
            )
        };
    }
}

/// Prepara el pincel del contexto para el color indicado y devuelve su identificador.
fn brush(dc: HDC, color: COLORREF) -> HBRUSH {
    unsafe {
        SetDCBrushColor(dc, color);
        GetStockObject(DC_BRUSH)
    }
}

/// Dibuja la pista y el cursor nativos con un aro local cuando Windows muestra el foco.
fn draw_slider(draw: &NMCUSTOMDRAW, colors: Palette) -> LRESULT {
    if draw.dwDrawStage != CDDS_PREPAINT {
        return CDRF_DODEFAULT as LRESULT;
    }
    let slider = draw.hdr.hwndFrom;
    let dc = draw.hdc;
    let dpi = unsafe { GetDpiForWindow(slider) };
    let mut area = RECT::default();
    let mut thumb = RECT::default();
    let mut channel = RECT::default();
    unsafe { GetClientRect(slider, &mut area) };
    send(
        slider,
        TBM_GETTHUMBRECT,
        0,
        (&mut thumb as *mut RECT) as isize,
    );
    send(
        slider,
        TBM_GETCHANNELRECT,
        0,
        (&mut channel as *mut RECT) as isize,
    );
    let x = (thumb.left + thumb.right) / 2;
    let y = (thumb.top + thumb.bottom) / 2;
    let accent = if unsafe { IsWindowEnabled(slider) } != 0 {
        colors.accent
    } else {
        colors.track
    };
    let track = RECT {
        left: channel.left,
        top: y - scale(2, dpi),
        right: channel.right,
        bottom: y + scale(2, dpi),
    };
    let focused = unsafe { GetFocus() == slider }
        && send(slider, WM_QUERYUISTATE, 0, 0) as u32 & UISF_HIDEFOCUS == 0;
    let radius = ((thumb.right - thumb.left) / 2).min(scale(7, dpi));
    unsafe {
        FillRect(dc, &area, brush(dc, colors.surface));
        FillRect(dc, &track, brush(dc, colors.track));
        FillRect(dc, &RECT { right: x, ..track }, brush(dc, accent));
        let old_brush = SelectObject(dc, brush(dc, accent));
        let old_pen = SelectObject(dc, GetStockObject(NULL_PEN));
        if focused {
            let step = scale(1, dpi).max(1);
            let room = x.min(area.right - 1 - x).min(y).min(area.bottom - 1 - y);
            let ring = (radius + 2 * step).min(room);
            SetDCBrushColor(dc, colors.text);
            Ellipse(dc, x - ring, y - ring, x + ring + 1, y + ring + 1);
            let gap = (ring - step).max(radius);
            SetDCBrushColor(dc, colors.surface);
            Ellipse(dc, x - gap, y - gap, x + gap + 1, y + gap + 1);
            SetDCBrushColor(dc, accent);
        }
        Ellipse(dc, x - radius, y - radius, x + radius + 1, y + radius + 1);
        SelectObject(dc, old_pen);
        SelectObject(dc, old_brush);
    }
    CDRF_SKIPDEFAULT as LRESULT
}

/// Dibuja el icono del panel y lo tacha cuando Windows tiene apagado el filtro.
fn draw_moon(item: &DRAWITEMSTRUCT, active: bool, bg: COLORREF, fg: COLORREF) {
    let dc = item.hDC;
    let rect = item.rcItem;
    let x = (rect.left + rect.right) / 2;
    let y = (rect.top + rect.bottom) / 2;
    let size = scale(MOON_ICON_SIZE, unsafe { GetDpiForWindow(item.hwndItem) });
    let panel = unsafe { GetParent(item.hwndItem) };
    let icon = send(panel, WM_GETICON, ICON_SMALL as usize, 0) as HICON;
    unsafe {
        DrawIconEx(
            dc,
            x - size / 2,
            y - size / 2,
            icon,
            size,
            size,
            0,
            ptr::null_mut(),
            DI_NORMAL,
        );
        if !active {
            let radius = size / 2;
            let pen = SelectObject(dc, GetStockObject(DC_PEN));
            for (shift, color) in [(0, bg), (1, fg)] {
                SetDCPenColor(dc, color);
                MoveToEx(dc, x - radius, y + radius + shift, ptr::null_mut());
                LineTo(dc, x + radius, y - radius + shift);
            }
            SelectObject(dc, pen);
        }
    }
}

/// Dibuja Ajustes o el botón de encendido con su estado de foco y pulsación.
fn draw_button(item: &DRAWITEMSTRUCT, colors: Palette) {
    let dc = item.hDC;
    let mut rect = item.rcItem;
    let pressed = item.itemState & ODS_SELECTED != 0;
    let moon = item.CtlID as usize == MOON_BUTTON_ID;
    let active = moon && unsafe { GetWindowLongPtrW(item.hwndItem, GWLP_USERDATA) } != 0;
    let (bg, fg) = if pressed {
        (colors.text, colors.surface)
    } else if item.itemState & ODS_DISABLED != 0 {
        (colors.surface, colors.track)
    } else {
        (colors.surface, colors.text)
    };
    unsafe {
        FillRect(dc, &rect, brush(dc, bg));
        if moon {
            draw_moon(item, active, bg, fg);
        } else {
            SetTextColor(dc, fg);
            SetBkMode(dc, TRANSPARENT as i32);
            DrawTextW(
                dc,
                w!("Ajustes"),
                -1,
                &mut rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }
        if item.itemState & (ODS_FOCUS | ODS_NOFOCUSRECT) == ODS_FOCUS {
            DrawFocusRect(dc, &rect);
        }
    }
}

/// Atiende mensajes de pintura y tema del panel. Los punteros provienen del mensaje Win32.
pub unsafe fn window_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> Option<LRESULT> {
    match message {
        WM_THEMECHANGED | WM_SYSCOLORCHANGE | WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => {
            refresh(window);
            None
        }
        WM_ERASEBKGND | WM_PRINTCLIENT => {
            let mut area = RECT::default();
            unsafe {
                GetClientRect(window, &mut area);
                FillRect(
                    wparam as HDC,
                    &area,
                    brush(wparam as HDC, COLORS.get().surface),
                );
            }
            Some(1)
        }
        WM_CTLCOLORSTATIC => {
            let colors = COLORS.get();
            let dc = wparam as HDC;
            let id = unsafe { GetDlgCtrlID(lparam as HWND) };
            unsafe {
                SetTextColor(
                    dc,
                    if id == STATUS_ID as i32 {
                        colors.secondary
                    } else {
                        colors.text
                    },
                );
                SetBkColor(dc, colors.surface);
            }
            Some(brush(dc, colors.surface) as LRESULT)
        }
        WM_NOTIFY if wparam == SLIDER_ID && lparam != 0 => {
            let hdr = unsafe { &*(lparam as *const NMHDR) };
            (hdr.code == NM_CUSTOMDRAW)
                .then(|| draw_slider(unsafe { &*(lparam as *const NMCUSTOMDRAW) }, COLORS.get()))
        }
        WM_DRAWITEM if matches!(wparam, SETTINGS_BUTTON_ID | MOON_BUTTON_ID) && lparam != 0 => {
            draw_button(unsafe { &*(lparam as *const DRAWITEMSTRUCT) }, COLORS.get());
            Some(1)
        }
        _ => None,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;

    /// Verifica en ambos temas que el foco se dibuja junto al cursor y no en el borde del control.
    pub fn check_slider_paint(slider: HWND) {
        let previous = COLORS.get();
        let mut area = RECT::default();
        unsafe {
            GetClientRect(slider, &mut area);
            let screen = GetDC(slider);
            let dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, area.right, area.bottom);
            let original = SelectObject(dc, bitmap);
            let previous_focus = SetFocus(slider);
            assert_eq!(GetFocus(), slider);
            let show_focus = UIS_CLEAR as usize | ((UISF_HIDEFOCUS as usize) << 16);
            send(GetParent(slider), WM_CHANGEUISTATE, show_focus, 0);
            for light in [true, false] {
                let palette = palette_for_mode(light, 0xcb7416);
                COLORS.set(palette);
                send(slider, WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize);
                let mut thumb = RECT::default();
                send(
                    slider,
                    TBM_GETTHUMBRECT,
                    0,
                    (&mut thumb as *mut RECT) as isize,
                );
                let x = (thumb.left + thumb.right) / 2;
                let y = (thumb.top + thumb.bottom) / 2;
                let dpi = GetDpiForWindow(slider);
                let radius = ((thumb.right - thumb.left) / 2).min(scale(7, dpi));
                let ring = (radius + 2 * scale(1, dpi).max(1)).min(y);
                assert_eq!(GetPixel(dc, x, y - ring), palette.text, "Aro de foco");
                for x in 0..area.right {
                    assert_eq!(GetPixel(dc, x, 0), palette.surface, "Borde del deslizador");
                }
                assert_eq!(GetPixel(dc, 5, 3), palette.surface, "Fondo del deslizador");
                assert_eq!(
                    GetPixel(dc, area.right / 4, y),
                    palette.accent,
                    "Tramo activo"
                );
                assert_eq!(
                    GetPixel(dc, 3 * area.right / 4, y),
                    palette.track,
                    "Tramo restante"
                );
            }
            SetFocus(previous_focus);
            SelectObject(dc, original);
            DeleteObject(bitmap);
            DeleteDC(dc);
            ReleaseDC(slider, screen);
        }
        COLORS.set(previous);
    }
}
