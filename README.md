# Windows NightLight Widget

Windows NightLight Widget ajusta la intensidad de la luz nocturna de Windows desde un icono de luna en el área de notificación de la barra de tareas. Está disponible con instalador y como ejecutable portátil.

## Inicio rápido

1. Ejecuta `WindowsNightLightWidgetSetup.exe` y mantén marcada la opción **Iniciar con Windows** para arrancar en la bandeja al iniciar sesión. Al finalizar, **Abrir Windows NightLight Widget** muestra el panel. Para usar la edición portátil, abre `WindowsNightLightWidget.exe`.
2. Haz clic en cualquier punto del deslizador de intensidad para ir a ese valor. También puedes arrastrarlo o usar las flechas del teclado. El extremo derecho aplica el tono más cálido. Pulsa el icono dentro del panel para apagar o encender el filtro. La intensidad se conserva al apagarlo.
3. Haz clic izquierdo en el icono de la bandeja para abrir o cerrar el panel. También puedes ocultarlo con `Esc` o haciendo clic fuera.
4. Haz clic derecho en la luna para abrir el menú clásico con **Abrir**, **Configuración de luz nocturna** y **Salir**. El menú se alinea a la derecha y usa el tema de la barra de tareas.

Si la luna aparece bajo la flecha `^`, abre ese menú y arrastra el icono a la parte visible del área de notificación. Windows decide su posición en la barra.

El panel aparece en la esquina inferior derecha, pegado al borde superior de la barra de tareas cuando esta está abajo. Si Windows tiene activados los efectos de animación, el panel sube desde ese borde. Sigue el modo claro u oscuro de la barra, el color de énfasis y los colores de alto contraste. La cifra junto al deslizador indica la intensidad. **Auto** indica que Windows usa su valor predeterminado. El botón **Ajustes** abre la configuración oficial de luz nocturna.

El instalador usa la cuenta actual y añade un acceso al menú Inicio. Para cambiar el arranque automático, abre **Configuración → Aplicaciones → Inicio**. Para quitar la instalación, busca **Windows NightLight Widget** en la lista de aplicaciones de Windows.

## Requisitos

El ejecutable está dirigido a Windows 10 22H2 x64 con la luz nocturna disponible. Usa los componentes incluidos en Windows y se ejecuta con los permisos del usuario actual.

Para compilar con `make` se necesitan GNU Make para Windows, PowerShell, Rust con Cargo 1.100 o posterior, el destino `x86_64-pc-windows-msvc` y Visual Studio Build Tools con las herramientas de C++ para x64 y Windows SDK.

## Compilación

Desde la carpeta del proyecto, ejecuta en PowerShell:

```powershell
make
.\dist\WindowsNightLightWidget.exe
```

El Makefile usa Cargo, que recompila solo si cambian las entradas. El ejecutable portátil y los avisos de licencia quedan en `dist`. Si está disponible la instalación de Rust del proyecto en `.devtools`, el Makefile la utiliza automáticamente. También puedes elegir otro ejecutable de Cargo con `make CARGO=cargo` o indicar su ruta.

Para generar `dist/WindowsNightLightWidgetSetup.exe`, ejecuta `make installer`. Este objetivo usa el compilador de NSIS 3, disponible como `makensis.exe` en el `PATH`, en `.devtools/nsis-3.12` o en la ruta indicada con `MAKENSIS`.

- `make test`, `make lint` y `make fmt-check` ejecutan las comprobaciones.
- `make clean` limpia `target` y conserva la entrega en `dist`.
- `make re` limpia `target` y recompila.
- `make fclean CONFIRM=YES` limpia `target` y retira de `dist` el portátil, el instalador y los avisos de licencia.
- `make help` muestra los objetivos y requisitos.

## Documentación

- [Funcionamiento y comprobaciones](docs/funcionamiento.md) explica el acceso a la luz nocturna y cómo verificarlo.
- [Avisos de terceros](TERCEROS.txt) recoge la licencia de las bibliotecas incorporadas.
- [Repositorio en GitHub](https://github.com/HormiDev/Windows_NightLight_Widget)
