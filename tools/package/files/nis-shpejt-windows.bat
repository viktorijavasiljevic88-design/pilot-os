@echo off
rem Starts the same PC as nis-windows.bat, but the processor of this computer runs its programs itself.
rem It needs the Windows feature "Windows Hypervisor Platform".
cd /d "%~dp0"
if not exist disk.qcow2 (
  echo Se pari nxirre zip-in: kliko me te djathten mbi zip, zgjidh "Extract All",
  echo hape dosjen e re, dhe kliko atje kete skedar.
  pause
  exit /b 1
)
set "SHPEJT=1"
call nis-windows.bat -machine accel=whpx,kernel-irqchip=off %*
