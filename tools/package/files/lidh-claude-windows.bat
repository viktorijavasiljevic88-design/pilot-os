@echo off
rem Adds Pilot OS to Claude Code for this folder, then starts Claude Code here.
cd /d "%~dp0"
if not exist disk.qcow2 (
  echo Se pari nxirre zip-in: kliko me te djathten mbi zip, zgjidh "Extract All",
  echo hape dosjen e re, dhe kliko atje kete skedar.
  pause
  exit /b 1
)
where claude >nul 2>nul
if errorlevel 1 (
  echo Claude Code nuk u gjet ne kete kompjuter.
  pause
  exit /b 1
)
set "PY="
python -c "import sys" >nul 2>nul
if %errorlevel%==0 set "PY=python"
py -3 -c "import sys" >nul 2>nul
if %errorlevel%==0 set "PY=py"
if not defined PY (
  echo Python mungon. Hape "Terminal" dhe shkruaj:
  echo.
  echo     winget install --exact --id Python.Python.3.13
  echo.
  echo Pastaj kliko perseri kete skedar.
  pause
  exit /b 1
)
call claude mcp remove pilot-os >nul 2>nul
call claude mcp add pilot-os -- %PY% "%~dp0ura.py" 127.0.0.1:4555
call claude
pause
