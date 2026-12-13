use std::{io, mem, ptr};

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontIndirectW, DEFAULT_GUI_FONT, DeleteObject, GetMonitorInfoW, GetStockObject, HFONT,
    InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect, MonitorFromWindow,
};
use windows_sys::Win32::UI::Controls::{
    ICC_BAR_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx, TBM_SETPAGESIZE, TBM_SETPOS,
    TBM_SETRANGEMAX, TBS_NOTICKS,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, SystemParametersInfoForDpi};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AW_HOR_NEGATIVE, AW_HOR_POSITIVE, AW_SLIDE, AW_VER_NEGATIVE, AW_VER_POSITIVE, AnimateWindow,
    BS_OWNERDRAW, CreateWindowExW, DestroyIcon, DestroyWindow, GWLP_USERDATA, GetForegroundWindow,
    HICON, HWND_TOPMOST, ICON_SMALL, IDC_ARROW, IMAGE_ICON, IsWindowVisible, LoadCursorW,
    LoadImageW, NONCLIENTMETRICSW, RegisterClassExW, SPI_GETCLIENTAREAANIMATION,
    SPI_GETNONCLIENTMETRICS, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    SystemParametersInfoW, WM_SETFONT, WM_SETICON, WNDCLASSEXW, WNDPROC, WS_CHILD, WS_CLIPCHILDREN,
    WS_EX_CONTROLPARENT, WS_EX_TOOLWINDOW, WS_POPUP, WS_TABSTOP, WS_VISIBLE,
};
use windows_sys::{core::PCWSTR, w};

use crate::APP_NAME;
use crate::slider;
use crate::win32::{ICON_RESOURCE, last_error, send, set_text, wide};

pub const SETTINGS_BUTTON_ID: usize = 102;
pub const SLIDER_ID: usize = 101;
pub const STATUS_ID: usize = 103;
pub const MOON_BUTTON_ID: usize = 104;
pub const MOON_ICON_SIZE: i32 = 20;
pub const TBM_GETPOS: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_USER;
const CLASS: PCWSTR = w!("LuzNocturna.Panel");
const WIDTH: i32 = 352;
const HEIGHT: i32 = 120;
const DPI_DEFAULT: u32 = 96;
const SS_RIGHT: u32 = 0x0000_0002;
const OPEN_ANIMATION_MS: u32 = 160;

pub struct Panel {
    pub window: HWND,
    instance: HINSTANCE,
    pub slider: HWND,
    title: HWND,
    moon: HWND,
    value: HWND,
    status: HWND,
    settings: HWND,
    font: HFONT,
    heading_font: HFONT,
    icon: HICON,
    dpi: u32,
}

impl Panel {
    /// Construye el panel oculto y sus controles nativos, asociados al procedimiento de ventana.
    pub fn new(instance: HINSTANCE, procedure: WNDPROC) -> io::Result<Self> {
        let controls = INITCOMMONCONTROLSEX {
            dwSize: mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES,
        };
        if unsafe { InitCommonControlsEx(&controls) } == 0 {
            return Err(last_error("No se pudo inicializar el deslizador"));
        }

        let class = WNDCLASSEXW {
            cbSize: mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: procedure,
            hInstance: instance,
            hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
            lpszClassName: CLASS,
            ..Default::default()
        };
        if unsafe { RegisterClassExW(&class) } == 0 {
            return Err(last_error("No se pudo registrar la ventana"));
        }

        let title = wide(APP_NAME);
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_CONTROLPARENT,
                CLASS,
                title.as_ptr(),
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                WIDTH,
                HEIGHT,
                ptr::null_mut(),
                ptr::null_mut(),
                instance,
                ptr::null(),
            )
        };
        if window.is_null() {
            let error = last_error("No se pudo crear el panel");
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::UnregisterClassW(CLASS, instance)
            };
            return Err(error);
        }

        let mut panel = Self {
            window,
            instance,
            slider: ptr::null_mut(),
            title: ptr::null_mut(),
            moon: ptr::null_mut(),
            value: ptr::null_mut(),
            status: ptr::null_mut(),
            settings: ptr::null_mut(),
            font: ptr::null_mut(),
            heading_font: ptr::null_mut(),
            icon: ptr::null_mut(),
            dpi: 0,
        };
        panel.title = panel.control(w!("STATIC"), title.as_ptr(), 0, 0)?;
        panel.moon = panel.control(
            w!("BUTTON"),
            w!("Activar luz nocturna"),
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            MOON_BUTTON_ID,
        )?;
        panel.value = panel.control(w!("STATIC"), w!(""), SS_RIGHT, 0)?;
        panel.slider = panel.control(
            w!("msctls_trackbar32"),
            w!("Intensidad"),
            TBS_NOTICKS | WS_TABSTOP,
            SLIDER_ID,
        )?;
        panel.status = panel.control(w!("STATIC"), w!(""), 0, STATUS_ID)?;
        panel.settings = panel.control(
            w!("BUTTON"),
            w!("Ajustes"),
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            SETTINGS_BUTTON_ID,
        )?;
        send(panel.slider, TBM_SETRANGEMAX, 0, 100);
        send(panel.slider, TBM_SETPAGESIZE, 0, 5);
        slider::enable_track_clicks(panel.slider)?;
        Ok(panel)
    }

    /// Crea un control hijo con la clase, el texto, el estilo y el identificador indicados.
    fn control(&self, class: PCWSTR, text: PCWSTR, style: u32, id: usize) -> io::Result<HWND> {
        let control = unsafe {
            CreateWindowExW(
                0,
                class,
                text,
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                0,
                0,
                self.window,
                id as _,
                ptr::null_mut(),
                ptr::null(),
            )
        };
        if control.is_null() {
            return Err(last_error("No se pudo crear un control del panel"));
        }
        Ok(control)
    }

    /// Muestra el panel desde el borde de la barra y activa sus controles.
    pub fn show(&mut self, anchor: RECT) {
        let direction = self.place(anchor);
        if !animations_enabled()
            || unsafe { AnimateWindow(self.window, OPEN_ANIMATION_MS, AW_SLIDE | direction) } == 0
        {
            unsafe {
                SetWindowPos(
                    self.window,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
            }
        }
        self.activate();
        if self.is_foreground() {
            unsafe { SetFocus(self.settings) };
        }
    }

    /// Trae al frente un panel que ya está visible sin sustituir el control enfocado.
    pub fn activate(&self) {
        unsafe { SetForegroundWindow(self.window) };
    }

    /// Devuelve si el panel mantiene el foco cuando se procesa una pérdida de activación.
    pub fn is_foreground(&self) -> bool {
        unsafe { GetForegroundWindow() == self.window }
    }

    /// Oculta el panel sin cerrar la aplicación.
    pub fn hide(&self) {
        unsafe { ShowWindow(self.window, SW_HIDE) };
    }

    /// Devuelve si la ventana del panel está visible.
    pub fn is_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.window) != 0 }
    }

    /// Coloca el panel en el monitor del icono y devuelve la dirección de entrada.
    pub fn place(&mut self, anchor: RECT) -> u32 {
        let monitor = unsafe { MonitorFromRect(&anchor, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
            return AW_VER_NEGATIVE;
        }

        if unsafe { MonitorFromWindow(self.window, MONITOR_DEFAULTTONEAREST) } != monitor {
            let work = info.rcWork;
            unsafe {
                SetWindowPos(
                    self.window,
                    ptr::null_mut(),
                    work.left,
                    work.top,
                    1,
                    1,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
        let dpi = unsafe { GetDpiForWindow(self.window) }.max(DPI_DEFAULT);
        let width = scale(WIDTH, dpi);
        let height = scale(HEIGHT, dpi);
        let (x, y, direction) = popup_placement(info.rcMonitor, info.rcWork, width, height);
        unsafe {
            SetWindowPos(
                self.window,
                HWND_TOPMOST,
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE,
            );
        }
        if self.dpi != dpi {
            self.layout(dpi);
        }
        direction
    }

    /// Actualiza posiciones, fuentes e icono para la escala del monitor.
    fn layout(&mut self, dpi: u32) {
        self.dpi = dpi;
        self.load_icon(dpi);
        let mut metrics = NONCLIENTMETRICSW {
            cbSize: mem::size_of::<NONCLIENTMETRICSW>() as u32,
            ..Default::default()
        };
        let old_fonts = [self.font, self.heading_font];
        unsafe {
            if SystemParametersInfoForDpi(
                SPI_GETNONCLIENTMETRICS,
                metrics.cbSize,
                (&mut metrics as *mut NONCLIENTMETRICSW).cast(),
                0,
                dpi,
            ) != 0
            {
                self.font = CreateFontIndirectW(&metrics.lfMessageFont);
                metrics.lfMessageFont.lfHeight = -scale(18, dpi);
                self.heading_font = CreateFontIndirectW(&metrics.lfMessageFont);
            } else {
                self.font = ptr::null_mut();
                self.heading_font = ptr::null_mut();
            }
        }

        for (control, font, x, y, w, h) in [
            (self.title, self.heading_font, 16, 10, 242, 26),
            (self.settings, self.font, 266, 8, 70, 30),
            (self.moon, self.heading_font, 12, 43, 32, 34),
            (self.slider, self.font, 44, 43, 226, 34),
            (self.value, self.heading_font, 273, 47, 63, 26),
            (self.status, self.font, 16, 84, 321, 34),
        ] {
            let font = if font.is_null() {
                unsafe { GetStockObject(DEFAULT_GUI_FONT) }
            } else {
                font
            };
            send(control, WM_SETFONT, font as usize, 1);
            unsafe {
                SetWindowPos(
                    control,
                    ptr::null_mut(),
                    scale(x, dpi),
                    scale(y, dpi),
                    scale(w, dpi),
                    scale(h, dpi),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
        for font in old_fonts {
            if !font.is_null() {
                unsafe { DeleteObject(font) };
            }
        }
    }

    /// Carga el icono del ejecutable a los PPP indicados y lo instala en el panel.
    fn load_icon(&mut self, dpi: u32) {
        let size = scale(MOON_ICON_SIZE, dpi);
        let icon = unsafe {
            LoadImageW(
                self.instance,
                ICON_RESOURCE as *const u16,
                IMAGE_ICON,
                size,
                size,
                0,
            )
        };
        if !icon.is_null() {
            send(self.window, WM_SETICON, ICON_SMALL as usize, icon as isize);
            let old = mem::replace(&mut self.icon, icon);
            if !old.is_null() {
                unsafe { DestroyIcon(old) };
            }
        }
    }

    /// Presenta el porcentaje sin generar una acción de usuario en el deslizador.
    pub fn set_strength(&self, strength: Option<u8>) {
        let position = strength.unwrap_or(50) as isize;
        if send(self.slider, TBM_GETPOS, 0, 0) != position {
            send(self.slider, TBM_SETPOS, 1, position);
        }
        self.repaint_slider();
        if strength.is_some() {
            self.set_value(strength);
        } else {
            set_text(self.value, "Auto");
        }
    }

    /// Solicita el repintado de toda la pista cuando cambia su tramo activo.
    pub fn repaint_slider(&self) {
        unsafe { InvalidateRect(self.slider, ptr::null(), 0) };
    }

    /// Actualiza el dibujo y el nombre accesible de la luna según el estado de Windows.
    pub fn set_toggle_state(&self, active: bool) {
        unsafe { SetWindowLongPtrW(self.moon, GWLP_USERDATA, isize::from(active)) };
        set_text(
            self.moon,
            if active {
                "Desactivar luz nocturna"
            } else {
                "Activar luz nocturna"
            },
        );
        unsafe { InvalidateRect(self.moon, ptr::null(), 0) };
    }

    /// Indica si el botón de encendido puede recibir una pulsación.
    pub fn set_toggle_enabled(&self, enabled: bool) {
        unsafe { EnableWindow(self.moon, i32::from(enabled)) };
    }

    /// Muestra un porcentaje o deja el valor vacío mientras no hay una lectura válida.
    pub fn set_value(&self, strength: Option<u8>) {
        match strength {
            Some(strength) => set_text(self.value, &format!("{strength} %")),
            None => set_text(self.value, ""),
        }
    }

    /// Actualiza el estado explicativo que se muestra debajo del deslizador.
    pub fn set_status(&self, status: &str) {
        set_text(self.status, status);
    }

    /// Habilita o deshabilita el deslizador según el resultado de la lectura.
    pub fn set_enabled(&self, enabled: bool) {
        unsafe { EnableWindow(self.slider, i32::from(enabled)) };
    }

    /// Lleva el foco al deslizador para que se pueda ajustar con las flechas.
    pub fn focus_slider(&self) {
        unsafe { SetFocus(self.slider) };
    }
}

impl Drop for Panel {
    /// Destruye el panel y los recursos de dibujo creados para el monitor.
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.window);
            windows_sys::Win32::UI::WindowsAndMessaging::UnregisterClassW(CLASS, self.instance);
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
            if !self.heading_font.is_null() {
                DeleteObject(self.heading_font);
            }
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
        }
    }
}

/// Convierte una longitud de referencia de 96 PPP a píxeles del monitor.
pub(crate) fn scale(value: i32, dpi: u32) -> i32 {
    (value * dpi as i32 + DPI_DEFAULT as i32 / 2) / DPI_DEFAULT as i32
}

/// Consulta si Windows permite animaciones dentro de las ventanas.
fn animations_enabled() -> bool {
    let mut enabled = 0i32;
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        )
    };
    result != 0 && enabled != 0
}

/// Calcula la esquina del área de trabajo y la dirección que se aleja del borde reservado.
fn popup_placement(monitor: RECT, work: RECT, width: i32, height: i32) -> (i32, i32, u32) {
    let right = (work.right - width).max(work.left);
    let bottom = (work.bottom - height).max(work.top);
    [
        (monitor.right - work.right, right, bottom, AW_HOR_NEGATIVE),
        (work.left - monitor.left, work.left, bottom, AW_HOR_POSITIVE),
        (work.top - monitor.top, right, work.top, AW_VER_POSITIVE),
        (monitor.bottom - work.bottom, right, bottom, AW_VER_NEGATIVE),
    ]
    .into_iter()
    .max_by_key(|&(inset, _, _, _)| inset)
    .map_or((right, bottom, AW_VER_NEGATIVE), |(_, x, y, direction)| {
        (x, y, direction)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// Comprueba que el panel se alinea exactamente con la esquina sobre la barra.
    fn places_above_bottom_taskbar() {
        let area = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let monitor = RECT {
            bottom: 1080,
            ..area
        };
        assert_eq!(
            popup_placement(monitor, area, 352, 120),
            (1568, 920, AW_VER_NEGATIVE)
        );
    }

    #[test]
    /// Verifica un monitor situado a la izquierda y una barra en su borde superior.
    fn respects_negative_monitor_coordinates() {
        let area = RECT {
            left: -1280,
            top: 40,
            right: 0,
            bottom: 1024,
        };
        let monitor = RECT { top: 0, ..area };
        assert_eq!(
            popup_placement(monitor, area, 352, 120),
            (-352, 40, AW_VER_POSITIVE)
        );
        let side = RECT {
            left: -1232,
            ..monitor
        };
        assert_eq!(
            popup_placement(monitor, side, 352, 120),
            (-1232, 904, AW_HOR_POSITIVE)
        );
        assert_eq!(
            popup_placement(monitor, monitor, 352, 120),
            (-352, 904, AW_VER_NEGATIVE)
        );
    }
}
