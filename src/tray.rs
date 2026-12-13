use std::{cell::Cell, io, mem, ptr};
use std::{
    thread,
    time::{Duration, Instant},
};

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO,
    MonitorFromPoint, MonitorFromRect,
};
use windows_sys::Win32::UI::Controls::{LIM_SMALL, LoadIconMetric};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETFOCUS,
    NIM_SETVERSION, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER,
    Shell_NotifyIconGetRect, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, AppendMenuW, CreatePopupMenu, CreateWindowExW, DestroyIcon,
    DestroyMenu, DestroyWindow, EndMenu, FindWindowW, GetCursorPos, GetWindowThreadProcessId,
    HICON, HMENU, HWND_TOPMOST, MF_SEPARATOR, MF_STRING, PostMessageW, RegisterClassExW, SW_HIDE,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SetForegroundWindow, SetMenuDefaultItem, SetWindowPos,
    ShowWindow, TPM_BOTTOMALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_RIGHTBUTTON,
    TPM_VERTICAL, TPMPARAMS, TrackPopupMenuEx, UnregisterClassW, WM_APP, WM_NULL, WNDCLASSEXW,
    WNDPROC, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows_sys::{core::PCWSTR, w};

use crate::APP_NAME;
use crate::appearance::{SystemTheme, system_theme};
use crate::menu_theme::MenuTheme;
use crate::win32::{ICON_RESOURCE, last_error};

pub const CALLBACK: u32 = WM_APP + 1;
pub const REOPEN: u32 = WM_APP + 3;
const CLASS: PCWSTR = w!("LuzNocturna.Tray");
const ICON_ID: u32 = 1;
const OPEN_COMMAND: usize = 1;
const SETTINGS_COMMAND: usize = 2;
const EXIT_COMMAND: usize = 3;

thread_local! {
    static MENU_ACTIVE: Cell<bool> = const { Cell::new(false) };
}

/// Interrumpe el seguimiento modal en este hilo al recibir una nueva activación de la bandeja.
pub fn dismiss_menu() {
    if MENU_ACTIVE.replace(false) {
        unsafe { EndMenu() };
    }
}

pub enum Command {
    Open,
    Settings,
    Exit,
}

pub struct Tray {
    pub(crate) window: HWND,
    icon: HICON,
    instance: HINSTANCE,
    menu_theme: Option<MenuTheme>,
}

impl Tray {
    /// Crea el icono. Al iniciar sesión concede tiempo a Explorer para cargar la bandeja.
    pub fn new(instance: HINSTANCE, procedure: WNDPROC, startup: bool) -> io::Result<Self> {
        let class = WNDCLASSEXW {
            cbSize: mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: procedure,
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if unsafe { RegisterClassExW(&class) } == 0 {
            return Err(last_error("No se pudo registrar la ventana de la bandeja"));
        }
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                instance,
                ptr::null(),
            )
        };
        if window.is_null() {
            let error = last_error("No se pudo crear la ventana de la bandeja");
            unsafe { UnregisterClassW(CLASS, instance) };
            return Err(error);
        }
        let mut tray = Self {
            window,
            icon: ptr::null_mut(),
            instance,
            menu_theme: MenuTheme::load(),
        };
        let loaded = unsafe {
            LoadIconMetric(
                instance,
                ICON_RESOURCE as *const u16,
                LIM_SMALL,
                &mut tray.icon,
            )
        };
        if loaded < 0 {
            return Err(io::Error::other(format!(
                "No se pudo cargar el icono de {APP_NAME} ({loaded:#x})"
            )));
        }

        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            match tray.register() {
                Ok(()) => break,
                Err(_) if startup && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(500))
                }
                Err(error) => return Err(error),
            }
        }
        Ok(tray)
    }

    /// Registra el icono en Explorer, también después de que se restablezca la barra.
    pub fn register(&self) -> io::Result<()> {
        let mut data = self.data();
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = CALLBACK;
        data.hIcon = self.icon;
        for (target, character) in data.szTip.iter_mut().zip(APP_NAME.encode_utf16()) {
            *target = character;
        }

        if unsafe { Shell_NotifyIconW(NIM_ADD, &data) } == 0
            && unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } == 0
        {
            return Err(last_error(
                "No se pudo añadir el icono a la barra de tareas",
            ));
        }

        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        if unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) } == 0 {
            unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
            return Err(last_error(
                "No se pudo configurar el icono de la barra de tareas",
            ));
        }
        Ok(())
    }

    /// Obtiene el rectángulo de pantalla del icono o usa el punto de activación.
    pub fn anchor(&self, activation: POINT) -> RECT {
        self.icon_rect().unwrap_or(RECT {
            left: activation.x,
            top: activation.y,
            right: activation.x + 1,
            bottom: activation.y + 1,
        })
    }

    /// Indica si el punto está dentro del icono registrado, incluso en el área de iconos ocultos.
    pub fn contains(&self, point: POINT) -> bool {
        self.icon_rect().is_some_and(|rect| {
            (rect.left..rect.right).contains(&point.x) && (rect.top..rect.bottom).contains(&point.y)
        })
    }

    /// Consulta a Explorer y devuelve el rectángulo real del icono cuando está disponible.
    fn icon_rect(&self) -> Option<RECT> {
        let identifier = NOTIFYICONIDENTIFIER {
            cbSize: mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: self.window,
            uID: ICON_ID,
            ..Default::default()
        };
        let mut rect = RECT::default();
        let result = unsafe { Shell_NotifyIconGetRect(&identifier, &mut rect) };
        (result == 0 && rect.right > rect.left && rect.bottom > rect.top).then_some(rect)
    }

    /// Abre el menú clásico en el borde derecho del monitor y devuelve el comando elegido.
    pub fn show_menu(&self) -> Option<Command> {
        self.show_menu_with_theme(system_theme())
    }

    /// Muestra el menú nativo con el tema indicado y devuelve el comando seleccionado.
    fn show_menu_with_theme(&self, system_theme: SystemTheme) -> Option<Command> {
        if let Some(theme) = &self.menu_theme {
            theme.apply(self.window, system_theme);
        }
        let menu = ContextMenu::new()?;
        let mut cursor = POINT::default();
        unsafe { GetCursorPos(&mut cursor) };
        let anchor = self.anchor(cursor);
        let monitor = unsafe { MonitorFromRect(&anchor, MONITOR_DEFAULTTONEAREST) };
        let work = menu_work_area(monitor);
        let (mut point, alignment) = menu_position(anchor, cursor, work);
        if work.is_some() {
            let at_edge = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONULL) };
            if !at_edge.is_null() && at_edge != monitor {
                // El borde es exclusivo. Si empieza otro monitor aquí, conserva el monitor del icono.
                point.x -= 1;
            }
        }
        let params = TPMPARAMS {
            cbSize: mem::size_of::<TPMPARAMS>() as u32,
            rcExclude: anchor,
        };
        let selection = unsafe {
            // Una ventana de tamaño cero puede recibir el foco sin mostrar otro panel.
            SetWindowPos(
                self.window,
                HWND_TOPMOST,
                point.x,
                point.y,
                0,
                0,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            SetForegroundWindow(self.window);
            MENU_ACTIVE.set(true);
            let selected = TrackPopupMenuEx(
                menu.0,
                TPM_RETURNCMD
                    | TPM_NONOTIFY
                    | TPM_RIGHTBUTTON
                    | TPM_RIGHTALIGN
                    | TPM_VERTICAL
                    | alignment,
                point.x,
                point.y,
                self.window,
                &params,
            );
            let restore_focus = MENU_ACTIVE.replace(false);
            PostMessageW(self.window, WM_NULL, 0, 0);
            ShowWindow(self.window, SW_HIDE);
            if selected == 0 && restore_focus {
                Shell_NotifyIconW(NIM_SETFOCUS, &self.data());
            }
            selected
        };
        match selection as usize {
            OPEN_COMMAND => Some(Command::Open),
            SETTINGS_COMMAND => Some(Command::Settings),
            EXIT_COMMAND => Some(Command::Exit),
            _ => None,
        }
    }

    /// Prepara la estructura que identifica al icono ante Explorer.
    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: ICON_ID,
            ..Default::default()
        }
    }
}

impl Drop for Tray {
    /// Retira el icono y libera su ventana propietaria al cerrar la aplicación.
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.data());
            DestroyIcon(self.icon);
            DestroyWindow(self.window);
            UnregisterClassW(CLASS, self.instance);
        }
    }
}

/// Solicita que la instancia abierta muestre su panel al ejecutar de nuevo el programa.
pub fn reopen_existing() {
    let window = unsafe { FindWindowW(CLASS, ptr::null()) };
    if !window.is_null() {
        let mut process = 0;
        unsafe {
            GetWindowThreadProcessId(window, &mut process);
            if process != 0 {
                AllowSetForegroundWindow(process);
                PostMessageW(window, REOPEN, 0, 0);
            }
        }
    }
}

/// Devuelve el área de trabajo del monitor indicado.
fn menu_work_area(monitor: HMONITOR) -> Option<RECT> {
    let mut info = MONITORINFO {
        cbSize: mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    (unsafe { GetMonitorInfoW(monitor, &mut info) } != 0).then_some(info.rcWork)
}

/// Alinea el menú a la derecha y conserva la altura del clic o del icono.
fn menu_position(anchor: RECT, cursor: POINT, work: Option<RECT>) -> (POINT, u32) {
    let y = if (anchor.left..anchor.right).contains(&cursor.x)
        && (anchor.top..anchor.bottom).contains(&cursor.y)
    {
        cursor.y
    } else {
        anchor.bottom
    };
    let Some(work) = work else {
        return (POINT { x: anchor.right, y }, 0);
    };
    let bottom = y >= work.bottom;
    let point = POINT {
        x: work.right,
        y: y.clamp(work.top, work.bottom - 1),
    };
    (point, if bottom { TPM_BOTTOMALIGN } else { 0 })
}

struct ContextMenu(HMENU);

impl ContextMenu {
    /// Construye el menú Win32 y marca Abrir como acción predeterminada.
    fn new() -> Option<Self> {
        let menu = Self(unsafe { CreatePopupMenu() });
        if menu.0.is_null() {
            return None;
        }
        let initialized = unsafe {
            AppendMenuW(menu.0, MF_STRING, OPEN_COMMAND, w!("&Abrir")) != 0
                && AppendMenuW(
                    menu.0,
                    MF_STRING,
                    SETTINGS_COMMAND,
                    w!("&Configuración de luz nocturna"),
                ) != 0
                && AppendMenuW(menu.0, MF_SEPARATOR, 0, ptr::null()) != 0
                && AppendMenuW(menu.0, MF_STRING, EXIT_COMMAND, w!("&Salir")) != 0
                && SetMenuDefaultItem(menu.0, OPEN_COMMAND as u32, 0) != 0
        };
        initialized.then_some(menu)
    }
}

impl Drop for ContextMenu {
    /// Libera el menú nativo al terminar su seguimiento o si falla su creación.
    fn drop(&mut self) {
        unsafe { DestroyMenu(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        thread,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
    use windows_sys::Win32::System::{
        LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, FindWindowExW, GUI_INMENUMODE, GUITHREADINFO, GetGUIThreadInfo,
        GetMenuDefaultItem, GetMenuItemCount, GetMenuItemID, GetWindowRect, IsWindowVisible,
        WM_CANCELMODE,
    };

    #[test]
    #[ignore = "Abre brevemente el menú nativo en una sesión gráfica de Windows"]
    /// Comprueba la alineación, el seguimiento y ambos temas del menú al reabrirse.
    fn tracks_classic_menu_in_both_themes() {
        let instance = unsafe { GetModuleHandleW(ptr::null()) };
        let tray = Tray::new(instance, Some(DefWindowProcW), false)
            .expect("No se pudo registrar el icono");
        let owner = tray.window as usize;
        let ui_thread = unsafe { GetCurrentThreadId() };

        let check_colors =
            tray.menu_theme.is_some() && !matches!(system_theme(), SystemTheme::HighContrast);
        for theme in [SystemTheme::Dark, SystemTheme::Light, SystemTheme::Dark] {
            let observe = thread::spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(2);
                while Instant::now() < deadline {
                    if menu_is_tracking(ui_thread, owner) {
                        thread::sleep(Duration::from_millis(100));
                        break;
                    }
                    thread::sleep(Duration::from_millis(15));
                }
                let remained = menu_is_tracking(ui_thread, owner);
                let area = menu_bounds(ui_thread);
                let background = area.filter(|_| check_colors).and_then(menu_background);
                unsafe { PostMessageW(owner as HWND, WM_CANCELMODE, 0, 0) };
                (remained, area, background)
            });
            let choice = tray.show_menu_with_theme(theme);
            let (remained, area, background) =
                observe.join().expect("Falló la observación del menú");
            assert!(remained);
            assert!(choice.is_none());
            let area = area.expect("No se pudo medir el menú");
            let monitor = unsafe { MonitorFromRect(&area, MONITOR_DEFAULTTONEAREST) };
            let work = menu_work_area(monitor).expect("No se encontró el área de trabajo del menú");
            assert!(
                (work.right - area.right).abs() <= 1,
                "Margen derecho: {}",
                work.right - area.right
            );
            if check_colors {
                let color = background.expect("No se pudo leer el fondo del menú");
                assert_eq!(
                    color & 0xff < 128,
                    matches!(theme, SystemTheme::Dark),
                    "Fondo {color:#x}"
                );
            }
        }
    }

    /// Devuelve los límites de la ventana de menú que abrió el hilo de la prueba.
    fn menu_bounds(ui_thread: u32) -> Option<RECT> {
        let mut menu = ptr::null_mut();
        loop {
            unsafe {
                // 0x8000 es el átomo que identifica las ventanas de menú de Windows.
                menu = FindWindowExW(
                    ptr::null_mut(),
                    menu,
                    0x8000usize as *const u16,
                    ptr::null(),
                );
                if menu.is_null() {
                    return None;
                }
                if GetWindowThreadProcessId(menu, ptr::null_mut()) != ui_thread
                    || IsWindowVisible(menu) == 0
                {
                    continue;
                }
                let mut area = RECT::default();
                return (GetWindowRect(menu, &mut area) != 0).then_some(area);
            }
        }
    }

    /// Muestrea un píxel interior del fondo del menú en la región indicada.
    fn menu_background(area: RECT) -> Option<u32> {
        unsafe {
            let dc = GetDC(ptr::null_mut());
            let color = GetPixel(dc, area.right - 12, area.bottom - 12);
            ReleaseDC(ptr::null_mut(), dc);
            (color != u32::MAX).then_some(color)
        }
    }

    /// Consulta si el hilo indicado sigue mostrando el menú de esta ventana.
    fn menu_is_tracking(ui_thread: u32, owner: usize) -> bool {
        let mut info = GUITHREADINFO {
            cbSize: mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        let read = unsafe { GetGUIThreadInfo(ui_thread, &mut info) };
        read != 0 && info.hwndMenuOwner as usize == owner && info.flags & GUI_INMENUMODE != 0
    }

    #[test]
    /// Comprueba los comandos, el separador y la acción predeterminada del menú Win32.
    fn creates_classic_menu() {
        let menu = ContextMenu::new().expect("No se pudo construir el menú");
        unsafe {
            assert_eq!(GetMenuItemCount(menu.0), 4);
            assert_eq!(GetMenuDefaultItem(menu.0, 0, 0), OPEN_COMMAND as u32);
            assert_eq!(GetMenuItemID(menu.0, 1), SETTINGS_COMMAND as u32);
            assert_eq!(GetMenuItemID(menu.0, 2), 0);
            assert_eq!(GetMenuItemID(menu.0, 3), EXIT_COMMAND as u32);
        }
    }

    #[test]
    /// Comprueba el borde derecho del monitor del icono con ratón, teclado y barra inferior.
    fn anchors_menu_from_keyboard_and_mouse() {
        let icon = RECT {
            left: -45,
            top: 100,
            right: -25,
            bottom: 120,
        };
        let work = RECT {
            left: -1280,
            top: 0,
            right: 0,
            bottom: 960,
        };
        let (click, flags) = menu_position(icon, POINT { x: -40, y: 112 }, Some(work));
        assert_eq!((click.x, click.y, flags), (0, 112, 0));
        let (keyboard, flags) = menu_position(icon, POINT { x: 920, y: 120 }, Some(work));
        assert_eq!((keyboard.x, keyboard.y, flags), (0, 120, 0));
        let (above_bar, flags) = menu_position(
            icon,
            POINT { x: -40, y: 112 },
            Some(RECT {
                bottom: 100,
                ..work
            }),
        );
        assert_eq!((above_bar.x, above_bar.y, flags), (0, 99, TPM_BOTTOMALIGN));
    }
}
