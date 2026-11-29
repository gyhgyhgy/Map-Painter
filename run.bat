@echo off
chcp 65001 >nul
title Map Painter - Launcher
echo ========================================================
echo  Запуск интерактивного редактора карт Map Painter...
echo ========================================================

:: 1. Проверка наличия команды python или py
python --version >nul 2>&1
if %ERRORLEVEL% EQU 0 (
    set PY_CMD=python
    goto CHECK_LIBS
)

py --version >nul 2>&1
if %ERRORLEVEL% EQU 0 (
    set PY_CMD=py
    goto CHECK_LIBS
)

echo.
echo [ОШИБКА] Python не найден на вашем компьютере!
echo.
echo Что нужно сделать:
echo 1. Скачайте Python с официального сайта: https://www.python.org/downloads/
echo 2. В самом ПЕРВОМ окне установщика ОБЯЗАТЕЛЬНО поставьте галочку:
echo    [v] Add python.exe to PATH
echo 3. После завершения установки снова запустите этот файл (run.bat).
echo.
pause
exit /b 1

:CHECK_LIBS
:: 2. Проверка библиотек Pillow и NumPy
%PY_CMD% -c "import PIL, numpy" >nul 2>&1
if %ERRORLEVEL% NEQ 0 (
    echo.
    echo Необходимые библиотеки не найдены. Устанавливаем (Pillow, NumPy)...
    echo Пожалуйста, подождите несколько секунд...
    echo.
    %PY_CMD% -m pip install pillow numpy
    if %ERRORLEVEL% NEQ 0 (
        echo.
        echo [ОШИБКА] Не удалось автоматически установить библиотеки через pip.
        echo Попробуйте открыть командную строку (cmd) и выполнить:
        echo   %PY_CMD% -m pip install --user pillow numpy
        echo.
        pause
        exit /b 1
    )
    echo Библиотеки успешно установлены!
    echo.
)

:: 3. Запуск программы
echo Запуск приложения...
%PY_CMD% map_painter.py
if %ERRORLEVEL% NEQ 0 (
    echo.
    echo [ИНФО] Программа завершила работу с кодом ошибки.
    pause
)
