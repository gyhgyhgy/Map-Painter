@echo off
chcp 65001 >nul
cd /d "%~dp0"
title Map Painter — Rust Edition

if exist "target\release\map_painter_rust.exe" (
    xcopy /Y /D "target\release\map_painter_rust.exe" "." >nul 2>&1
    start "" "map_painter_rust.exe"
    exit /b 0
)

if exist "map_painter_rust.exe" (
    start "" "map_painter_rust.exe"
    exit /b 0
)

echo [INFO] Исполняемый файл не найден, выполняем сборку release...
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
cargo +stable-x86_64-pc-windows-gnu build --release
if %ERRORLEVEL% NEQ 0 (
    echo [ОШИБКА] Не удалось собрать проект.
    pause
    exit /b 1
)
copy /Y "target\release\map_painter_rust.exe" "map_painter_rust.exe" >nul
start "" "map_painter_rust.exe"
