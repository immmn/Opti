# Builds Opti.exe (single file, no console, with icon) and the OptiSetup.exe installer.
# Usage:  powershell -ExecutionPolicy Bypass -File build.ps1 [-Python <path>] [-NoCoverage]
param([string]$Python = "", [switch]$NoCoverage)

$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
$work = Join-Path $root ".build"
$venv = Join-Path $work "venv"

if (-not $Python) {
    $default = Join-Path $env:LOCALAPPDATA "Programs\Python\Python312\python.exe"
    $Python = if (Test-Path $default) { $default } else { "python" }
}

if (-not (Test-Path (Join-Path $venv "Scripts\python.exe"))) {
    Write-Host "Creating build environment..."
    & $Python -m venv $venv
}
$py = Join-Path $venv "Scripts\python.exe"
& $py -m pip install --quiet --disable-pip-version-check pyinstaller pillow psutil pystray coverage

# Тести й покриття — одним проходом, окремим процесом на модуль.
# Раніше build.ps1 спершу проганяв увесь набір звичайно (tests\run_all.py --each), а потім
# ще раз той самий набір під трекером coverage. Другий прохід теж виконує всі тести,
# тож половина часу збірки йшла на дублювання. Тепер окремий звичайний прогін лишається
# лише тоді, коли coverage не потрібен (-NoCoverage) або коли модуль впав.
#
# Чому процес на модуль: в одному процесі набір Tk-модулів обвалює процес аварійно Tcl
# приблизно завжди — "Tcl_AsyncDelete: async handler deleted by the wrong thread".
# Пороговий ефект: будь-яка половина модулів проходить, повний набір ні.
$mods = (& $py tests\run_all.py --list-modules).Trim() -split "\s+"

Push-Location $root
if ($NoCoverage) {
    Write-Host "Running tests (without coverage)..."
    & $py tests\run_all.py --each
    if ($LASTEXITCODE -ne 0) { Pop-Location; throw "Tests failed - build aborted" }
} else {
    Write-Host "Running tests and measuring coverage..."
    & $py -m coverage erase
    foreach ($m in $mods) {
        & $py -m coverage run -p -m unittest $m | Out-Null
        if ($LASTEXITCODE -ne 0) {
            # Модуль упав під трекером: повторюємо без нього, щоб відрізнити збій теста
            # від артефакту вимірювання.
            Write-Host "  $m failed under coverage - retrying without the tracker"
            & $py -m unittest $m | Out-Null
            if ($LASTEXITCODE -ne 0) { Pop-Location; throw "Tests failed in $m" }
        }
    }
    & $py -m coverage combine | Out-Null
    & $py -m coverage report | Select-Object -Last 1
}
Pop-Location

# A running Opti.exe is locked, but Windows allows renaming it: the running copy keeps working,
# the new build takes its place, and the new Opti removes Opti.old.exe on its next start.
$target = Join-Path $root "Opti.exe"
if (Test-Path $target) {
    try { [IO.File]::OpenWrite($target).Close() }
    catch {
        $old = Join-Path $root "Opti.old.exe"
        if (Test-Path $old) { Remove-Item $old -Force -ErrorAction SilentlyContinue }
        Rename-Item $target "Opti.old.exe"
        Write-Host "Opti.exe is running - renamed it to Opti.old.exe"
    }
}

Write-Host "Building Opti.exe..."
& $py -m PyInstaller --noconfirm --onefile --windowed --name "Opti" `
    --icon (Join-Path $root "icon.ico") `
    --add-data "$(Join-Path $root 'icon.ico');." `
    --add-data "$(Join-Path $root 'gpu-autorestart\GpuAutoRestart.ps1');gpu-autorestart" `
    --add-data "$(Join-Path $root 'cursors');cursors" `
    --add-data "$(Join-Path $root 'opti\locales');opti/locales" `
    --hidden-import pystray._win32 `
    --splash (Join-Path $root "splash.png") `
    --distpath $root --workpath (Join-Path $work "pyinstaller") --specpath $work `
    --log-level WARN (Join-Path $root "opti.py")
if ($LASTEXITCODE -ne 0) { throw "PyInstaller failed" }

$exe = Get-Item (Join-Path $root "Opti.exe")
Write-Host ("Done: {0} ({1:N1} MB)" -f $exe.FullName, ($exe.Length / 1MB))

# Installer: OptiSetup.exe carries the freshly built Opti.exe inside and installs it for the current user.
Write-Host "Building OptiSetup.exe..."
& $py -m PyInstaller --noconfirm --onefile --windowed --name "OptiSetup" `
    --icon (Join-Path $root "icon.ico") `
    --add-data "$(Join-Path $root 'icon.ico');." `
    --add-data "$(Join-Path $root 'Opti.exe');." `
    --exclude-module psutil --exclude-module pystray `
    --distpath $root --workpath (Join-Path $work "pyinstaller") --specpath $work `
    --log-level WARN (Join-Path $root "opti_setup.py")
if ($LASTEXITCODE -ne 0) { throw "PyInstaller failed (setup)" }

$setup = Get-Item (Join-Path $root "OptiSetup.exe")
Write-Host ("Done: {0} ({1:N1} MB)" -f $setup.FullName, ($setup.Length / 1MB))
