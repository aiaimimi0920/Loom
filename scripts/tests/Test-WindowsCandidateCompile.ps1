$ErrorActionPreference = 'Stop'
$root = Join-Path ([IO.Path]::GetTempPath()) ('loom-defender-contract-' + [Guid]::NewGuid())
$repo = Join-Path $root 'Project\Loom'
$scripts = New-Item -ItemType Directory -Path (Join-Path $repo 'scripts')
$subject = Join-Path $scripts.FullName 'Invoke-WindowsCandidateCompile.ps1'
Copy-Item -LiteralPath (Join-Path $PSScriptRoot '..\Invoke-WindowsCandidateCompile.ps1') -Destination $subject

$env:GITHUB_WORKSPACE = $root
$env:LOOM_SCOPED_DEFENDER = 'true'
$env:GITHUB_ACTIONS = 'true'
$env:RUNNER_ENVIRONMENT = 'github-hosted'
$env:RUNNER_OS = 'Windows'
$env:GITHUB_EVENT_NAME = 'push'
$env:GITHUB_REF = 'refs/heads/main'

$preexisting = 'C:\keep-existing'
$ruleAlreadySet = (Join-Path $repo 'target\release\deps\*.rlib') + '\:{PathType:file,ScanTrigger:OnAccess}'
$global:LoomTestRules = [Collections.Generic.List[string]]::new()
$global:LoomTestRules.Add($preexisting)
$global:LoomTestRules.Add($ruleAlreadySet)
$global:LoomTestAddCount = 0
$global:LoomTestFailAt = 0
function Get-MpComputerStatus { [pscustomobject]@{ RealTimeProtectionEnabled = $true; OnAccessProtectionEnabled = $true } }
function Get-MpPreference { [pscustomobject]@{ ExclusionPath = $global:LoomTestRules.ToArray() } }
function Add-MpPreference {
    [CmdletBinding()]param([string]$ExclusionPath)
    if ($ExclusionPath -notmatch '\\target\\release\\deps\\\*\.(rlib|rmeta)\\:\{PathType:file,ScanTrigger:OnAccess\}$') {
        throw 'Overbroad rule'
    }
    $global:LoomTestAddCount++
    $global:LoomTestRules.Add($ExclusionPath)
    if ($global:LoomTestFailAt -eq $global:LoomTestAddCount) { throw 'Mock partial write' }
}
function Remove-MpPreference {
    [CmdletBinding()]param([string]$ExclusionPath)
    if ($ExclusionPath -in @($preexisting, $ruleAlreadySet)) { throw 'Tried to remove pre-existing rule' }
    [void]$global:LoomTestRules.Remove($ExclusionPath)
}
function Assert-Clean {
    if (($global:LoomTestRules.ToArray() -join '|') -ne "$preexisting|$ruleAlreadySet") {
        throw 'Temporary configuration leaked or replaced existing entries'
    }
}

& $subject -Build { if ($global:LoomTestRules.Count -ne 5) { throw 'Missing scoped rules during compile' } }
Assert-Clean
try {
    & $subject -Build { throw 'Mock compile failure' }
    throw 'Build error did not propagate'
} catch {
    if ($_.Exception.Message -ne 'Mock compile failure') { throw }
}
Assert-Clean
$global:LoomTestFailAt = $global:LoomTestAddCount + 2
& $subject -Build { Assert-Clean }
Assert-Clean
$before = $global:LoomTestAddCount
$env:GITHUB_EVENT_NAME = 'pull_request'
& $subject -Build { Assert-Clean }
$env:GITHUB_EVENT_NAME = 'push'
$env:RUNNER_ENVIRONMENT = 'self-hosted'
& $subject -Build { Assert-Clean }
if ($global:LoomTestAddCount -ne $before) { throw 'Untrusted or self-hosted run modified Defender' }

Remove-Item -LiteralPath $subject
foreach ($dir in @($scripts.FullName, $repo, (Join-Path $root 'Project'), $root)) { Remove-Item -LiteralPath $dir }
Write-Host 'Loom scoped Defender contract: PASS'
