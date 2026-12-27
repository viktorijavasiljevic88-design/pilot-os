@echo off
rem Runs the second demonstration, with the test bank. Pilot OS must be on (nis-windows.bat).
cd /d "%~dp0"
set "PY="
py -3 -c "import sys" >nul 2>nul && set "PY=py -3"
if not defined PY ( python -c "import sys" >nul 2>nul && set "PY=python" )
if not defined PY (
  echo Python mungon. Hape "Terminal" dhe shkruaj:
  echo.
  echo     winget install --exact --id Python.Python.3.13
  echo.
  echo Pastaj kliko perseri kete skedar.
  pause
  exit /b 1
)
%PY% "%~dp0demo-pagesa.py"
pause
