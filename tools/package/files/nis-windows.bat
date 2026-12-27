@echo off
rem Starts Pilot OS in QEMU. The agent port is 127.0.0.1:4555. Close the window to end it.
cd /d "%~dp0"
set "QEMU=%ProgramFiles%\qemu\qemu-system-x86_64.exe"
if not exist "%QEMU%" (
  echo QEMU mungon. Hape "Terminal" ose "PowerShell" dhe shkruaj:
  echo.
  echo     winget install --exact --id SoftwareFreedomConservancy.QEMU
  echo.
  echo Pastaj kliko perseri kete skedar.
  pause
  exit /b 1
)
"%QEMU%" -name "Pilot OS" -machine q35,accel=tcg,kernel-irqchip=off -cpu max,-pcid,-x2apic -smp 1 -m 2048 ^
 -drive if=pflash,format=raw,readonly=on,file=firmware.fd ^
 -drive if=pflash,format=raw,file=vars.fd ^
 -device intel-iommu,intremap=off ^
 -drive id=d0,if=none,format=qcow2,file=disk.qcow2,cache=writeback ^
 -device virtio-blk-pci,drive=d0,disable-legacy=on,iommu_platform=on,bootindex=0 ^
 -netdev user,id=n0,restrict=on ^
 -device virtio-net-pci,netdev=n0,disable-legacy=on,iommu_platform=on,romfile= ^
 -vga std -serial file:ditari.txt -serial null -serial tcp:127.0.0.1:4555,server=on,wait=off -no-reboot
if errorlevel 1 (
  echo.
  echo Dicka nuk shkoi. Dergoje nje foto te kesaj dritareje.
  pause
)
