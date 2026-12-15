$ErrorActionPreference = "Stop"
Set-Location "$PSScriptRoot/.."
$exe = (Resolve-Path ".nsh/out/ming/ming.exe").Path
python windows/resources.py $exe
if ($LASTEXITCODE) { throw "PE resource verification failed" }
python windows/wintun.py .nsh/out/ming amd64
if ($LASTEXITCODE) { throw "Wintun unavailable" }
Copy-Item windows/ming.ico .nsh/out/ming/nsh/icon.ico -Force
Compress-Archive -Path .nsh/out/ming -DestinationPath .nsh/out/ming.zip -Force
# Recompile the installer after modifying the executable.
$iscc = "${env:ProgramFiles(x86)}/Inno Setup 6/ISCC.exe"
if (Test-Path $iscc) {
  & $iscc .nsh/out/ming.iss
  if ($LASTEXITCODE) { throw "Installer compilation failed" }
} elseif (Test-Path .nsh/out/ming-setup.exe) {
  throw "Installer contains the original executable"
}
