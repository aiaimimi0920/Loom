<# Owns the bounded loopback Brave-compatible image-search API fixture process. #>

function Start-ImageSearchApiFixture {
    param(
        [Parameter(Mandatory = $true)][int]$Port,
        [Parameter(Mandatory = $true)][string]$WorkRoot,
        [Parameter(Mandatory = $true)][string]$ReadyPath,
        [Parameter(Mandatory = $true)][string]$RequestPath,
        [Parameter(Mandatory = $true)][string]$ImageUrl,
        [Parameter(Mandatory = $true)][string]$SecondImageUrl,
        [Parameter(Mandatory = $true)][string]$StdoutPath,
        [Parameter(Mandatory = $true)][string]$StderrPath
    )

    $fixturePath = Join-Path $WorkRoot "image-search-api-fixture.ps1"
    $fixtureSource = @'
param(
    [int]$Port,
    [string]$ReadyPath,
    [string]$RequestPath,
    [string]$ImageUrl,
    [string]$SecondImageUrl
)
$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
$listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, $Port)
$listener.Start()
try {
    [System.IO.File]::WriteAllText($ReadyPath, "ready", [System.Text.UTF8Encoding]::new($false))
    $captured = @()
    for ($requestIndex = 0; $requestIndex -lt 3; $requestIndex++) {
        $client = $listener.AcceptTcpClient()
        try {
            $client.ReceiveTimeout = 5000
            $client.SendTimeout = 5000
            $stream = $client.GetStream()
            $stream.ReadTimeout = 5000
            $stream.WriteTimeout = 5000
            $buffer = New-Object byte[] (64KB)
            $length = 0
            $complete = $false
            while ($length -lt $buffer.Length) {
                $value = $stream.ReadByte()
                if ($value -eq -1) { break }
                $buffer[$length] = [byte]$value
                $length++
                if ($length -ge 4 -and $buffer[$length - 4] -eq 13 -and $buffer[$length - 3] -eq 10 -and $buffer[$length - 2] -eq 13 -and $buffer[$length - 1] -eq 10) {
                    $complete = $true
                    break
                }
            }
            if (-not $complete) {
                throw "Image-search fixture HTTP headers exceeded 64 KiB or ended early."
            }
            $headerText = [System.Text.Encoding]::ASCII.GetString($buffer, 0, $length - 4)
            $lines = @($headerText -split "`r`n")
            $captured += $lines
            $captured += ""
            $requestLine = [string]$lines[0]
            if ($requestLine -like "GET /res/v1/images/search?*") {
                $urls = switch ($requestIndex) {
                    0 { $ImageUrl; $SecondImageUrl }
                    1 { $SecondImageUrl; $ImageUrl }
                    2 { $ImageUrl }
                }
                $results = @(foreach ($url in $urls) {
                    @{
                        title = "Installed package fixture"
                        url = "https://example.test/source"
                        source = "example.test"
                        thumbnail = @{ src = $url }
                        properties = @{ url = $url; height = 1 }
                    }
                })
                $body = @{ results = $results } | ConvertTo-Json -Depth 10 -Compress
                $bodyBytes = [System.Text.Encoding]::UTF8.GetBytes($body)
                $contentType = "application/json; charset=utf-8"
                $status = "200 OK"
            }
            else {
                $bodyBytes = [System.Text.Encoding]::UTF8.GetBytes("not found")
                $contentType = "text/plain"
                $status = "404 Not Found"
            }
            $header = "HTTP/1.1 $status`r`nContent-Type: $contentType`r`nContent-Length: $($bodyBytes.Length)`r`nConnection: close`r`n`r`n"
            $headerBytes = [System.Text.Encoding]::ASCII.GetBytes($header)
            $stream.Write($headerBytes, 0, $headerBytes.Length)
            $stream.Write($bodyBytes, 0, $bodyBytes.Length)
            $stream.Flush()
        }
        finally {
            $client.Dispose()
        }
    }
    [System.IO.File]::WriteAllLines($RequestPath, $captured, [System.Text.UTF8Encoding]::new($false))
}
finally {
    $listener.Stop()
}
'@
    Write-Utf8NoBomFile -Path $fixturePath -Content ($fixtureSource + "`n")
    return Start-PowerShellFixtureProcess `
        -ScriptPath $fixturePath `
        -Parameters @{ Port = $Port; ReadyPath = $ReadyPath; RequestPath = $RequestPath; ImageUrl = $ImageUrl; SecondImageUrl = $SecondImageUrl } `
        -StdoutPath $StdoutPath `
        -StderrPath $StderrPath
}

function Assert-InstalledImageSearchSelection {
    param([string]$Url, [hashtable]$Arguments, [string]$ImageA, [string]$ImageB)

    $initial = Invoke-LoomJson -Method Post -Url $Url -Body @{ arguments = $Arguments }
    Assert-True ([string]$initial.status -ceq "succeeded") "Initial installed Image Search request failed."
    $initialCandidates = $initial.result.loomMetadata.candidates
    $items = @($initialCandidates.items)
    Assert-True ($items.Count -eq 2) "Initial Image Search result must have two candidates."
    Assert-True ($items[0].imageUrl -ceq $ImageA -and $items[1].imageUrl -ceq $ImageB) "Initial Image Search order or bytes differ."
    Assert-True ($initialCandidates.selectedIndex -eq 0 -and $initial.result.content[0].data -ceq $ImageA) "Initial Image Search must publish A."
    $candidateId = [string]$items[1].id
    $sha256 = [Security.Cryptography.SHA256]::Create()
    try { $digest = $sha256.ComputeHash([Convert]::FromBase64String($ImageB.Split(',', 2)[1])) }
    finally { $sha256.Dispose() }
    $expectedId = "sha256:" + [BitConverter]::ToString($digest).Replace("-", "").ToLowerInvariant()
    Assert-True ($candidateId -ceq $expectedId) "Image Search candidate identity must match B's original encoded bytes."

    $selection = $Arguments.params.Clone()
    $selection.result_candidate_id = $candidateId
    $reordered = Invoke-LoomJson -Method Post -Url $Url -Body @{ arguments = $selection }
    Assert-True ([string]$reordered.status -ceq "succeeded") "Image Search selection failed after the provider reordered its results."
    $reorderedCandidates = $reordered.result.loomMetadata.candidates
    $items = @($reorderedCandidates.items)
    Assert-True ($items.Count -eq 2 -and $items[0].imageUrl -ceq $ImageB -and $items[1].imageUrl -ceq $ImageA) "Fixture did not deliver the changed candidate order."
    Assert-True ($reordered.result.content[0].data -ceq $ImageB -and
        $reordered.result.selectedCandidate -ceq $candidateId -and $reorderedCandidates.selectedIndex -eq 0) "Reordered Image Search must publish exactly the original B."

    Assert-ArtExecutionFailure -Url $Url -Arguments $selection -Expected "The selected image is no longer available."
    Write-Host "PASS installed Image Search: A/B -> B/A retained B; A-only rejected without a replacement"
}

function Invoke-OtterImageSearchJointTest {
    param([string]$BaseUrl, [string]$WorkRoot, [string]$Executable)

    $exe = Get-Item -LiteralPath $Executable
    Assert-True (-not $exe.PSIsContainer -and $exe.FullName -match '^C:\\.*\.exe$') "Use the explicit native test EXE on C:."
    $test = "desktop::application::execution_start::tests::image_search::installed_loom_image_search_keeps_selected_formal_image"
    $stdout = Join-Path $WorkRoot "otter-image-search.stdout.log"
    $stderr = Join-Path $WorkRoot "otter-image-search.stderr.log"
    $previousProfile = [Environment]::GetEnvironmentVariable("OTTER_NATIVE_PROFILE_DIR")
    $child = $null
    $bridge = Invoke-LoomJson -Method Post -Url "$BaseUrl/v1/hook-bridge/start" -Body @{ port = 0 }
    Assert-True ([bool]$bridge.running) "Loom Bridge did not start."
    try {
        $env:OTTER_NATIVE_PROFILE_DIR = Join-Path $WorkRoot "otter-profile"
        $child = Start-Process -FilePath $exe.FullName -WorkingDirectory $WorkRoot -WindowStyle Hidden `
            -ArgumentList @("--exact", $test, "--ignored", "--nocapture") -PassThru `
            -RedirectStandardOutput $stdout -RedirectStandardError $stderr
        # Retain the native process handle so Windows PowerShell can read the exit code after wait.
        $null = $child.Handle
        Assert-True $child.WaitForExit(65000) "Otter Image Search joint test timed out."
        $testOutput = Read-BoundedRedactedText -Path $stdout
        $exitCode = $child.ExitCode
        Assert-True ($null -ne $exitCode -and $exitCode -eq 0 -and $testOutput.Contains("1 passed;")) `
            "Otter Image Search joint test failed (exit=$exitCode): $testOutput`n$(Read-BoundedRedactedText -Path $stderr)"
        Write-Host "PASS Otter Image Search formal output and missing-candidate rejection, native test SHA-256 $((Get-FileHash -LiteralPath $exe.FullName).Hash)"
    }
    finally {
        Stop-ProcessTree -Process $child
        [Environment]::SetEnvironmentVariable("OTTER_NATIVE_PROFILE_DIR", $previousProfile, "Process")
        $stopped = Invoke-LoomJson -Method Post -Url "$BaseUrl/v1/hook-bridge/stop" -Body @{}
        Assert-True (-not [bool]$stopped.running) "Loom Bridge did not stop."
    }
}
