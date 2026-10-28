@echo off
rem Opti GPU auto-restart menu. Pass arguments through, e.g.: GpuAutoRestart.cmd -Action Disable
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0GpuAutoRestart.ps1" %*
