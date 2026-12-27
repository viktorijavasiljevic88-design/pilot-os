@echo off
rem Starts Pilot OS in QEMU. The agent port is 127.0.0.1:4555. Close the window to end it.
cd /d "%~dp0"
if not exist disk.qcow2 (
  echo Se pari nxirre zip-in: kliko me te djathten mbi zip, zgjidh "Extract All",
  echo hape dosjen e re, dhe kliko atje kete skedar.
  pause
  exit /b 1
)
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
 -netdev user,id=n0 ^
 -device virtio-net-pci,netdev=n0,disable-legacy=on,iommu_platform=on,romfile= ^
 -vga std -serial file:ditari.txt -serial null -serial tcp:127.0.0.1:4555,server=on,wait=off -no-reboot %*
if errorlevel 1 (
  echo.
  if defined SHPEJT (
    echo Windows nuk ia dha procesorin Pilot OS. Kerko "PowerShell" te Start, kliko me te djathten,
    echo zgjidh "Run as administrator", dhe shkruaj:
    echo.
    echo     Enable-WindowsOptionalFeature -Online -FeatureName HypervisorPlatform -All
    echo.
    echo Pastaj rinise kompjuterin. Ose perdor nis-windows.bat: punon kudo, por me ngadale.
  ) else (
    echo Dicka nuk shkoi. Dergoje nje foto te kesaj dritareje.
  )
  pause
)
