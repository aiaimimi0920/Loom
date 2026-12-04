<# Owns modular release-script structure and security contract checks. #>

function Get-ScriptFunctionDefinition {
    param(
        [System.Management.Automation.Language.ScriptBlockAst]$Ast,
        [string]$Name
    )

    $definition = $Ast.Find({
        param($node)
        $node -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq $Name
    }, $true)
    Assert-True -Condition ($null -ne $definition) -Message "Missing script function for runtime contract: $Name"
    return [scriptblock]::Create($definition.Extent.Text)
}

function Assert-ReleaseModuleContracts {
    param(
        [object[]]$ReleaseModules,
        [string[]]$CommonForbidden
    )

    foreach ($releaseModules in $ReleaseModules) {
        $actualNames = @(Get-ChildItem -LiteralPath $releaseModules.root -File -Filter "*.ps1" | Sort-Object Name | ForEach-Object Name)
        Assert-Equal `
            -Expected (@($releaseModules.names | Sort-Object) -join ",") `
            -Actual ($actualNames -join ",") `
            -Message "Release helper module set drifted: $($releaseModules.root)"
        $entryTokens = $null
        $entryParseErrors = $null
        $entryAst = [System.Management.Automation.Language.Parser]::ParseFile($releaseModules.entry, [ref]$entryTokens, [ref]$entryParseErrors)
        Assert-Equal -Expected 0 -Actual @($entryParseErrors).Count -Message "Release entry must parse before module load-order validation."
        $loadedModuleNames = @($entryAst.FindAll({
            param($node)
            $node -is [System.Management.Automation.Language.CommandAst] -and
                $node.InvocationOperator -eq [System.Management.Automation.Language.TokenKind]::Dot -and
                $node.Extent.Text -match 'Join-Path\s+\$\w*moduleRoot\s+"([^"]+\.ps1)"'
        }, $true) | ForEach-Object { $_.Extent.Text -replace '^.*"([^"]+\.ps1)".*$', '$1' })
        Assert-Equal `
            -Expected (@($releaseModules.names) -join ",") `
            -Actual ($loadedModuleNames -join ",") `
            -Message "Release helper AST load order drifted."
        foreach ($moduleName in $releaseModules.names) {
            $modulePath = Join-Path $releaseModules.root $moduleName
            Assert-ScriptContract -Path $modulePath -RequiredText @('<# Owns') -ForbiddenText $CommonForbidden
        }
    }
}

function Assert-CapturedPowerShellContract {
    param([string]$VerifyCommonPath)

    $verifyTokens = $null
    $verifyParseErrors = $null
    $verifyAst = [System.Management.Automation.Language.Parser]::ParseFile($VerifyCommonPath, [ref]$verifyTokens, [ref]$verifyParseErrors)
    Assert-Equal -Expected 0 -Actual @($verifyParseErrors).Count -Message "Verifier must parse before captured-process tests."
    . (Get-ScriptFunctionDefinition -Ast $verifyAst -Name "Invoke-CapturedPowerShell")

    $fixtureRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("loom-verify-capture-" + [Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Force -Path $fixtureRoot | Out-Null
    try {
        $fixturePath = Join-Path $fixtureRoot "capture-fixture.ps1"
        [System.IO.File]::WriteAllText(
            $fixturePath,
            '[Console]::Out.WriteLine("fixture stdout"); [Console]::Error.WriteLine("fixture stderr"); exit 7',
            [System.Text.ASCIIEncoding]::new()
        )
        $captureResult = Invoke-CapturedPowerShell -Arguments @(
            "-NoProfile",
            "-ExecutionPolicy", "Bypass",
            "-File", $fixturePath
        )
        $captureText = @($captureResult.output | ForEach-Object { $_.ToString() }) -join [Environment]::NewLine
        Assert-Equal -Expected 7 -Actual ([int]$captureResult.exitCode) -Message "Captured PowerShell helper lost the child exit code."
        Assert-True -Condition $captureText.Contains("fixture stdout") -Message "Captured PowerShell helper lost child stdout."
        Assert-True -Condition $captureText.Contains("fixture stderr") -Message "Captured PowerShell helper lost child stderr."
    }
    finally {
        Remove-Item -LiteralPath $fixtureRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
}

function Assert-NativeSmokeProbeForwarding {
    param([string]$VerifyPath)

    $tokens = $null
    $parseErrors = $null
    $ast = [System.Management.Automation.Language.Parser]::ParseFile($VerifyPath, [ref]$tokens, [ref]$parseErrors)
    Assert-Equal -Expected 0 -Actual @($parseErrors).Count -Message "Verifier must parse before smoke dispatch tests."

    $repoRoot = [IO.Path]::GetFullPath((Join-Path (Split-Path -Parent $VerifyPath) ".."))
    $packageFullPath = Join-Path $repoRoot "fixture-package"
    $FrameworkArtifactRoot = Join-Path $repoRoot "framework-packages"
    $RunOptionalPluginSmoke = $true
    $RunSmoke = $true
    $captured = [System.Collections.Generic.List[string]]::new()

    # Execute the real dispatch blocks, but capture child arguments without running a packaged app.
    function Invoke-CapturedPowerShell {
        param([string[]]$Arguments)

        $file = [IO.Path]::GetFileName($Arguments[[array]::IndexOf($Arguments, "-File") + 1])
        $index = [array]::IndexOf($Arguments, "-NativeBridgeProbeExecutable")
        if ($NativeBridgeProbeExecutable) {
            Assert-True -Condition ($index -ge 0 -and $index -lt ($Arguments.Count - 1)) -Message "$file did not receive the explicit native smoke probe."
            Assert-Equal -Expected $NativeBridgeProbeExecutable -Actual $Arguments[$index + 1] -Message "$file received the wrong native smoke probe."
        } else {
            Assert-Equal -Expected -1 -Actual $index -Message "$file must preserve its default if no probe was supplied."
        }
        $captured.Add($file)
        return @{ exitCode = 0; output = @() }
    }

    foreach ($child in @("Invoke-LoomFrameworkArtStoreOtterSmoke.ps1", "Invoke-LoomPluginBoundarySmoke.ps1")) {
        $dispatch = @($ast.EndBlock.Statements | Where-Object {
            $_ -is [System.Management.Automation.Language.IfStatementAst] -and $_.Extent.Text.Contains(('"{0}"' -f ("scripts\" + $child)))
        })
        Assert-Equal -Expected 1 -Actual $dispatch.Count -Message "Expected one verifier dispatch block for $child."
        foreach ($NativeBridgeProbeExecutable in @("", (Join-Path $repoRoot "probe fixture\target\release\examples\bridge_probe.exe"))) {
            $captured.Clear()
            & ([scriptblock]::Create($dispatch[0].Extent.Text))
            Assert-Equal -Expected 1 -Actual $captured.Count -Message "$child should run once."
            Assert-Equal -Expected $child -Actual $captured[0] -Message "Verifier ran the wrong smoke child."
        }
    }
}

function Assert-ReleaseSecurityScriptContracts {
    param(
        [string]$LayoutPath,
        [string]$TamperPath,
        [string]$PathSafetyPath,
        [string[]]$CommonForbidden
    )

    Assert-ScriptContract -Path $LayoutPath -RequiredText @(
        'function Get-LoomReleaseLayout',
        'function Get-LoomArchiveFileEntries',
        'function Assert-LoomPathHasNoReparsePoints',
        'function Assert-LoomDesktopRootExecutableBoundary',
        'function Test-LoomArtifactKind',
        'Loom.exe',
        '$runtimeRoot = Join-Path $packageFullPath "runtime"',
        '$daemonExe = Join-Path $runtimeRoot "loom-daemon.exe"',
        'Loom-CLI-',
        'Loom CLI artifact metadata mismatch.',
        'Loom CLI ZIP must contain exactly one loom.exe entry.',
        'Loom CLI extraction destination must be empty:',
        'Invalid Loom archive entry:',
        'Loom release paths must not contain reparse points:',
        '$entry.Name.Length -eq 0',
        '[System.StringComparison]::Ordinal',
        'manifest.json',
        '[System.IO.FileMode]::CreateNew',
        '$entry.Open()'
    ) -ForbiddenText $CommonForbidden

    Assert-ScriptContract -Path $TamperPath -RequiredText @(
        'function New-IntegrityFixture',
        'function New-TraversalZip',
        'function New-WhitespaceEntryZip',
        'ExtraRootExecutable',
        'ExtraCliEntry',
        'CliMetadataMismatch',
        'CliEntryCaseMismatch',
        'CliKindCaseMismatch',
        'ForwardSlashPaths',
        'no-newline',
        'extra-line',
        'Traversal archive unexpectedly passed shared entry validation.',
        'Non-empty CLI extraction destination unexpectedly passed validation.',
        'Runtime reparse point unexpectedly passed shared layout validation.',
        'ArtifactNamingMismatch',
        'PluginSdkPathMismatch',
        'desktop-wrong',
        'cli-wrong',
        'Loom release integrity tamper contract passed.'
    ) -ForbiddenText $CommonForbidden

    Assert-ScriptContract -Path $PathSafetyPath -RequiredText @(
        'Assert-LoomSafeRelativePath',
        'Get-LoomSafeDescendantFiles',
        'Assert-LoomBuildOutputRoot',
        'Read-LoomBoundedFileBytes',
        'Get-LoomVerifiedFileDigest',
        'Get-LoomArchiveFileEntries',
        'mklink /J',
        'Loom release path safety contract passed.'
    ) -ForbiddenText $CommonForbidden
}
