use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::{
    atomic::{AtomicU32, Ordering},
    mpsc,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use std::{io, mem, ptr};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Controls::{TB_ENDTRACK, TB_THUMBPOSITION, TB_THUMBTRACK};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetCapture, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON,
};
use windows_sys::Win32::UI::Shell::{NIN_SELECT, NINF_KEY, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics,
    IsChild, IsDialogMessageW, KillTimer, MB_ICONERROR, MB_OK, MSG, MessageBoxW, PostMessageW,
    PostThreadMessageW, RegisterWindowMessageW, SM_CXSCREEN, SM_CYSCREEN, SW_SHOWNORMAL, SetTimer,
    TranslateMessage, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_HSCROLL, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_TIMER,
};
use windows_sys::w;

use crate::APP_NAME;
use crate::night_light::{ControlError, NightLight, Snapshot};
use crate::panel::{MOON_BUTTON_ID, Panel, SETTINGS_BUTTON_ID, TBM_GETPOS};
use crate::tray::{self, Command, Tray};
use crate::win32::{last_error, send, wide};

const BACKEND_READY: u32 = WM_APP + 2;
const WAKE_EVENTS: u32 = WM_APP + 4;
const COMMIT_TIMER: usize = 1;
const COMMIT_DELAY_MS: u32 = 140;
const DEACTIVATE_TIMER: usize = 2;
const PAIRED_CLICK_WINDOW: Duration = Duration::from_millis(250);
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

thread_local! {
    // Los mensajes síncronos de Win32 pueden volver a entrar en el procedimiento de ventana.
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
}

enum Event {
    Open(POINT),
    TrayMouseDown,
    TrayClick {
        point: POINT,
        source: u32,
        at: Instant,
    },
    Menu,
    Hide,
    Deactivate(Option<POINT>),
    DeactivateAfterClick,
    Settings,
    Toggle,
    Exit,
    Scroll {
        kind: u32,
        strength: u8,
    },
    Commit,
    BackendReady,
    TaskbarCreated,
    Reposition,
}

#[derive(Clone, Copy)]
enum Operation {
    Read,
    Apply(u8),
    Toggle,
}

struct Backend {
    request: Option<mpsc::Sender<Operation>>,
    response: mpsc::Receiver<Result<Snapshot, ControlError>>,
    worker: Option<JoinHandle<()>>,
}

impl Backend {
    /// Ejecuta las operaciones de Windows en orden y avisa al panel al terminar cada una.
    fn start(window: HWND) -> io::Result<Self> {
        let (request, incoming) = mpsc::channel();
        let (outgoing, response) = mpsc::channel();
        let window = window as usize;
        let worker = thread::Builder::new()
            .name("windows-nightlight-widget".into())
            .spawn(move || {
                let controller = NightLight::new();
                for operation in incoming {
                    let result = match operation {
                        Operation::Read => controller.read(),
                        Operation::Apply(strength) => controller.apply(strength),
                        Operation::Toggle => controller.toggle(),
                    };
                    if outgoing.send(result).is_err() {
                        break;
                    }
                    unsafe { PostMessageW(window as HWND, BACKEND_READY, 0, 0) };
                }
            })?;
        Ok(Self {
            request: Some(request),
            response,
            worker: Some(worker),
        })
    }

    /// Devuelve si la operación se pudo enviar al hilo de ajustes.
    fn send(&self, operation: Operation) -> bool {
        self.request
            .as_ref()
            .is_some_and(|sender| sender.send(operation).is_ok())
    }
}

impl Drop for Backend {
    /// Termina los cambios solicitados y libera el hilo antes de destruir la ventana.
    fn drop(&mut self) {
        drop(self.request.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct App {
    backend: Backend,
    tray: Tray,
    panel: Panel,
    activation: Option<POINT>,
    current: Option<Snapshot>,
    draft: Option<u8>,
    in_flight: VecDeque<Operation>,
    timer_running: bool,
    last_mouse_notification: Option<(u32, Instant)>,
}

/// Inicializa la bandeja y abre el panel si el arranque fue manual.
pub fn run(startup: bool) -> io::Result<()> {
    let mut app = create_app(Backend::start, startup)?;
    app.run_loop(!startup)
}

/// Crea las ventanas y conecta el servicio de ajustes indicado con el panel.
fn create_app(
    start_backend: impl FnOnce(HWND) -> io::Result<Backend>,
    startup: bool,
) -> io::Result<App> {
    let instance = unsafe { GetModuleHandleW(ptr::null()) };
    if instance.is_null() {
        return Err(last_error("No se pudo inicializar la aplicación"));
    }
    let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    TASKBAR_CREATED.store(taskbar_created, Ordering::Relaxed);

    let panel = Panel::new(instance, Some(panel_window_proc))?;
    let tray = Tray::new(instance, Some(tray_window_proc), startup)?;
    Ok(App {
        backend: start_backend(panel.window)?,
        tray,
        panel,
        activation: None,
        current: None,
        draft: None,
        in_flight: VecDeque::new(),
        timer_running: false,
        last_mouse_notification: None,
    })
}

impl App {
    /// Procesa los mensajes hasta salir y muestra el panel inicial si se solicita.
    fn run_loop(&mut self, show_initial_panel: bool) -> io::Result<()> {
        if show_initial_panel {
            self.open(default_anchor());
        }
        let mut message = MSG::default();
        loop {
            match unsafe { GetMessageW(&mut message, ptr::null_mut(), 0, 0) } {
                -1 => return Err(last_error("No se pudo procesar un mensaje de Windows")),
                0 => return Ok(()),
                _ => {}
            }
            self.dispatch(&message);
            while let Some(events) = next_events() {
                for event in events {
                    if !self.handle(event) {
                        return Ok(());
                    }
                }
            }
        }
    }
    /// Da prioridad a la navegación por teclado del panel y despacha el resto a Win32.
    fn dispatch(&self, message: &MSG) {
        if self.panel.is_visible() {
            let ours = message.hwnd == self.panel.window
                || unsafe { IsChild(self.panel.window, message.hwnd) != 0 };
            if ours && message.message == WM_KEYDOWN && message.wParam == VK_ESCAPE as usize {
                queue(Event::Hide);
                return;
            }
            if ours && unsafe { IsDialogMessageW(self.panel.window, message) } != 0 {
                return;
            }
        }
        unsafe {
            TranslateMessage(message);
            DispatchMessageW(message);
        }
    }

    /// Responde a un evento y devuelve si la aplicación debe seguir abierta.
    fn handle(&mut self, event: Event) -> bool {
        match event {
            Event::Open(point) => self.open(point),
            Event::TrayMouseDown => self.last_mouse_notification = None,
            Event::TrayClick { point, source, at } => self.tray_click(point, source, at),
            Event::Menu => {
                self.hide();
                match self.tray.show_menu() {
                    Some(Command::Open) => self.open(default_anchor()),
                    Some(Command::Settings) => self.open_settings(),
                    Some(Command::Exit) => queue(Event::Exit),
                    None => {}
                }
            }
            Event::Hide => self.hide(),
            Event::Deactivate(cursor) => self.deactivate(cursor),
            Event::DeactivateAfterClick => {
                if !pointer_pressed() {
                    unsafe { KillTimer(self.panel.window, DEACTIVATE_TIMER) };
                    if self.panel.is_visible() && !self.panel.is_foreground() {
                        self.hide();
                    }
                }
            }
            Event::Settings => self.open_settings(),
            Event::Toggle => {
                if self.current.is_some() && self.panel.is_visible() && !self.toggle_pending() {
                    if self.timer_running {
                        self.commit();
                    }
                    self.panel.set_toggle_enabled(false);
                    self.request(Operation::Toggle);
                }
            }
            Event::Exit => {
                self.hide();
                return false;
            }
            Event::Scroll { kind, strength } => self.scroll(kind, strength),
            Event::Commit => {
                if self.timer_running {
                    self.commit();
                }
            }
            Event::BackendReady => self.receive(),
            Event::TaskbarCreated | Event::Reposition => {
                if matches!(event, Event::TaskbarCreated) {
                    let _ = self.tray.register();
                }
                if let Some(point) = self.activation {
                    self.panel.place(self.tray.anchor(point));
                }
            }
        }
        true
    }

    /// Alterna el panel una vez por pulsación, aunque Explorer avise con dos mensajes.
    fn tray_click(&mut self, point: POINT, source: u32, at: Instant) {
        if source != NIN_KEYSELECT
            && self
                .last_mouse_notification
                .replace((source, at))
                .is_some_and(|(previous, time)| {
                    previous != source && at.saturating_duration_since(time) <= PAIRED_CLICK_WINDOW
                })
        {
            self.last_mouse_notification = None;
            return;
        }
        if self.panel.is_visible() {
            self.hide();
        } else {
            self.open(point);
        }
    }

    /// Si el foco cambia sobre el icono, espera la notificación de clic antes de ocultar el panel.
    fn deactivate(&mut self, cursor: Option<POINT>) {
        if !self.panel.is_visible() || self.panel.is_foreground() {
            return;
        }
        if cursor.is_some_and(|point| self.tray.contains(point))
            && unsafe { SetTimer(self.panel.window, DEACTIVATE_TIMER, 120, None) } != 0
        {
            return;
        }
        self.hide();
    }

    /// Muestra el panel junto al icono o le devuelve el foco si ya está abierto.
    fn open(&mut self, point: POINT) {
        crate::appearance::refresh(self.panel.window);
        if self.panel.is_visible() {
            self.panel.activate();
            return;
        }
        self.activation = Some(point);
        self.current = None;
        self.panel.set_enabled(false);
        self.panel.set_toggle_enabled(false);
        self.panel.set_value(None);
        self.panel.set_status("Leyendo la luz nocturna…");
        self.panel.show(self.tray.anchor(point));
        if self.in_flight.is_empty() {
            self.request(Operation::Read);
        }
    }

    /// Oculta el panel y guarda un ajuste de teclado que ya estaba en espera.
    fn hide(&mut self) {
        unsafe { KillTimer(self.panel.window, DEACTIVATE_TIMER) };
        if self.timer_running {
            self.commit();
        }
        self.draft = None;
        self.activation = None;
        self.panel.hide();
    }

    /// Abre la página de Luz nocturna de Windows y comunica cualquier fallo al abrirla.
    fn open_settings(&mut self) {
        self.hide();
        let result = unsafe {
            ShellExecuteW(
                self.panel.window,
                w!("open"),
                w!("ms-settings:nightlight"),
                ptr::null(),
                ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        if result as isize <= 32 {
            unsafe {
                MessageBoxW(
                    self.panel.window,
                    w!("No se pudo abrir Configuración de Windows."),
                    wide(APP_NAME).as_ptr(),
                    MB_OK | MB_ICONERROR,
                );
            }
        }
    }

    /// Muestra el valor durante el gesto y prepara la aplicación al soltar o hacer una pausa.
    fn scroll(&mut self, kind: u32, strength: u8) {
        if self.current.is_none() || !self.panel.is_visible() {
            return;
        }
        if kind == TB_ENDTRACK {
            if !self.timer_running {
                self.commit();
            }
            return;
        }
        self.draft = Some(strength);
        self.panel.set_value(Some(strength));
        self.panel.repaint_slider();
        self.cancel_timer();

        match kind {
            TB_THUMBTRACK => {}
            TB_THUMBPOSITION => self.commit(),
            _ => {
                self.timer_running =
                    unsafe { SetTimer(self.panel.window, COMMIT_TIMER, COMMIT_DELAY_MS, None) }
                        != 0;
                if !self.timer_running {
                    self.commit();
                }
            }
        }
    }

    /// Cancela el temporizador de escritura diferida si estaba activo.
    fn cancel_timer(&mut self) {
        if self.timer_running {
            unsafe { KillTimer(self.panel.window, COMMIT_TIMER) };
            self.timer_running = false;
        }
    }

    /// Confirma el último valor elegido e inicia su escritura si el hilo está libre.
    fn commit(&mut self) {
        self.cancel_timer();
        if let Some(strength) = self.draft.take() {
            let last = self
                .pending_strength()
                .or(self.current.and_then(|snapshot| snapshot.strength));
            if last != Some(strength) {
                self.request(Operation::Apply(strength));
            }
        }
    }

    /// Devuelve la última intensidad solicitada que todavía está en el hilo de ajustes.
    fn pending_strength(&self) -> Option<u8> {
        self.in_flight
            .iter()
            .rev()
            .find_map(|operation| match operation {
                Operation::Apply(strength) => Some(*strength),
                _ => None,
            })
    }

    /// Indica si el botón de encendido está esperando el resultado de una pulsación.
    fn toggle_pending(&self) -> bool {
        self.in_flight
            .iter()
            .any(|operation| matches!(operation, Operation::Toggle))
    }

    /// Solicita una lectura o un cambio y muestra un fallo si el hilo ya no responde.
    fn request(&mut self, operation: Operation) {
        if self.backend.send(operation) {
            self.in_flight.push_back(operation);
        } else {
            self.show_error(ControlError::Registry);
        }
    }

    /// Refleja la última lectura sin reemplazar un gesto que el usuario aún no ha terminado.
    fn receive(&mut self) {
        let Ok(result) = self.backend.response.try_recv() else {
            return;
        };
        self.in_flight.pop_front();
        match result {
            Ok(snapshot) => {
                let was_unavailable = self.current.replace(snapshot).is_none();
                if self.draft.is_none() && unsafe { GetCapture() } != self.panel.slider {
                    self.panel
                        .set_strength(self.pending_strength().or(snapshot.strength));
                }
                self.panel.set_status(if snapshot.active {
                    "Activa"
                } else {
                    "Apagada · Se aplicará al activarla"
                });
                self.panel.set_enabled(true);
                self.panel.set_toggle_state(snapshot.active);
                self.panel.set_toggle_enabled(!self.toggle_pending());
                if was_unavailable && self.panel.is_foreground() {
                    self.panel.focus_slider();
                }
            }
            Err(error) if self.current.is_some() => {
                self.panel.set_status(error.message());
                self.panel.set_toggle_enabled(!self.toggle_pending());
                if self.draft.is_none() && unsafe { GetCapture() } != self.panel.slider {
                    self.panel.set_strength(
                        self.pending_strength()
                            .or(self.current.and_then(|snapshot| snapshot.strength)),
                    );
                }
            }
            Err(error) => self.show_error(error),
        }
    }

    /// Detiene los ajustes pendientes y presenta un fallo junto al acceso a Configuración.
    fn show_error(&mut self, error: ControlError) {
        self.cancel_timer();
        self.current = None;
        self.draft = None;
        self.panel.set_enabled(false);
        self.panel.set_toggle_enabled(false);
        self.panel.set_value(None);
        self.panel.set_status(error.message());
    }
}

/// Traduce mensajes del panel y sus controles a eventos del hilo principal.
unsafe extern "system" fn panel_window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if let Some(result) =
        unsafe { crate::appearance::window_message(window, message, wparam, lparam) }
    {
        return result;
    }
    let code = (wparam & 0xFFFF) as u32;
    let event = match message {
        WM_CLOSE => Event::Hide,
        WM_ACTIVATE if code == WA_INACTIVE => {
            let mut cursor = POINT::default();
            Event::Deactivate((unsafe { GetCursorPos(&mut cursor) } != 0).then_some(cursor))
        }
        WM_COMMAND
            if code as usize == SETTINGS_BUTTON_ID && (wparam >> 16) as u32 == BN_CLICKED =>
        {
            Event::Settings
        }
        WM_COMMAND if code as usize == MOON_BUTTON_ID && (wparam >> 16) as u32 == BN_CLICKED => {
            Event::Toggle
        }
        WM_HSCROLL if lparam != 0 => {
            let strength = if matches!(code, TB_THUMBTRACK | TB_THUMBPOSITION) {
                (wparam >> 16) as u16 as isize
            } else {
                send(lparam as HWND, TBM_GETPOS, 0, 0)
            }
            .clamp(0, 100) as u8;
            Event::Scroll {
                kind: code,
                strength,
            }
        }
        WM_TIMER if wparam == COMMIT_TIMER => Event::Commit,
        WM_TIMER if wparam == DEACTIVATE_TIMER => Event::DeactivateAfterClick,
        BACKEND_READY => Event::BackendReady,
        WM_DPICHANGED | WM_DISPLAYCHANGE => Event::Reposition,
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    };
    queue(event);
    0
}

/// Recibe las notificaciones de Explorer en la ventana propietaria de la bandeja.
unsafe extern "system" fn tray_window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let event = match message {
        tray::CALLBACK => match tray_event(wparam, lparam) {
            Some(event) => event,
            None => return 0,
        },
        tray::REOPEN => Event::Open(default_anchor()),
        WM_CLOSE => Event::Exit,
        WM_ACTIVATE if wparam as u16 as u32 == WA_INACTIVE => {
            tray::dismiss_menu();
            return unsafe { DefWindowProcW(window, message, wparam, lparam) };
        }
        other if other != 0 && other == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            Event::TaskbarCreated
        }
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    };
    // TrackPopupMenuEx despacha mensajes en su propio bucle hasta que se cancela.
    tray::dismiss_menu();
    queue(event);
    0
}

/// Devuelve la acción asociada a una activación de la bandeja en el formato de Explorer.
fn tray_event(wparam: WPARAM, lparam: LPARAM) -> Option<Event> {
    match (lparam & 0xFFFF) as u32 {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => Some(Event::TrayMouseDown),
        source @ (NIN_SELECT | NIN_KEYSELECT | WM_LBUTTONUP) => Some(Event::TrayClick {
            point: point_from_message(wparam),
            source,
            at: Instant::now(),
        }),
        WM_CONTEXTMENU => Some(Event::Menu),
        _ => None,
    }
}

/// Indica si uno de los botones del puntero sigue presionado durante la pérdida de foco.
fn pointer_pressed() -> bool {
    unsafe {
        GetAsyncKeyState(i32::from(VK_LBUTTON)) < 0 || GetAsyncKeyState(i32::from(VK_RBUTTON)) < 0
    }
}

/// Devuelve un punto de reserva en la pantalla principal si el icono carece de posición.
fn default_anchor() -> POINT {
    POINT {
        x: unsafe { GetSystemMetrics(SM_CXSCREEN) } - 1,
        y: unsafe { GetSystemMetrics(SM_CYSCREEN) } - 1,
    }
}

/// Extrae las coordenadas con signo que Explorer envía con la notificación de bandeja.
fn point_from_message(wparam: WPARAM) -> POINT {
    POINT {
        x: wparam as i16 as i32,
        y: (wparam >> 16) as i16 as i32,
    }
}

/// Encola el evento y despierta GetMessage aunque la notificación llegue de forma síncrona.
fn queue(event: Event) {
    EVENTS.with_borrow_mut(|events| {
        if events.is_empty() {
            unsafe { PostThreadMessageW(GetCurrentThreadId(), WAKE_EVENTS, 0, 0) };
        }
        events.push(event);
    });
}

/// Entrega el siguiente lote de eventos, si hay alguno pendiente.
fn next_events() -> Option<Vec<Event>> {
    EVENTS.with_borrow_mut(|events| (!events.is_empty()).then(|| mem::take(events)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::Receiver;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::Controls::TBM_SETPOS;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BM_CLICK, GWLP_USERDATA, GetClientRect, GetDlgItem, GetWindowLongPtrW, WM_MOUSEMOVE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GUITHREADINFO, GetGUIThreadInfo, IsWindowVisible, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
        WM_CANCELMODE, WM_QUIT,
    };

    /// Espera hasta dos segundos a que Windows refleje la condición observada.
    fn wait_for(condition: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while !condition() {
            assert!(Instant::now() < deadline, "La interfaz dejó de responder");
            thread::sleep(Duration::from_millis(15));
        }
    }

    /// Simula desde otro hilo una notificación enviada sin publicar mensajes de apoyo.
    fn notify(window: HWND, message: u32, param: isize) {
        assert_ne!(
            unsafe {
                SendMessageTimeoutW(
                    window,
                    message,
                    0,
                    param,
                    SMTO_ABORTIFHUNG,
                    1500,
                    ptr::null_mut(),
                )
            },
            0
        );
    }

    #[test]
    #[ignore = "Envía gestos a los controles reales con un servicio de ajustes en memoria"]
    /// Pulsa la pista, arrastra durante una respuesta atrasada y comprueba el botón de encendido.
    fn drags_and_toggles_with_pending_write() {
        let (request, incoming) = mpsc::channel();
        let (outgoing, response) = mpsc::channel();
        let mut app = create_app(
            |_| {
                Ok(Backend {
                    request: Some(request),
                    response,
                    worker: None,
                })
            },
            false,
        )
        .unwrap();
        let panel = app.panel.window as usize;
        let slider = app.panel.slider as usize;
        let ui = unsafe { GetCurrentThreadId() };
        let check = thread::spawn(move || {
            let result = std::panic::catch_unwind(|| {
                let panel = panel as HWND;
                let slider = slider as HWND;
                let moon = unsafe { GetDlgItem(panel, MOON_BUTTON_ID as i32) };
                let reply = |active, strength| {
                    outgoing
                        .send(Ok(Snapshot {
                            active,
                            strength: Some(strength),
                        }))
                        .unwrap();
                    unsafe { PostMessageW(panel, BACKEND_READY, 0, 0) };
                };
                let next = || incoming.recv_timeout(Duration::from_secs(2)).unwrap();
                assert!(matches!(next(), Operation::Read));
                reply(true, 50);
                wait_for(|| unsafe { IsWindowEnabled(slider) != 0 });

                let mut area = RECT::default();
                unsafe { GetClientRect(slider, &mut area) };
                let y = ((area.bottom / 2) as isize) << 16;
                let click = y | (3 * area.right / 4) as isize;
                send(slider, WM_LBUTTONDOWN, 1, click);
                let clicked = send(slider, TBM_GETPOS, 0, 0);
                assert!(
                    (75..=80).contains(&clicked),
                    "El clic dejó el valor en {clicked}"
                );
                send(slider, WM_LBUTTONUP, 0, click);
                assert_eq!(isize::from(applied(&incoming)), clicked);
                reply(true, clicked as u8);

                send(slider, WM_LBUTTONDOWN, 1, y);
                assert_eq!(send(slider, TBM_GETPOS, 0, 0), 0);
                let right = y | (area.right - 1) as isize;
                send(slider, WM_MOUSEMOVE, 1, right);
                send(slider, WM_LBUTTONUP, 0, right);
                let first = applied(&incoming);
                assert_eq!(first, 100);

                // Mantiene el segundo gesto en curso sin depender de la posición física del ratón.
                let dragged = 12;
                send(slider, TBM_SETPOS, 1, dragged);
                send(
                    panel,
                    WM_HSCROLL,
                    (dragged as usize) << 16 | TB_THUMBTRACK as usize,
                    slider as isize,
                );
                reply(true, first);
                thread::sleep(Duration::from_millis(100));
                assert_eq!(send(slider, TBM_GETPOS, 0, 0), dragged);
                send(
                    panel,
                    WM_HSCROLL,
                    (dragged as usize) << 16 | TB_THUMBPOSITION as usize,
                    slider as isize,
                );
                let second = applied(&incoming);
                assert_eq!(isize::from(second), dragged);

                send(moon, BM_CLICK, 0, 0);
                assert!(matches!(next(), Operation::Toggle));
                reply(true, second);
                reply(false, second);
                wait_for(|| unsafe {
                    IsWindowEnabled(moon) != 0 && GetWindowLongPtrW(moon, GWLP_USERDATA) == 0
                });
                assert_eq!(send(slider, TBM_GETPOS, 0, 0), dragged);

                send(moon, BM_CLICK, 0, 0);
                assert!(matches!(next(), Operation::Toggle));
                reply(true, second);
                wait_for(|| unsafe { GetWindowLongPtrW(moon, GWLP_USERDATA) != 0 });
                assert_eq!(send(slider, TBM_GETPOS, 0, 0), dragged);
            });
            unsafe { PostThreadMessageW(ui, WM_QUIT, 0, 0) };
            result
        });
        app.run_loop(true).unwrap();
        if let Err(failure) = check.join().unwrap() {
            std::panic::resume_unwind(failure);
        }
    }

    /// Devuelve la intensidad que el panel solicitó al soltar el ratón.
    fn applied(incoming: &Receiver<Operation>) -> u8 {
        match incoming.recv_timeout(Duration::from_secs(2)).unwrap() {
            Operation::Apply(strength) => strength,
            _ => panic!("Se esperaba un cambio de intensidad"),
        }
    }

    #[test]
    #[ignore = "Abre el panel y el menú en el escritorio de Windows"]
    /// Verifica que ambos clics despiertan el bucle real tras ocultar el panel varias veces.
    fn reopens_panel_and_menu_from_idle() {
        let mut app = create_app(Backend::start, true).unwrap();
        let panel = app.panel.window as usize;
        let tray = app.tray.window as usize;
        let ui = unsafe { GetCurrentThreadId() };
        let check = thread::spawn(move || {
            let result = std::panic::catch_unwind(|| {
                let panel = panel as HWND;
                let tray = tray as HWND;
                let visible = || unsafe { IsWindowVisible(panel) != 0 };
                let menu_open = || {
                    let mut info = GUITHREADINFO {
                        cbSize: mem::size_of::<GUITHREADINFO>() as u32,
                        ..Default::default()
                    };
                    unsafe { GetGUIThreadInfo(ui, &mut info) != 0 && info.hwndMenuOwner == tray }
                };
                assert!(
                    !visible(),
                    "El arranque con Windows debe quedar en la bandeja"
                );
                notify(tray, tray::CALLBACK, (WM_LBUTTONDOWN | 1 << 16) as isize);
                notify(tray, tray::CALLBACK, (WM_LBUTTONUP | 1 << 16) as isize);
                notify(tray, tray::CALLBACK, (NIN_SELECT | 1 << 16) as isize);
                wait_for(visible);
                thread::sleep(Duration::from_millis(200));
                assert!(
                    visible(),
                    "Una notificación duplicada no debe cerrar el panel"
                );
                notify(tray, tray::CALLBACK, (WM_LBUTTONDOWN | 1 << 16) as isize);
                notify(tray, tray::CALLBACK, (WM_LBUTTONUP | 1 << 16) as isize);
                notify(tray, tray::CALLBACK, (NIN_SELECT | 1 << 16) as isize);
                wait_for(|| !visible());
                thread::sleep(Duration::from_millis(200));
                assert!(
                    !visible(),
                    "Una notificación duplicada no debe volver a abrir el panel"
                );
                notify(tray, tray::CALLBACK, (WM_LBUTTONUP | 1 << 16) as isize);
                wait_for(visible);
                for action in [WM_LBUTTONUP, NIN_SELECT, NIN_KEYSELECT, NIN_SELECT] {
                    unsafe { PostMessageW(panel, WM_KEYDOWN, VK_ESCAPE as usize, 0) };
                    wait_for(|| !visible());
                    thread::sleep(Duration::from_millis(160));
                    notify(tray, tray::CALLBACK, (WM_CONTEXTMENU | 1 << 16) as isize);
                    wait_for(menu_open);
                    if action == NIN_SELECT {
                        unsafe { PostMessageW(tray, WM_CANCELMODE, 0, 0) };
                        wait_for(|| !menu_open());
                        thread::sleep(Duration::from_millis(160));
                    }
                    notify(tray, tray::CALLBACK, (action | 1 << 16) as isize);
                    wait_for(visible);
                    wait_for(|| !menu_open());
                }
            });
            unsafe {
                PostMessageW(tray as HWND, WM_CANCELMODE, 0, 0);
                PostThreadMessageW(ui, WM_QUIT, 0, 0);
            }
            result
        });
        app.run_loop(false).unwrap();
        if let Err(failure) = check.join().unwrap() {
            std::panic::resume_unwind(failure);
        }
    }

    #[test]
    /// Comprueba la apertura por ratón y teclado y la separación del menú contextual.
    fn accepts_tray_clicks_and_keyboard() {
        let point = (120usize << 16) | usize::from((-28i16) as u16);
        for action in [WM_LBUTTONUP, NIN_SELECT, NIN_KEYSELECT] {
            let event = tray_event(point, (action | 0x1_0000) as isize);
            assert!(
                matches!(event, Some(Event::TrayClick { point: POINT { x: -28, y: 120 }, source, .. }) if source == action)
            );
        }
        assert!(matches!(
            tray_event(point, WM_CONTEXTMENU as isize),
            Some(Event::Menu)
        ));
    }

    #[test]
    #[ignore = "Registra brevemente un icono en la bandeja de la sesión gráfica"]
    /// Comprueba que Windows crea los controles, carga el icono y acepta su registro.
    fn creates_panel_and_tray_icon() {
        let instance = unsafe { GetModuleHandleW(ptr::null()) };
        let mut panel =
            Panel::new(instance, Some(panel_window_proc)).expect("No se pudo crear el panel");
        let tray = Tray::new(instance, Some(tray_window_proc), false)
            .expect("No se pudo registrar el icono");

        tray.register()
            .expect("No se pudo volver a registrar el icono");
        panel.set_strength(Some(63));
        assert_eq!(send(panel.slider, TBM_GETPOS, 0, 0), 63);
        panel.show(tray.anchor(default_anchor()));
        assert_ne!(
            send(
                panel.window,
                windows_sys::Win32::UI::WindowsAndMessaging::WM_GETICON,
                windows_sys::Win32::UI::WindowsAndMessaging::ICON_SMALL as usize,
                0,
            ),
            0,
            "El botón necesita el icono del ejecutable"
        );
        crate::appearance::tests::check_slider_paint(panel.slider);
    }
}
