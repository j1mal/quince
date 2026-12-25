@echo off
title Quince - Add a modpack
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0tools\add-pack.ps1" %*
echo.
pause
