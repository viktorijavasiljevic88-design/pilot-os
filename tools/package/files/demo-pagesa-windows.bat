@echo off
rem Runs the second demonstration, with the test bank. Pilot OS must be on (nis-windows.bat).
cd /d "%~dp0"
if not exist disk.qcow2 (
  echo Se pari nxirre zip-in: kliko me te djathten mbi zip, zgjidh "Extract All",
  echo hape dosjen e re, dhe kliko atje kete skedar.
  pause
  exit /b 1
)
set "PY="
python -c "import sys" >nul 2>nul
if %errorlevel%==0 set "PY=python"
py -3 -c "import sys" >nul 2>nul
if %errorlevel%==0 set "PY=py -3"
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
set "CODE=%errorlevel%"
pause
exit /b %CODE%
