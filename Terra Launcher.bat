@echo off
rem Terra Launcher - spusteni a aktualizace enginu z GitHubu
start "" powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "%~dp0launcher\TerraLauncher.ps1"
