<#
    Opti — автоматичний перезапуск графічного драйвера після входу в Windows.

    Запуск без параметрів відкриває меню. Команди:
        -Action Enable      увімкнути автоперезапуск (через Планувальник завдань)
        -Action Disable     вимкнути (завдання лишається, його можна знову увімкнути)
        -Action Remove      видалити повністю
        -Action RestartNow  перезапустити драйвер зараз
        -Action Status      показати стан
        -Action List        показати відеоадаптери, які будуть перезапущені (нічого не змінює)
        -Delay <секунди>    затримка після входу (за замовчуванням 15)

    Перезапуск виконується через "pnputil /restart-device" (Windows 10 2004 і новіші).
    Під час перезапуску екран на 1–3 секунди гасне — це нормально.
#>
param(
    [ValidateSet('Menu', 'Enable', 'Disable', 'Remove', 'RestartNow', 'Status', 'List', 'Worker')]
    [string]$Action = 'Menu',
    [ValidateRange(0, 600)]
    [int]$Delay = 15
)

$TaskPath = '\Opti\'
$TaskName = 'GPU Driver Auto-Restart'
$InstallDir = Join-Path $env:ProgramFiles 'Opti'
$InstalledScript = Join-Path $InstallDir 'GpuAutoRestart.ps1'
$DataDir = Join-Path $env:ProgramData 'Opti'
$StateFile = Join-Path $DataDir 'gpu-autorestart.json'
$LogFile = Join-Path $DataDir 'gpu-restart.log'

function Test-Admin {
    $id = [Security.Principal.WindowsIdentity]::GetCurrent()
    ([Security.Principal.WindowsPrincipal]$id).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Write-Log([string]$Message) {
    New-Item -ItemType Directory -Force -Path $DataDir | Out-Null
    $line = '{0:yyyy-MM-dd HH:mm:ss}  {1}' -f (Get-Date), $Message
    Add-Content -LiteralPath $LogFile -Value $line -Encoding UTF8
    # журнал не росте безкінечно — лишаємо останні 300 рядків
    $lines = @(Get-Content -LiteralPath $LogFile -Encoding UTF8)
    if ($lines.Count -gt 400) { $lines[-300..-1] | Set-Content -LiteralPath $LogFile -Encoding UTF8 }
}

function Save-State([bool]$Enabled) {
    New-Item -ItemType Directory -Force -Path $DataDir | Out-Null
    @{ enabled = $Enabled; delay = $Delay; updated = (Get-Date -Format s) } |
        ConvertTo-Json | Set-Content -LiteralPath $StateFile -Encoding UTF8
}

function Get-GpuDevices {
    # лише фізичні відеоадаптери (PCI), без віртуальних і «Базового адаптера Microsoft»
    @(Get-PnpDevice -Class Display -PresentOnly -ErrorAction SilentlyContinue |
        Where-Object { $_.InstanceId -like 'PCI\*' })
}

function Restart-Gpu {
    $devices = Get-GpuDevices
    if ($devices.Count -eq 0) {
        Write-Log 'Відеоадаптерів не знайдено'
        return 1
    }
    $failed = 0
    foreach ($d in $devices) {
        $out = & pnputil.exe /restart-device "$($d.InstanceId)" 2>&1
        if ($LASTEXITCODE -eq 0 -or $LASTEXITCODE -eq 3010) {
            Write-Log "Перезапущено: $($d.FriendlyName)"
        } else {
            $failed++
            Write-Log "ПОМИЛКА ($LASTEXITCODE) $($d.FriendlyName): $(($out | Out-String).Trim())"
        }
        Start-Sleep -Seconds 2
    }
    return $failed
}

function Get-AutoTask {
    Get-ScheduledTask -TaskPath $TaskPath -TaskName $TaskName -ErrorAction SilentlyContinue
}

function Enable-AutoRestart {
    New-Item -ItemType Directory -Force -Path $InstallDir, $DataDir | Out-Null
    # завдання виконується від SYSTEM, тому скрипт лежить у Program Files, куди користувачі не можуть писати
    if ($PSCommandPath -ne $InstalledScript) {
        Copy-Item -LiteralPath $PSCommandPath -Destination $InstalledScript -Force
    }
    $arguments = "-NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden " +
                 "-File `"$InstalledScript`" -Action Worker"
    $taskAction = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument $arguments
    $trigger = New-ScheduledTaskTrigger -AtLogOn
    $trigger.Delay = "PT${Delay}S"
    $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
        -ExecutionTimeLimit (New-TimeSpan -Minutes 5) -MultipleInstances IgnoreNew
    Register-ScheduledTask -TaskPath $TaskPath -TaskName $TaskName -Action $taskAction -Trigger $trigger `
        -Principal $principal -Settings $settings -Force `
        -Description 'Opti: перезапуск графічного драйвера після входу в Windows' | Out-Null
    Save-State $true
    Write-Log "Автоперезапуск увімкнено (затримка $Delay с)"
}

function Disable-AutoRestart {
    if (Get-AutoTask) { Disable-ScheduledTask -TaskPath $TaskPath -TaskName $TaskName | Out-Null }
    Save-State $false
    Write-Log 'Автоперезапуск вимкнено'
}

function Remove-AutoRestart {
    if (Get-AutoTask) { Unregister-ScheduledTask -TaskPath $TaskPath -TaskName $TaskName -Confirm:$false }
    Remove-Item -LiteralPath $InstalledScript, $StateFile -Force -ErrorAction SilentlyContinue
    Write-Log 'Автоперезапуск видалено'
}

function Show-Status {
    $task = Get-AutoTask
    if (-not $task) {
        Write-Host '  Автоперезапуск: не встановлено' -ForegroundColor DarkGray
    } elseif ($task.State -eq 'Disabled') {
        Write-Host '  Автоперезапуск: ВИМКНЕНО' -ForegroundColor Yellow
    } else {
        $delay = $task.Triggers[0].Delay -replace '^PT', '' -replace 'S$', ' с'
        Write-Host "  Автоперезапуск: УВІМКНЕНО (через $delay після входу)" -ForegroundColor Green
    }
    Write-Host ''
    Write-Host '  Відеоадаптери:'
    foreach ($d in Get-GpuDevices) { Write-Host "    • $($d.FriendlyName)" }
    if (Test-Path -LiteralPath $LogFile) {
        Write-Host ''
        Write-Host '  Останні записи журналу:'
        Get-Content -LiteralPath $LogFile -Encoding UTF8 -Tail 5 | ForEach-Object { Write-Host "    $_" -ForegroundColor DarkGray }
    }
}

# ---------------------------------------------------------------- запуск

if ($Action -eq 'List') {
    Get-GpuDevices | Select-Object FriendlyName, Status, InstanceId | ConvertTo-Json -Compress
    exit 0
}

# усе інше потребує прав адміністратора — перезапускаємо себе з UAC
if (-not (Test-Admin)) {
    $argList = "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`" -Action $Action -Delay $Delay"
    $p = Start-Process powershell.exe -Verb RunAs -ArgumentList $argList -Wait -PassThru
    exit $p.ExitCode
}

try {
    switch ($Action) {
        'Worker' {
            Write-Log 'Вхід у Windows — перезапуск графічного драйвера'
            exit (Restart-Gpu)
        }
        'Enable' { Enable-AutoRestart; exit 0 }
        'Disable' { Disable-AutoRestart; exit 0 }
        'Remove' { Remove-AutoRestart; exit 0 }
        'RestartNow' {
            Write-Log 'Ручний перезапуск графічного драйвера'
            exit (Restart-Gpu)
        }
        'Status' { Show-Status; exit 0 }
    }

    # меню
    while ($true) {
        Clear-Host
        Write-Host ''
        Write-Host '  Opti — автоперезапуск графічного драйвера' -ForegroundColor Cyan
        Write-Host '  ─────────────────────────────────────────'
        Show-Status
        Write-Host ''
        Write-Host '  [1] Увімкнути автоперезапуск після входу в Windows'
        Write-Host '  [2] Вимкнути автоперезапуск'
        Write-Host '  [3] Перезапустити драйвер зараз'
        Write-Host '  [4] Видалити повністю'
        Write-Host '  [0] Вихід'
        Write-Host ''
        switch (Read-Host '  Ваш вибір') {
            '1' { Enable-AutoRestart }
            '2' { Disable-AutoRestart }
            '3' {
                Write-Host '  Перезапуск… екран може на мить згаснути.' -ForegroundColor Yellow
                Write-Log 'Ручний перезапуск графічного драйвера'
                Restart-Gpu | Out-Null
            }
            '4' { Remove-AutoRestart }
            '0' { exit 0 }
        }
    }
} catch {
    Write-Log "ПОМИЛКА: $($_.Exception.Message)"
    Write-Error $_
    exit 1
}
