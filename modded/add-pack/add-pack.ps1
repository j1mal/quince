# Adds a modpack to Quince. It starts a copy of a PrismLauncher instance (Forge 1.20.1) with the
# exporter mod, which opens a new world, writes the pack export and closes the game.
# The instance itself is only read. Asks for what isn't given as a parameter.
param(
    [string]$Instance,   # the instance's folder name
    [string]$Name,       # the pack's name in Quince; the instance's if left out
    [string]$Out,        # the modpacks folder; the one beside Quince if left out
    [string]$Player = 'QuinceExport',
    [int]$Minutes = 90,  # the longest one start of the game may take
    [switch]$Yes,        # ask nothing
    [switch]$FromQuince  # started by Quince, which waits for this and then joins
)
$ErrorActionPreference = 'Stop'

function Show-Step([string]$text) { Write-Host "`n>>> $text" -ForegroundColor Green }
function Stop-Here([string]$text) {
    Write-Host "`n$text" -ForegroundColor Yellow
    if ($FromQuince) { Read-Host "`nPress Enter to go back to Quince" | Out-Null }
    exit 1
}
function Confirm-Step([string]$question) {
    if ($Yes) { return $true }
    (Read-Host "$question [y/n]") -match '^\s*y'
}
function Read-Setting([string]$file, [string]$key) {
    if (-not (Test-Path -LiteralPath $file)) { return $null }
    $line = Get-Content -LiteralPath $file -Encoding UTF8 | Where-Object { $_ -like "$key=*" } | Select-Object -First 1
    if ($line) { $line.Substring($key.Length + 1).Trim('"') }
}
# The game this script started, told by its copy's name, and no other. Count it as @(Get-Game).Count:
# Windows PowerShell gives a single process no Count.
function Get-Game { @(Get-CimInstance Win32_Process -Filter "Name='java.exe' or Name='javaw.exe'" | Where-Object { $_.CommandLine -and $_.CommandLine.Contains($copyName) }) }
function Stop-Game { Get-Game | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue } }

if ($FromQuince) {
    $Host.UI.RawUI.WindowTitle = 'Quince - Setting up the modpack'
    Write-Host 'Quince closed to make room. It opens again by itself when this is done.'
}
if (-not $Out) { $Out = Join-Path (Split-Path $PSScriptRoot) 'modpacks' }
$jar = @("$PSScriptRoot\pomme-exporter*.jar", "$PSScriptRoot\..\exporter\build\libs\pomme-exporter*.jar") |
    ForEach-Object { Get-Item $_ -ErrorAction SilentlyContinue } | Select-Object -First 1
if (-not $jar) { Stop-Here 'The exporter mod is missing from the tools folder. Unpack the whole Quince folder again.' }

$prism = @("$env:LOCALAPPDATA\Programs\PrismLauncher\prismlauncher.exe", "$env:ProgramFiles\PrismLauncher\prismlauncher.exe") |
    Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
$data = Join-Path $env:APPDATA 'PrismLauncher'
if (-not $prism -or -not (Test-Path -LiteralPath $data)) {
    Stop-Here "PrismLauncher isn't installed. Get it from prismlauncher.org, add your modpack to it, start the pack once, then run this again."
}
$folder = Read-Setting "$data\prismlauncher.cfg" 'InstanceDir'
if (-not $folder) { $folder = 'instances' }
if (-not [IO.Path]::IsPathRooted($folder)) { $folder = Join-Path $data $folder }

# Copies left by a helper whose window was closed. A younger one may still be in use.
Get-ChildItem -LiteralPath $folder -Directory -Filter 'quince-export-*' |
    Where-Object { $_.Name -match '^quince-export-[0-9a-f]{8}$' -and $_.CreationTime -lt (Get-Date).AddHours(-3) } |
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue

$packs = @(Get-ChildItem -LiteralPath $folder -Directory | ForEach-Object {
    $file = Join-Path $_.FullName 'mmc-pack.json'
    if ($_.Name -notlike 'quince-export-*' -and (Test-Path -LiteralPath $file)) {
        try { $parts = (Get-Content -LiteralPath $file -Raw -Encoding UTF8 | ConvertFrom-Json).components } catch { $parts = @() }
        $game = $parts | Where-Object { $_.uid -eq 'net.minecraft' -and $_.version -eq '1.20.1' }
        $forge = $parts | Where-Object { $_.uid -eq 'net.minecraftforge' }
        if ($game -and $forge) {
            $title = Read-Setting (Join-Path $_.FullName 'instance.cfg') 'name'
            if (-not $title) { $title = $_.Name }
            [pscustomobject]@{ Id = $_.Name; Title = $title; Path = $_.FullName }
        }
    }
})
if (-not $packs) { Stop-Here 'PrismLauncher has no Forge 1.20.1 pack. Add one to it first (CurseForge and Modrinth packs can be imported).' }

if ($Instance) {
    $pack = $packs | Where-Object { $_.Id -eq $Instance } | Select-Object -First 1
    if (-not $pack) { Stop-Here "PrismLauncher has no Forge 1.20.1 pack in a folder named '$Instance'." }
} else {
    Write-Host "Which modpack should Quince get?`n"
    for ($i = 0; $i -lt $packs.Count; $i++) { Write-Host ("  {0}. {1}" -f ($i + 1), $packs[$i].Title) }
    $number = 0
    if (-not [int]::TryParse((Read-Host "`nNumber (or Enter to stop)"), [ref]$number) -or $number -lt 1 -or $number -gt $packs.Count) { Stop-Here 'Nothing was changed.' }
    $pack = $packs[$number - 1]
}
if (-not $Name) { $Name = $pack.Title }
$Name = ($Name -replace '[<>:"/\\|?*\x00-\x1f]', '').Trim(' .') -replace '\.partial$', ''
if (-not $Name) { $Name = 'Modpack' }

New-Item -ItemType Directory -Force -Path $Out | Out-Null
$Out = (Resolve-Path -LiteralPath $Out).ProviderPath
$final = Join-Path $Out $Name
$partial = "$final.partial"
$replace = Test-Path -LiteralPath $final
if ($replace -and ($Yes -or -not (Confirm-Step "Quince already has '$Name'. Replace it once the new one is ready?"))) { Stop-Here "Quince already has '$Name'. Nothing was changed." }

$game = @('minecraft', '.minecraft') | ForEach-Object { Join-Path $pack.Path $_ } | Where-Object { Test-Path -LiteralPath (Join-Path $_ 'mods') } | Select-Object -First 1
if (-not $game) { Stop-Here "'$($pack.Title)' has no mods yet. Start it once in PrismLauncher, then run this again." }
# Worlds, maps and other things of the player's that the export doesn't need.
$skip = 'saves', 'logs', 'crash-reports', 'screenshots', 'backups', 'simplebackups', 'xaero', 'XaeroWaypoints', 'journeymap', 'shaderpacks', 'local'
$size = (Get-ChildItem -LiteralPath $game | Where-Object { $_.Name -notin $skip } |
    ForEach-Object { if ($_.PSIsContainer) { Get-ChildItem -LiteralPath $_.FullName -Recurse -File -Force -ErrorAction SilentlyContinue } else { $_ } } |
    Measure-Object Length -Sum).Sum
$free = (New-Object IO.DriveInfo ([IO.Path]::GetPathRoot($Out))).AvailableFreeSpace
if ($free -lt $size + 6GB) { Stop-Here ("This needs about {0:N0} GB of free space, and {1:N0} GB is free." -f (($size + 6GB) / 1GB), ($free / 1GB)) }

Write-Host "`n'$($pack.Title)' will open by itself, make a small world, and close again. A big pack can take half an hour or more."
Write-Host ("It runs in a temporary copy ({0:N1} GB, removed afterwards). Your own pack and worlds aren't touched." -f ($size / 1GB))
if (-not (Confirm-Step 'Start?')) { Stop-Here 'Nothing was changed.' }

$copyName = 'quince-export-' + [Guid]::NewGuid().ToString('N').Substring(0, 8)
$copy = Join-Path $folder $copyName
$copyGame = Join-Path $copy (Split-Path $game -Leaf)
# Prism looks at a new folder once, at once, so the copy is made beside its folder and moved in whole.
$staged = Join-Path (Split-Path $folder) $copyName
$stagedGame = Join-Path $staged (Split-Path $game -Leaf)
$log = Join-Path $copyGame 'logs\latest.log'
$done = $false
$reason = 'it took too long'
try {
    Show-Step 'Copying the pack.'
    if (Test-Path -LiteralPath $partial) { Remove-Item -LiteralPath $partial -Recurse -Force }
    New-Item -ItemType Directory -Path $stagedGame, $partial | Out-Null
    Get-ChildItem -LiteralPath $pack.Path -File | Copy-Item -Destination $staged
    & robocopy $game $stagedGame /E /NFL /NDL /NJH /NJS /NP /R:1 /W:1 /MT:4 /XD ($skip | ForEach-Object { Join-Path $game $_ }) | Out-Null
    if ($LASTEXITCODE -ge 8) { throw 'the pack could not be copied' }
    Get-ChildItem -LiteralPath (Join-Path $stagedGame 'mods') -Filter 'pomme-exporter*' | Remove-Item -Force
    Copy-Item -LiteralPath $jar.FullName -Destination (Join-Path $stagedGame 'mods')
    $settings = "pomme.export.world=true`npomme.export.client=$($partial -replace '\\', '/')`n"
    # A properties file is Latin-1; other characters are written as escapes.
    $settings = -join ($settings.ToCharArray() | ForEach-Object { if ([int]$_ -gt 126) { '\u{0:x4}' -f [int]$_ } else { $_ } })
    [IO.File]::WriteAllText((Join-Path $stagedGame 'pomme-export.properties'), $settings, [Text.Encoding]::ASCII)
    # Launch options of an exporter used by hand would win over the file just written.
    $config = Join-Path $staged 'instance.cfg'
    if (Test-Path -LiteralPath $config) {
        $lines = [IO.File]::ReadAllLines($config) -replace '-Dpomme\.[\w.]+=(\\"[^"]*\\"|[^\s"]+)', ''
        [IO.File]::WriteAllLines($config, $lines)
    }
    Move-Item -LiteralPath $staged -Destination $copy
    Start-Sleep 4

    for ($try = 1; $try -le 3 -and -not $done; $try++) {
        Show-Step $(if ($try -eq 1) { 'Starting the game. Please leave its window alone.' } else { "That start failed ($reason). Trying again ($try of 3)." })
        if (Test-Path -LiteralPath $log) { Remove-Item -LiteralPath $log -Force }
        Start-Process $prism -ArgumentList '-l', $copyName, '-o', $Player
        $reason = 'it took too long'
        $seen = $false
        $end = (Get-Date).AddMinutes($Minutes)
        $begun = Get-Date
        while ((Get-Date) -lt $end) {
            Start-Sleep 3
            $running = @(Get-Game).Count -gt 0
            $seen = $seen -or $running
            $hit = Select-String -LiteralPath $log -Pattern 'Client export written|(Client|Pack) export failed|Reported exception|encountered an error in a deferred' -ErrorAction SilentlyContinue | Select-Object -First 1
            if ($hit -and $hit.Line -match 'Client export written') { $done = $true; break }
            if ($hit) { $reason = ($hit.Line -replace '^(\[[^\]]*\] ?)+: ?', ''); break }
            if ($seen -and -not $running) { $reason = 'the game closed'; break }
            if (-not $seen -and (Get-Date) -gt $begun.AddMinutes(2)) { throw "PrismLauncher didn't start the game. Look at its window: you may have to sign in to Microsoft there again" }
        }
        for ($i = 0; $done -and $i -lt 20 -and @(Get-Game).Count; $i++) { Start-Sleep 1 }
        Stop-Game
        for ($i = 0; $i -lt 20 -and @(Get-Game).Count; $i++) { Start-Sleep 1 }
    }
    if ($done -and -not (Test-Path -LiteralPath (Join-Path $partial 'pack.json'))) { $done = $false; $reason = 'the export is incomplete' }
    if ($done) {
        if ($replace) { Remove-Item -LiteralPath $final -Recurse -Force }
        Move-Item -LiteralPath $partial -Destination $final
    } elseif (Test-Path -LiteralPath $log) {
        Copy-Item -LiteralPath $log -Destination (Join-Path $Out "$Name failed.log") -Force
    }
} catch {
    $done = $false
    $reason = "$_"
} finally {
    if ($copyName) { Stop-Game }
    Start-Sleep 1
    # All were made above, under names of our own.
    foreach ($ours in $copy, $staged, $partial) {
        # Windows lets go of an ended game's files a little later.
        for ($i = 0; $i -lt 10 -and (Test-Path -LiteralPath $ours); $i++) {
            if ($i) { Start-Sleep 1 }
            Remove-Item -LiteralPath $ours -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}
if (-not $done) { Stop-Here "'$Name' wasn't added: $reason. If there is a '$Name failed.log' in the modpacks folder, it says more." }
Show-Step $(if ($FromQuince) { "Done. Quince opens again now." } else { "Done. '$Name' is in Quince now. Press Refresh in the server list if the game is open." })
