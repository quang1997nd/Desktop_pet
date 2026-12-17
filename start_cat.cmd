@echo off
setlocal
set "CAT_PYTHON=%~dp0.runtime\pythonw.exe"
if not exist "%CAT_PYTHON%" (
    echo Khong tim thay .runtime\pythonw.exe.
    pause
    exit /b 1
)
start "" "%CAT_PYTHON%" "%~dp0app.py" %*
