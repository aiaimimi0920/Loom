<# Owns one release-script responsibility. #>

function Get-LoomCatalog {
    param(
        [string]$FrameworkPackageOutputRoot,
        [string]$McpServerPackageOutputRoot,
        [string]$SampleArtPackageOutputRoot,
        [switch]$DevelopmentOnly
    )

    if ($env:CARGO_TARGET_DIR -and $env:CARGO_TARGET_DIR -notmatch '^[A-Za-z]:[\\/]') {
        throw 'Release builds require an absolute CARGO_TARGET_DIR so each Cargo workspace uses the same cache.'
    }
    $nativeTarget = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repoRoot 'target' }
    $desktopTarget = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repoRoot 'apps/desktop/src-tauri/target' }
    $exes = @(
        New-ExeSpec -Name "Loom.exe" -Source (Join-Path $desktopTarget "release\loom-desktop.exe")
        New-ExeSpec -Name "loom-daemon.exe" -Source (Join-Path $nativeTarget "release\loom-daemon.exe") -DestinationRelativePath "runtime\loom-daemon.exe"
    )

    # Capability payloads are distributed through the signed capability catalog,
    # never embedded in the minimal desktop archive.
    $support = @('loom_aria2.dll', 'COPYING', 'build-receipt.json', 'libaria2-runtime.json') | ForEach-Object {
        New-SupportSpec -Source (Join-Path $repoRoot ".tmp\download-engine\$_") -DestinationRelativePath "runtime\download-engine\$_"
    }

    $cliArtifact = [ordered]@{
        name = "loom-cli"
        source = [System.IO.Path]::GetFullPath((Join-Path $nativeTarget "release\loom.exe"))
        entryName = "loom.exe"
        zipNamePattern = "Loom-CLI-{versionId}-windows-x64.zip"
    }

    $pluginSdkArtifact = [ordered]@{
        name = "loom-plugin-sdk"
        pluginCliSource = [System.IO.Path]::GetFullPath((Join-Path $nativeTarget "release\loom-plugin.exe"))
        pluginCliEntryName = "loom-plugin.exe"
        zipNamePattern = "Loom-Plugin-SDK-{versionId}-windows-x64.zip"
        files = @(
            New-SupportSpec -Source (Join-Path $repoRoot "protocol\README.md") -DestinationRelativePath "protocol\README.md"
            New-SupportSpec -Source (Join-Path $repoRoot "protocol\schemas\capability-package.v1.schema.json") -DestinationRelativePath "protocol\schemas\capability-package.v1.schema.json"
            New-SupportSpec -Source (Join-Path $repoRoot "protocol\schemas\capability-runtime.v1.schema.json") -DestinationRelativePath "protocol\schemas\capability-runtime.v1.schema.json"
            New-SupportSpec -Source (Join-Path $repoRoot "protocol\schemas\extension.v1.schema.json") -DestinationRelativePath "protocol\schemas\extension.v1.schema.json"
            New-SupportSpec -Source (Join-Path $repoRoot "protocol\schemas\framework-manifest.v1.schema.json") -DestinationRelativePath "protocol\schemas\framework-manifest.v1.schema.json"
            New-SupportSpec -Source (Join-Path $repoRoot "protocol\schemas\framework-execute-request.v1.schema.json") -DestinationRelativePath "protocol\schemas\framework-execute-request.v1.schema.json"
            New-SupportSpec -Source (Join-Path $repoRoot "protocol\schemas\framework-execute-response.v1.schema.json") -DestinationRelativePath "protocol\schemas\framework-execute-response.v1.schema.json"
            New-SupportSpec -Source (Join-Path $repoRoot "protocol\schemas\framework-authoring.v1.schema.json") -DestinationRelativePath "protocol\schemas\framework-authoring.v1.schema.json"
            New-SupportSpec -Source (Join-Path $repoRoot "protocol\schemas\art-runtime.v1.schema.json") -DestinationRelativePath "protocol\schemas\art-runtime.v1.schema.json"
            New-SupportSpec -Source (Join-Path $repoRoot "protocol\schemas\surface-manifest.v1.schema.json") -DestinationRelativePath "protocol\schemas\surface-manifest.v1.schema.json"
            New-SupportSpec -Source (Join-Path $repoRoot "protocol\schemas\surface-message.v1.schema.json") -DestinationRelativePath "protocol\schemas\surface-message.v1.schema.json"
            New-SupportSpec -Source (Join-Path $repoRoot "protocol\schemas\surface-scene.v1.schema.json") -DestinationRelativePath "protocol\schemas\surface-scene.v1.schema.json"
            New-SupportSpec -Source (Join-Path $repoRoot "protocol\schemas\surface-stream.v1.schema.json") -DestinationRelativePath "protocol\schemas\surface-stream.v1.schema.json"
            New-SupportSpec -Source (Join-Path $repoRoot "protocol\schemas\device-session.v1.schema.json") -DestinationRelativePath "protocol\schemas\device-session.v1.schema.json"
            New-SupportSpec -Source (Join-Path $repoRoot "protocol\schemas\otter-message.v1.schema.json") -DestinationRelativePath "protocol\schemas\otter-message.v1.schema.json"
            New-SupportSpec -Source (Join-Path $repoRoot "sdk\surface\README.md") -DestinationRelativePath "sdk\surface\README.md"
            New-SupportSpec -Source (Join-Path $repoRoot "sdk\surface\neuro-surface.d.ts") -DestinationRelativePath "sdk\surface\neuro-surface.d.ts"
            New-SupportSpec -Source (Join-Path $repoRoot "scripts\Invoke-LoomCapabilityPluginConformance.ps1") -DestinationRelativePath "scripts\Invoke-LoomCapabilityPluginConformance.ps1"
            New-SupportSpec -Source (Join-Path $repoRoot "scripts\LoomSmokePorts.ps1") -DestinationRelativePath "scripts\LoomSmokePorts.ps1"
            New-SupportSpec -Source (Join-Path $repoRoot "sdk\capability\README.md") -DestinationRelativePath "sdk\capability\README.md"
            New-SupportSpec -Source (Join-Path $repoRoot "sdk\capability\fake_host.py") -DestinationRelativePath "sdk\capability\fake_host.py"
            New-SupportSpec -Source (Join-Path $repoRoot "sdk\capability\Test-Templates.ps1") -DestinationRelativePath "sdk\capability\Test-Templates.ps1"
            New-SupportSpec -Source (Join-Path $repoRoot "sdk\capability\templates\rust\Cargo.toml") -DestinationRelativePath "sdk\capability\templates\rust\Cargo.toml"
            New-SupportSpec -Source (Join-Path $repoRoot "sdk\capability\templates\rust\src\main.rs") -DestinationRelativePath "sdk\capability\templates\rust\src\main.rs"
            New-SupportSpec -Source (Join-Path $repoRoot "sdk\capability\templates\typescript\runtime.ts") -DestinationRelativePath "sdk\capability\templates\typescript\runtime.ts"
            New-SupportSpec -Source (Join-Path $repoRoot "sdk\capability\templates\python\runtime.py") -DestinationRelativePath "sdk\capability\templates\python\runtime.py"
            New-SupportSpec -Source (Join-Path $repoRoot "docs\plugin-development.md") -DestinationRelativePath "docs\plugin-development.md"
            New-SupportSpec -Source (Join-Path $repoRoot "docs\plugin-security.md") -DestinationRelativePath "docs\plugin-security.md"
            New-SupportSpec -Source (Join-Path $repoRoot "docs\release-provenance.md") -DestinationRelativePath "docs\release-provenance.md"
        )
    }

    $frameworkPackageCatalog = [ordered]@{
        outputRoot = [System.IO.Path]::GetFullPath($FrameworkPackageOutputRoot)
        expectedIds = @(
            "process",
            "cloud_api",
            "mcp",
            "workflow"
        )
    }

    $sampleArtPackageCatalog = [ordered]@{
        outputRoot = [System.IO.Path]::GetFullPath($SampleArtPackageOutputRoot)
        expected = @(
            [ordered]@{ id = "custom-1770146354922"; framework = "process" }
            [ordered]@{ id = "custom-remove-bg-cloud"; framework = "cloud_api" }
            [ordered]@{ id = "custom-image-search"; framework = "mcp" }
            [ordered]@{ id = "custom-1770131241684"; framework = "process" }
            [ordered]@{ id = "custom-image-blend-script"; framework = "process" }
            [ordered]@{ id = "custom-image-blend-compress-workflow"; framework = "workflow" }
            [ordered]@{ id = "custom-stock-monitor"; framework = "mcp" }
        )
    }

    $mcpServerPackageCatalog = [ordered]@{
        outputRoot = [System.IO.Path]::GetFullPath($McpServerPackageOutputRoot)
        expectedIds = @("neuro-image-search", "stock-api")
    }

    $desktopDir = Join-Path $repoRoot "apps\desktop"
    $desktopLockPath = Join-Path $desktopDir "package-lock.json"
    $installedLockPath = Join-Path $desktopDir "node_modules\.package-lock.json"
    $neuroUiDistIndex = Join-Path $desktopDir "node_modules\@neuro\ui\dist\index.js"
    $canReuseDesktopDeps = (
        $DevelopmentOnly -and
        (Test-Path -LiteralPath $desktopLockPath -PathType Leaf) -and
        (Test-Path -LiteralPath $installedLockPath -PathType Leaf) -and
        (Test-Path -LiteralPath $neuroUiDistIndex -PathType Leaf) -and
        ((Get-Item -LiteralPath $installedLockPath).LastWriteTimeUtc -ge (Get-Item -LiteralPath $desktopLockPath).LastWriteTimeUtc)
    )
    $desktopDepsCommand = if ($canReuseDesktopDeps) {
        New-CommandSpec -Executable "node" `
            -Arguments @("-e", "console.log('Reusing up-to-date apps/desktop/node_modules for DevelopmentOnly build')") `
            -WorkingDirectory $desktopDir `
            -Display "reuse up-to-date apps/desktop/node_modules (DevelopmentOnly)" `
            -LogName "build-02.log"
    }
    else {
        New-CommandSpec -Executable "cmd.exe" `
            -Arguments @("/d", "/c", "npm ci --no-audit --no-fund --prefer-offline") `
            -WorkingDirectory $desktopDir `
            -Display "npm ci --no-audit --no-fund --prefer-offline" `
            -LogName "build-02.log"
    }

    return [ordered]@{
        app = "Loom"
        sourceProject = "Loom"
        sourcePaths = @(".")
        exes = $exes
        supportFiles = $support
        cliArtifact = $cliArtifact
        pluginSdkArtifact = $pluginSdkArtifact
        frameworkPackageCatalog = $frameworkPackageCatalog
        mcpServerPackageCatalog = $mcpServerPackageCatalog
        sampleArtPackageCatalog = $sampleArtPackageCatalog
        commands = @(
            New-CommandSpec -Executable "cargo" `
                -Arguments @("build", "--locked", "--release", "-p", "loom-daemon", "-p", "loom-cli", "-p", "loom-plugin-cli") `
                -WorkingDirectory $repoRoot `
                -Display "cargo build --locked --release -p loom-daemon -p loom-cli -p loom-plugin-cli" `
                -LogName "build-01.log"
            $desktopDepsCommand
            New-CommandSpec -Executable "cmd.exe" `
                -Arguments @("/d", "/c", "npm run tauri build -- --no-bundle") `
                -WorkingDirectory $desktopDir `
                -Display "npm run tauri build -- --no-bundle" `
                -LogName "build-03.log"
            New-CommandSpec -Executable "powershell.exe" `
                -Arguments @(
                    "-NoProfile",
                    "-ExecutionPolicy", "Bypass",
                    "-File", (Join-Path $repoRoot "scripts\Build-LoomArtFrameworkPackages.ps1"),
                    "-OutputRoot", $frameworkPackageCatalog.outputRoot,
                    "-Configuration", "Release"
                ) `
                -WorkingDirectory $repoRoot `
                -Display "Build-LoomArtFrameworkPackages.ps1 -OutputRoot packages\frameworks -Configuration Release" `
                -LogName "build-04.log"
            New-CommandSpec -Executable "powershell.exe" `
                -Arguments @(
                    "-NoProfile",
                    "-ExecutionPolicy", "Bypass",
                    "-File", (Join-Path $repoRoot "scripts\Build-LoomMcpServerPackages.ps1"),
                    "-OutputRoot", $mcpServerPackageCatalog.outputRoot
                ) `
                -WorkingDirectory $repoRoot `
                -Display "Build-LoomMcpServerPackages.ps1 -OutputRoot packages\mcp-servers" `
                -LogName "build-05.log"
            New-CommandSpec -Executable "powershell.exe" `
                -Arguments @(
                    "-NoProfile",
                    "-ExecutionPolicy", "Bypass",
                    "-File", (Join-Path $repoRoot "scripts\Build-LoomSampleArtPackages.ps1"),
                    "-OutputRoot", $sampleArtPackageCatalog.outputRoot,
                    "-Configuration", "Release"
                ) `
                -WorkingDirectory $repoRoot `
                -Display "Build-LoomSampleArtPackages.ps1 -OutputRoot packages\arts -Configuration Release" `
                -LogName "build-06.log"
        )
    }
}
