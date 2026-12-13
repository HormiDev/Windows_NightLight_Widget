.DEFAULT_GOAL := all
.NOTPARALLEL:

# CARGO puede indicar otra instalación. Por defecto se usa la local si existe.
ifeq ($(origin CARGO),undefined)
ifneq ($(wildcard .devtools/cargo/bin/cargo.exe),)
CARGO := .devtools\cargo\bin\cargo.exe
export CARGO_HOME := $(CURDIR)/.devtools/cargo
export RUSTUP_HOME := $(CURDIR)/.devtools/rustup
else
CARGO := cargo
endif
endif

# MAKENSIS admite el compilador de NSIS portátil o una instalación en el PATH.
ifeq ($(origin MAKENSIS),undefined)
ifneq ($(wildcard .devtools/nsis-3.12/makensis.exe),)
MAKENSIS := .devtools\nsis-3.12\makensis.exe
else
MAKENSIS := makensis.exe
endif
endif

POWERSHELL ?= powershell.exe
POWERSHELL_COMMAND := "$(POWERSHELL)" -NoLogo -NoProfile -NonInteractive -Command
WINDOWS_TARGET := x86_64-pc-windows-msvc
APP_BIN := WindowsNightLightWidget
SETUP_BIN := $(APP_BIN)Setup
CARGO_TARGET := --target $(WINDOWS_TARGET) --target-dir target
export LUZ_BUILD_CARGO := $(CARGO)
export LUZ_BUILD_CONFIRM := $(CONFIRM)
export LUZ_BUILD_MAKEFILE := $(MAKEFILE_LIST)
export LUZ_BUILD_MAKENSIS := $(MAKENSIS)

.PHONY: all build release installer test lint fmt-check clean fclean re help

# Verifica la carpeta del proyecto antes de operar sobre sus salidas.
define VERIFY_PROJECT_ROOT
  $$ErrorActionPreference = 'Stop';
  $$root = (Get-Location).ProviderPath;
  $$makefile = Get-Item -LiteralPath $$env:LUZ_BUILD_MAKEFILE.Trim() -Force;
  if ($$makefile.DirectoryName -ne $$root -or ($$makefile.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'Ejecuta GNU Make desde la carpeta que contiene este Makefile.'
  };
endef

# Resuelve las salidas desde el proyecto. La función recibe una ruta propia y su tipo esperado.
define OUTPUT_PATHS
  $(VERIFY_PROJECT_ROOT)
  $$target = Join-Path $$root 'target';
  $$dist = Join-Path $$root 'dist';
  function Assert-OutputPath([string]$$path, [bool]$$directory) {
    try { $$item = Get-Item -LiteralPath $$path -Force }
    catch [System.Management.Automation.ItemNotFoundException] { return }
    if ($$item.PSIsContainer -ne $$directory -or ($$item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
      throw ('Ruta de salida no admitida: ' + $$path)
    }
  };
endef

# Calcula el SHA-256 del archivo indicado.
define HASH_ARTIFACT
  function Get-ArtifactHash([string]$$path) {
    $$hash = [Security.Cryptography.SHA256]::Create();
    try {
      $$stream = [IO.File]::OpenRead($$path);
      try { [BitConverter]::ToString($$hash.ComputeHash($$stream)) }
      finally { $$stream.Dispose() }
    } finally { $$hash.Dispose() }
  };
endef

# Actualiza los archivos generados cuando cambia su SHA-256.
define COPY_DELIVERY
  $(OUTPUT_PATHS)
  $(HASH_ARTIFACT)
  Assert-OutputPath $$dist $$true;
  if (-not (Test-Path -LiteralPath $$dist)) { New-Item -ItemType Directory -Path $$dist | Out-Null };
  $$sources = @{ '$(APP_BIN).exe' = 'target/$(WINDOWS_TARGET)/release/$(APP_BIN).exe'; 'TERCEROS.txt' = 'TERCEROS.txt' };
  foreach ($$name in $$sources.Keys) {
    $$source = Join-Path $$root $$sources[$$name];
    $$output = Join-Path $$dist $$name;
    Assert-OutputPath $$output $$false;
    if (-not (Test-Path -LiteralPath $$output) -or
        (Get-ArtifactHash $$source) -ne (Get-ArtifactHash $$output)) {
      Copy-Item -LiteralPath $$source -Destination $$output -Force
    }
  }
endef

# Recompila el instalador solo si cambian sus entradas o la entrega.
define BUILD_INSTALLER
  $(OUTPUT_PATHS)
  $(HASH_ARTIFACT)
  Assert-OutputPath $$target $$true;
  Assert-OutputPath $$dist $$true;
  if (-not (Test-Path -LiteralPath $$dist)) { New-Item -ItemType Directory -Path $$dist | Out-Null };
  $$source = Join-Path $$root 'installer/setup.nsi';
  $$exe = Join-Path $$target '$(WINDOWS_TARGET)/release/$(APP_BIN).exe';
  $$output = Join-Path $$dist '$(SETUP_BIN).exe';
  $$temp = Join-Path $$target '$(SETUP_BIN).exe';
  $$stamp = Join-Path $$target '$(SETUP_BIN).sha256';
  foreach ($$path in $$output, $$temp, $$stamp) { Assert-OutputPath $$path $$false };
  $$tool = (Get-Command -Name $$env:LUZ_BUILD_MAKENSIS -CommandType Application).Source;
  $$inputs = $$source, $$exe, 'assets/luz-nocturna.ico', 'TERCEROS.txt', 'Cargo.toml', $$tool;
  $$fingerprint = ($$inputs | ForEach-Object { Get-ArtifactHash $$_ }) -join '/';
  if ((Test-Path -LiteralPath $$output) -and (Test-Path -LiteralPath $$stamp) -and
      ([IO.File]::ReadAllText($$stamp) -eq ($$fingerprint + (Get-ArtifactHash $$output)))) { return };
  $$version = (Select-String -LiteralPath 'Cargo.toml' -Pattern '^version\s*=' | Select-Object -First 1).Line;
  $$version = ($$version -replace '^version\s*=\s*', '').Trim().Trim([char]34);
  & $$tool /WX /V2 /INPUTCHARSET UTF8 ('/DAPP_BINARY=' + $$exe) ('/DAPP_VERSION=' + $$version) ('/DOUTPUT_FILE=' + $$temp) $$source;
  if ($$LASTEXITCODE -ne 0) { exit $$LASTEXITCODE };
  Copy-Item -LiteralPath $$temp -Destination $$output -Force;
  [IO.File]::WriteAllText($$stamp, ($$fingerprint + (Get-ArtifactHash $$output)));
endef

# Limpia solo el directorio de trabajo de Cargo tras validar su ruta absoluta.
define CLEAN_CARGO
  Assert-OutputPath $$target $$true;
  & $$env:LUZ_BUILD_CARGO clean --target-dir $$target;
  if ($$LASTEXITCODE -ne 0) { exit $$LASTEXITCODE };
endef

# Exige confirmación antes de limpiar y conserva los archivos ajenos en dist.
define CLEAN_DELIVERY
  if ($$env:LUZ_BUILD_CONFIRM -cne 'YES') {
    throw 'fclean requiere CONFIRM=YES. Limpia target y retira $(APP_BIN).exe, $(SETUP_BIN).exe y TERCEROS.txt de dist.'
  };
  $(OUTPUT_PATHS)
  Assert-OutputPath $$dist $$true;
  $$files = (Join-Path $$dist '$(APP_BIN).exe'), (Join-Path $$dist '$(SETUP_BIN).exe'), (Join-Path $$dist 'TERCEROS.txt');
  foreach ($$file in $$files) { Assert-OutputPath $$file $$false };
  $(CLEAN_CARGO)
  foreach ($$file in $$files) {
    if (Test-Path -LiteralPath $$file) { Remove-Item -LiteralPath $$file -Force }
  }
endef

# Cargo decide si debe recompilar. Cada entrega usa la compilación de destino.
release:
	@"$(CARGO)" build --release --locked $(CARGO_TARGET)

all: release
	@$(POWERSHELL_COMMAND) "$(strip $(COPY_DELIVERY))"

build: all

# Crea el instalador para el usuario actual con el ejecutable recién compilado.
installer: release
	@$(POWERSHELL_COMMAND) "$(strip $(BUILD_INSTALLER))"

# Ejecuta las pruebas y las comprobaciones sin modificar los fuentes.
test:
	@"$(CARGO)" test --locked $(CARGO_TARGET)

lint:
	@"$(CARGO)" clippy --locked $(CARGO_TARGET) --all-targets -- -D warnings

fmt-check:
	@"$(CARGO)" fmt --all -- --check

# Limpia target y conserva las entregas de dist.
clean:
	@$(POWERSHELL_COMMAND) "$(strip $(OUTPUT_PATHS) $(CLEAN_CARGO))"

fclean:
	@$(POWERSHELL_COMMAND) "$(strip $(CLEAN_DELIVERY))"

# Reconstruye en dos fases, incluso con make -j.
re:
	@$(POWERSHELL_COMMAND) "$(strip $(VERIFY_PROJECT_ROOT))"
	@$(MAKE) clean
	@$(MAKE) all

help:
	@echo make [all, build]   Compila y genera dist/$(APP_BIN).exe y dist/TERCEROS.txt.
	@echo make installer     Genera dist/$(SETUP_BIN).exe con NSIS.
	@echo make test          Ejecuta las pruebas de Cargo.
	@echo make lint          Ejecuta Clippy.
	@echo make fmt-check     Comprueba el formato de Rust.
	@echo make clean         Limpia target y conserva dist.
	@echo make fclean CONFIRM=YES   Limpia target y los tres archivos generados en dist.
	@echo make re            Limpia target y recompila.
	@echo Requisitos         GNU Make, PowerShell, Rust para Windows x64, MSVC y Windows SDK.
	@echo Variables          CARGO, POWERSHELL y MAKENSIS permiten elegir las herramientas.
