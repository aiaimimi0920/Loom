. (Join-Path $PSScriptRoot "LoomReleaseLayout.ps1")

# Only explicit developer builds and host integration tests depend on this checkout.
function Get-LoomPluginSourceRoot {
    $path = $env:LOOM_PLUGIN_SOURCE_ROOT
    if ([string]::IsNullOrWhiteSpace($path)) {
        $path = Join-Path $PSScriptRoot "../../loom-plugin"
    }
    if (-not [IO.Path]::IsPathRooted($path) -or -not (Test-Path -LiteralPath $path -PathType Container)) {
        throw "Set LOOM_PLUGIN_SOURCE_ROOT to the absolute path of a loom-plugin source checkout (not a package directory)."
    }
    $root = (Get-Item -LiteralPath $path).FullName
    Assert-LoomPathHasNoReparsePoints -RootPath $root -Path $root
    return $root
}

function Assert-LoomPluginFixtureInputs {
    param([string]$Root, [string]$Directory)
    Assert-LoomPathHasNoReparsePoints -RootPath $Root -Path $Directory
    foreach ($file in Get-LoomSafeDescendantFiles -RootPath $Directory) {
        $relative = $file.FullName.Substring($Directory.Length).TrimStart('\', '/')
        if ($relative -match '(^|[/\\])(\.git|\.env(?:\..*)?|node_modules|target|\.tmp|out)([/\\]|$)|\.(key|pem|pfx|exe|dll|zip)$|(^|[/\\])publisher-key[^/\\]*\.json$') {
            throw "Refusing to package local artifacts or credentials: $relative"
        }
    }
}

# Store sources are UTF-8 without BOM. The localized scripts that run under
# Windows PowerShell 5.1 need their encoding marker in the *staged* runtime.
function Set-LoomStockRuntimeEncoding {
    param([Parameter(Mandatory)][string]$StagedRuntime)
    foreach ($file in Get-ChildItem -LiteralPath $StagedRuntime -Recurse -Filter "*.ps1" -File) {
        $utf8 = [Text.UTF8Encoding]::new($false, $true)
        $text = [IO.File]::ReadAllText($file.FullName, $utf8)
        [IO.File]::WriteAllText($file.FullName, $text, [Text.UTF8Encoding]::new($true))
    }
}

function Assert-LoomStockLocalArtSource {
    param([string]$PackageRoot, [object]$Execution)
    if ($Execution.sdkVersion -cne "otter.art.v1" -or $Execution.entry -cne "surface/main.js") {
        throw "Stock Monitor Local Art entry is invalid."
    }
    $descriptor = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $PackageRoot "$($Execution.entry).sources.json") | ConvertFrom-Json
    $entries = @($descriptor.sourceFiles) + @([string]$Execution.entry)
    if ($descriptor.schemaVersion -ne 1 -or $entries.Count -lt 2 -or $entries.Count -gt 33 -or
        @($entries | Select-Object -Unique).Count -ne $entries.Count) {
        throw "Stock Monitor Local Art source descriptor is invalid."
    }
    $buffer = [IO.MemoryStream]::new()
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        $prefix = [Text.Encoding]::ASCII.GetBytes("(() => {`n`"use strict`";`n")
        $suffix = [Text.Encoding]::ASCII.GetBytes("`n})();`n")
        $separator = [Text.Encoding]::ASCII.GetBytes("`n;`n")
        $buffer.Write($prefix, 0, $prefix.Length)
        $utf8 = [Text.UTF8Encoding]::new($false, $true)
        foreach ($entry in $entries) {
            if ($entry -cnotmatch '^surface/(?:[A-Za-z0-9_-]+/)*[A-Za-z0-9_-]+\.js$') {
                throw "Stock Monitor Local Art source path is invalid."
            }
            $file = Get-Item -LiteralPath (Join-Path $PackageRoot $entry) -ErrorAction Stop
            if ($buffer.Length + $file.Length + $separator.Length + $suffix.Length -gt 1MB) {
                throw "Stock Monitor Local Art source exceeds 1 MiB."
            }
            $bytes = [IO.File]::ReadAllBytes($file.FullName)
            if ($utf8.GetString($bytes).Contains([char]0)) { throw "Stock Monitor Local Art source contains NUL." }
            $buffer.Write($bytes, 0, $bytes.Length)
            $buffer.Write($separator, 0, $separator.Length)
        }
        $buffer.Write($suffix, 0, $suffix.Length)
        $digest = [BitConverter]::ToString($sha.ComputeHash($buffer.ToArray())).Replace("-", "").ToLowerInvariant()
        if ($digest -cne $Execution.sourceDigest) { throw "Stock Monitor Local Art source digest mismatch." }
    }
    finally {
        $sha.Dispose()
        $buffer.Dispose()
    }
}
