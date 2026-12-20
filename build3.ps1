# Збирає Opti 3 (Rust) і кладе Opti3.exe поруч із цим скриптом.
# Usage:  powershell -ExecutionPolicy Bypass -File build3.ps1 [-NoTests] [-Arch x64|x86|arm64]
#
# Лінкер MinGW не вміє шляхів із не-ASCII символами (тека «Своє»), тому проміжні
# файли збірки лежать у \opti-build на диску проєкту (D:\opti-build), а не всередині нього.
#
# x86 і ARM64 збирає llvm-mingw (%LOCALAPPDATA%\llvm-mingw або $env:LLVM_MINGW) — потрібні
# цілі Rust: rustup target add i686-pc-windows-gnullvm aarch64-pc-windows-gnullvm.
# Тести й clippy для них не запускаються; exe — Opti3-x86.exe і Opti3-arm64.exe.
param([switch]$NoTests, [ValidateSet("x64", "x86", "arm64")][string]$Arch = "x64")

$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
$env:CARGO_TARGET_DIR = Join-Path (Split-Path $root -Qualifier) "opti-build"

$triple = @{ x86 = "i686-pc-windows-gnullvm"; arm64 = "aarch64-pc-windows-gnullvm" }[$Arch]
if ($triple) {
    $llvm = if ($env:LLVM_MINGW) { $env:LLVM_MINGW } else { Join-Path $env:LOCALAPPDATA "llvm-mingw" }
    if (-not (Test-Path (Join-Path $llvm "bin\clang.exe"))) { throw "llvm-mingw not found in $llvm" }
    # У кінець: build-скрипти (x64) мають і далі брати свій gcc, а не обгортку llvm-mingw.
    $env:PATH = $env:PATH + ";" + (Join-Path $llvm "bin")
}

Push-Location $root
try {
    if (-not $NoTests -and -not $triple) {
        Write-Host "Tests..."
        cargo test --workspace --quiet
        if ($LASTEXITCODE -ne 0) { throw "Tests failed - build aborted" }
        cargo clippy --workspace --all-targets --quiet -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw "Clippy found problems - build aborted" }
    }
    Write-Host "Building Opti3.exe ($Arch)..."
    if ($triple) { cargo build --release -p opti-app --target $triple }
    else { cargo build --release -p opti-app }
    if ($LASTEXITCODE -ne 0) { throw "Build failed" }
} finally {
    Pop-Location
}

if ($triple) {
    $built = Join-Path $env:CARGO_TARGET_DIR "$triple\release\Opti.exe"
    $target = Join-Path $root "Opti3-$Arch.exe"
} else {
    $built = Join-Path $env:CARGO_TARGET_DIR "release\Opti.exe"
    $target = Join-Path $root "Opti3.exe"
}
if (Test-Path $target) {
    # Запущений exe заблоковано, але його можна перейменувати.
    try { [IO.File]::OpenWrite($target).Close() }
    catch {
        & $target --quit
        Start-Sleep -Milliseconds 800
    }
}
Copy-Item $built $target -Force
$exe = Get-Item $target
Write-Host ("Done: {0} ({1:N1} MB)" -f $exe.FullName, ($exe.Length / 1MB))
