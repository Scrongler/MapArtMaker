# Rebuilds data/raw/<version>.json from Mojang's official server files. Only needed when Minecraft updates.
# -Downloads: folder with <version>\server.jar unpacked to <version>\x (and mappings.txt for 1.21.x)
# -Java:      java.exe, version 25 or newer. javac must be on the PATH.
param([string]$Downloads, [string]$Java, [string[]]$Versions = @('26.4.1', '26.3', '26.2', '26.1.2', '1.21.11', '1.21.10', '1.21.8', '1.21.5', '1.21.4', '1.21.3', '1.21.1'))
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$out = "$Downloads\classes"
New-Item -ItemType Directory -Force $out, "$root\data\raw" | Out-Null
javac -d $out "$PSScriptRoot\DumpBlocks.java"
foreach ($v in $Versions) {
    $jars = (Get-ChildItem "$Downloads\$v\x\META-INF" -Recurse -Filter *.jar).FullName
    $dumpArgs = @('-cp', (@($out) + $jars -join ';'), 'mapart.DumpBlocks', "$root\data\raw\$v.json")
    if (Test-Path "$Downloads\$v\mappings.txt") { $dumpArgs += "$Downloads\$v\mappings.txt" }
    Push-Location $Downloads   # the game writes a logs folder where it starts
    try { & $Java @dumpArgs } finally { Pop-Location }
    if ($LASTEXITCODE -ne 0) { throw "Dump failed for $v" }
    "$v -> $((Get-Item "$root\data\raw\$v.json").Length) bytes"
}
