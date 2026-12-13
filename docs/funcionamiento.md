# Funcionamiento y comprobaciones

[Volver al README](../README.md)

## Cómo se aplica la intensidad

Al abrir el panel se leen la intensidad y el estado de luz nocturna de la sesión de Windows. La escala de la app va de 0 % (6500 K) a 100 % (1200 K). Si Windows usa su valor predeterminado, el panel lo indica hasta que el usuario elige una intensidad.

Al pulsar la pista, el deslizador se sitúa de inmediato en el punto elegido. Puedes seguir arrastrándolo con el botón pulsado. El porcentaje se actualiza durante el gesto y la app aplica el valor al soltar el botón o tras una pausa breve al usar el teclado. El botón de encendido usa el icono del ejecutable y aparece tachado cuando la luz nocturna está apagada. El cambio manual dura hasta la siguiente transición del horario de Windows.

Cuando Windows muestra el foco del teclado, el deslizador lo indica con un aro alrededor del control que se mueve.

El control directo usa `win-nightlight-lib` para leer y actualizar la configuración del usuario en CloudStore. Si la luz está activa, solicita una vista previa breve para que Windows aplique el tono. Cada aplicación del cambio termina esa vista previa. Cuando el filtro está apagado, se guarda la intensidad para la próxima activación.

Una actualización de Windows o un controlador de pantalla pueden afectar al control directo. Si el panel no puede hacer la lectura inicial, muestra un aviso y deja disponible **Ajustes**. Si falla una escritura, el panel muestra el error y permite volver a intentarlo. Si fallara el cierre de la vista previa, mueve y suelta el deslizador de la página de configuración de Windows para finalizarla.

## Comprobaciones automáticas

Ejecuta estos comandos desde la carpeta del proyecto:

```powershell
make fmt-check
make lint
make test
```

Para las pruebas específicas de la sesión de Windows, ejecuta desde la misma carpeta estos comandos con Cargo disponible en el `PATH`:

```powershell
cargo test --locked --target x86_64-pc-windows-msvc -- --include-ignored --test-threads=1
```

Las pruebas gráficas registran un icono temporal, leen la configuración real y comprueban el dibujo del deslizador con paletas clara y oscura en memoria. Una prueba arrastra el deslizador nativo mientras llega una respuesta anterior y acciona el botón de encendido dos veces con ajustes simulados. Las pruebas de bandeja comprueban cuatro reaperturas del panel y el fondo claro y oscuro de la ventana del menú, sin cambiar el tema de Windows.

En Windows 10 22H2 se verificaron la lectura, el registro del icono y la escritura con la luz nocturna activa. La prueba recuperó la temperatura original y comprobó el horario y el estado de encendido. Quedan pendientes la comprobación visual del tono, la prueba de escritorio con el filtro apagado y la comprobación en Windows 11.

## Comprobación en el escritorio

1. Anota el estado, el horario y la intensidad en Configuración de Windows.
2. Con la luz nocturna activa, ajusta la intensidad desde la luna y comprueba el tono de la pantalla. Abre Configuración y comprueba que la intensidad se guardó.
3. Pulsa la luna para apagar la luz nocturna. Cambia la intensidad con el filtro apagado y pulsa otra vez la luna para comprobar que se aplica al encenderlo. Ajusta también el deslizador oficial y vuelve a abrir el panel para comprobar que recoge el cambio.
4. Abre el panel con un clic izquierdo en el icono de la bandeja. El segundo clic debe cerrarlo. Vuelve a abrirlo, ciérralo con `Esc` y comprueba que ejecutar la app otra vez muestra el panel.
5. Haz clic derecho en la luna y comprueba **Abrir**, **Configuración de luz nocturna** y **Salir**. Comprueba que el menú se puede volver a abrir después de cerrarlo. Recupera los valores iniciales en Configuración.
6. Cambia el modo de Windows en Personalización y vuelve a abrir el panel. Comprueba el fondo, el texto, el tramo de intensidad y la legibilidad del porcentaje. Si usas un tema de alto contraste, el panel debe respetar sus colores.

## Instalación e inicio de sesión

`WindowsNightLightWidgetSetup.exe` instala la app en `%LOCALAPPDATA%\Programs\WindowsNightLightWidget`. Si encuentra una instalación anterior, utiliza la carpeta registrada y conserva la selección de arranque. Si el componente **Iniciar con Windows** está seleccionado, Windows ejecutará `WindowsNightLightWidget.exe --startup` al iniciar sesión. Ese modo muestra el icono de la bandeja y espera a que el usuario abra el panel. El desinstalador elimina la entrada de inicio, el acceso directo y los archivos instalados.
