# Disables services that a handheld used only for games does not need. Run once, as
# administrator, and restart. Run again with -Undo to put them back as they were.
param([switch]$Undo)

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) {
    Write-Host "Open PowerShell as administrator and run this again." -ForegroundColor Red
    exit 1
}

$folder = Join-Path $env:ProgramData "LiteGame"
$backup = Join-Path $folder "services-before.json"

if ($Undo) {
    if (-not (Test-Path $backup)) {
        Write-Host "Nothing to undo: $backup does not exist."
        exit 1
    }
    foreach ($s in (Get-Content $backup -Raw | ConvertFrom-Json)) {
        $type = @{ Auto = "Automatic"; Manual = "Manual"; Disabled = "Disabled" }[$s.StartMode]
        try {
            Set-Service -Name $s.Name -StartupType $type -ErrorAction Stop
            Write-Host "Restored $($s.Name) ($type)"
        } catch {
            Write-Host "Could not restore $($s.Name): $($_.Exception.Message)" -ForegroundColor Yellow
        }
    }
    Remove-Item $backup
    Write-Host "Done. Restart to apply."
    exit 0
}

# Kept on purpose: audio, Wi-Fi, Bluetooth, firewall, Windows Update, Store, Gaming Services,
# the AMD display service and ASUSOptimization (hotkeys and buttons).
$names = @(
    # ASUS apps (the performance modes and buttons work without them)
    "ArmouryCrateControlInterface", "ArmouryCrateSEService", "AsusAppService",
    "ASUSSoftwareManager", "ASUSSwitch", "ASUSSystemAnalysis", "ASUSSystemDiagnosis",
    "LightingService", "ROG Live Service",
    # Windows: indexing, preloading, telemetry and diagnostics
    "WSearch", "SysMain", "DiagTrack", "InventorySvc", "PcaSvc", "DPS", "WdiSystemHost",
    "TrkWks", "WSAIFabricSvc",
    # Printing, sharing files from this device, old network names, AMD crash reports
    "Spooler", "LanmanServer", "lmhosts", "AMD Crash Defender Service"
)

$found = Get-CimInstance Win32_Service | Where-Object { $names -contains $_.Name }
New-Item -ItemType Directory -Force $folder | Out-Null
# Kept from the first run, so that running twice does not lose the original state.
if (-not (Test-Path $backup)) {
    ConvertTo-Json @($found | Select-Object Name, StartMode) | Set-Content $backup
}

foreach ($s in $found) {
    try {
        Set-Service -Name $s.Name -StartupType Disabled -ErrorAction Stop
        Stop-Service -Name $s.Name -Force -ErrorAction SilentlyContinue
        Write-Host "Disabled $($s.Name)"
    } catch {
        Write-Host "Could not disable $($s.Name): $($_.Exception.Message)" -ForegroundColor Yellow
    }
}
Write-Host "Done. Restart to apply. To undo, run this script with -Undo."
