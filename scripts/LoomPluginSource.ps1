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
