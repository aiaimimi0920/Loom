param(
    [string]$DaemonExecutable = ".\target\debug\loom-daemon.exe",
    [string]$FrameworkArtifactRoot = ".loom-art-store-data\frameworks",
    [string]$McpServerArtifactRoot = ".loom-art-store-data\mcp-servers",
    [string]$ArtArtifactRoot = ".loom-art-store-data\arts",
    [string]$LargeImagePath = "",
    [string]$OtterImageSearchTestExecutable = ""
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
$script:DaemonRequestHeaders = @{}

$sampleArtInstallModuleRoot = Join-Path $PSScriptRoot "sample-art-install"
@("Common.ps1", "Http.ps1", "Packages.ps1", "ImageSearchApiFixture.ps1") | ForEach-Object {
    . (Join-Path $sampleArtInstallModuleRoot $_)
}

$scriptRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$repoRoot = Split-Path -Parent (Split-Path -Parent $scriptRoot)
$daemonPath = if ([System.IO.Path]::IsPathRooted($DaemonExecutable)) {
    [System.IO.Path]::GetFullPath($DaemonExecutable)
}
else {
    [System.IO.Path]::GetFullPath((Join-Path $repoRoot $DaemonExecutable))
}
$frameworkRootPath = if ([System.IO.Path]::IsPathRooted($FrameworkArtifactRoot)) {
    [System.IO.Path]::GetFullPath($FrameworkArtifactRoot)
}
else {
    [System.IO.Path]::GetFullPath((Join-Path $repoRoot $FrameworkArtifactRoot))
}
$mcpServerRootPath = if ([System.IO.Path]::IsPathRooted($McpServerArtifactRoot)) {
    [System.IO.Path]::GetFullPath($McpServerArtifactRoot)
}
else {
    [System.IO.Path]::GetFullPath((Join-Path $repoRoot $McpServerArtifactRoot))
}
$artRootPath = if ([System.IO.Path]::IsPathRooted($ArtArtifactRoot)) {
    [System.IO.Path]::GetFullPath($ArtArtifactRoot)
}
else {
    [System.IO.Path]::GetFullPath((Join-Path $repoRoot $ArtArtifactRoot))
}
Assert-True (Test-Path -LiteralPath $daemonPath -PathType Leaf) "Loom daemon executable not found: $daemonPath"
$largeImagePathResolved = if ([string]::IsNullOrWhiteSpace($LargeImagePath)) {
    ""
}
elseif ([System.IO.Path]::IsPathRooted($LargeImagePath)) {
    [System.IO.Path]::GetFullPath($LargeImagePath)
}
else {
    [System.IO.Path]::GetFullPath((Join-Path $repoRoot $LargeImagePath))
}
if (-not [string]::IsNullOrWhiteSpace($largeImagePathResolved)) {
    Assert-True (Test-Path -LiteralPath $largeImagePathResolved -PathType Leaf) "Large image fixture not found: $largeImagePathResolved"
}

$controlPlane = Join-Path ([System.IO.Path]::GetTempPath()) ("loom-sample-art-install-" + [guid]::NewGuid().ToString("N"))
$configuration = Join-Path $controlPlane "configuration"
$runStore = Join-Path $controlPlane "runs.sqlite3"
$stdoutPath = Join-Path $controlPlane "daemon.stdout.log"
$stderrPath = Join-Path $controlPlane "daemon.stderr.log"
$port = Get-FreePort
do {
    $imageSearchApiPort = Get-FreePort
} while ($imageSearchApiPort -eq $port)
do {
    $imageFixturePort = Get-FreePort
} while ($imageFixturePort -in @($port, $imageSearchApiPort))
do {
    $stockApiPort = Get-FreePort
} while ($stockApiPort -in @($port, $imageSearchApiPort, $imageFixturePort))
$baseUrl = "http://127.0.0.1:$port"
$daemon = $null
$imageSearchApiFixture = $null
$imageFixture = $null
$stockApiFixture = $null
$imageSearchApiReadyPath = Join-Path $controlPlane "image-search-api-ready"
$imageSearchApiRequestPath = Join-Path $controlPlane "image-search-api-requests.txt"
$imageSearchApiStdoutPath = Join-Path $controlPlane "image-search-api.stdout.log"
$imageSearchApiStderrPath = Join-Path $controlPlane "image-search-api.stderr.log"
$imageFixtureReadyPath = Join-Path $controlPlane "image-fixture-ready"
$imageFixtureRequestPath = Join-Path $controlPlane "image-fixture-requests.txt"
$imageFixtureStdoutPath = Join-Path $controlPlane "image-fixture.stdout.log"
$imageFixtureStderrPath = Join-Path $controlPlane "image-fixture.stderr.log"
$stockApiReadyPath = Join-Path $controlPlane "stock-api-ready"
$stockApiRequestPath = Join-Path $controlPlane "stock-api-requests.txt"
$stockApiStdoutPath = Join-Path $controlPlane "stock-api.stdout.log"
$stockApiStderrPath = Join-Path $controlPlane "stock-api.stderr.log"
$succeeded = $false
$oldEnvironment = @{}
foreach ($name in @("LOOM_DAEMON_HOST", "LOOM_DAEMON_PORT", "LOOM_DAEMON_TOKEN", "LOOM_IMAGE_SEARCH_ALLOW_LOOPBACK_IMAGES", "LOOM_CONTROL_PLANE_ROOT", "LOOM_CONFIGURATION_ROOT", "LOOM_RUN_STORE_PATH", "LOOM_CAPABILITY_MANIFEST_DIR")) {
    $oldEnvironment[$name] = [System.Environment]::GetEnvironmentVariable($name)
}
[Environment]::SetEnvironmentVariable("LOOM_IMAGE_SEARCH_ALLOW_LOOPBACK_IMAGES", "1", "Process")

$image = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg=="
$comparisonImage = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAADklEQVR4nGNwaDjQAMIAEQkEAYDcaYUAAAAASUVORK5CYII="
$frameworkIds = @("process", "cloud_api", "mcp", "workflow")
$colorTransferParams = @{
    strength = 80
    gamma = 1.2
    exposure = -0.2
    contrast = 10
    highlights = -5
    shadows = 5
    whites = 3
    blacks = -3
    temperature = 10
    tint = -5
    saturation = 12
    vibrance = 8
    hue = 15
    split_h_hue = 35
    split_h_sat = 10
    split_s_hue = 215
    split_s_sat = 8
    split_balance = -10
    skin_protection = $true
}
$artCases = @(
    @{ id = "custom-1770146354922"; arguments = @{ inputs = @{ input = $image }; params = @{ quality_num = 90; lossless = $true } } },
    @{ id = "custom-remove-bg-cloud"; arguments = @{ inputs = @{ input = $image }; params = @{} } },
    @{ id = "custom-1770131241684"; arguments = @{ inputs = @{ input = $image; reference = $image }; params = $colorTransferParams } },
    @{ id = "image-ab-compare"; arguments = @{ inputs = @{ input = $image; reference = $comparisonImage }; params = @{} } },
    @{ id = "custom-image-search"; arguments = @{ inputs = @{}; params = @{ query = "loom package smoke"; count = 3 } } }
)

New-Item -ItemType Directory -Force -Path $controlPlane, $configuration | Out-Null
try {
    $sourceImageSearchMcpZip = Join-Path $mcpServerRootPath "neuro-image-search.zip"
    Assert-True (Test-Path -LiteralPath $sourceImageSearchMcpZip -PathType Leaf) "Image-search MCP ZIP missing: $sourceImageSearchMcpZip"
    $sourceStockApiMcpZip = Join-Path $mcpServerRootPath "stock-api.zip"
    Assert-True (Test-Path -LiteralPath $sourceStockApiMcpZip -PathType Leaf) "stock-api MCP ZIP missing: $sourceStockApiMcpZip"
    $imageSearchMcpFixtureZip = Join-Path $controlPlane "neuro-image-search-fixture.zip"
    $stockApiMcpFixtureZip = Join-Path $controlPlane "stock-api-fixture.zip"
    $sourceImageSearchArtZip = Join-Path $artRootPath "custom-image-search.zip"
    Assert-True (Test-Path -LiteralPath $sourceImageSearchArtZip -PathType Leaf) "Image-search Art ZIP missing: $sourceImageSearchArtZip"
    $imageSearchArtFixtureZip = Join-Path $controlPlane "custom-image-search-fixture.zip"
    New-LoopbackImageSearchArtFixturePackage `
        -SourceZip $sourceImageSearchArtZip `
        -DestinationZip $imageSearchArtFixtureZip `
        -WorkRoot $controlPlane
    $loopbackImageFixture = Join-Path $scriptRoot "fixtures\LoopbackImageFixture.ps1"
    Assert-True (Test-Path -LiteralPath $loopbackImageFixture -PathType Leaf) "Loopback image fixture is missing: $loopbackImageFixture"
    $imageFixture = Start-PowerShellFixtureProcess `
        -ScriptPath $loopbackImageFixture `
        -Parameters @{ Port = $imageFixturePort; ReadyPath = $imageFixtureReadyPath; RequestPath = $imageFixtureRequestPath; ImageBase64 = $image.Split(',', 2)[1]; SecondImageBase64 = $comparisonImage.Split(',', 2)[1] } `
        -StdoutPath $imageFixtureStdoutPath `
        -StderrPath $imageFixtureStderrPath
    $imageFixtureDeadline = [DateTime]::UtcNow.AddSeconds(10)
    while (-not (Test-Path -LiteralPath $imageFixtureReadyPath -PathType Leaf)) {
        if ($imageFixture.HasExited) {
            throw "Loopback image fixture exited early: $(Read-BoundedRedactedText -Path $imageFixtureStderrPath)"
        }
        if ([DateTime]::UtcNow -ge $imageFixtureDeadline) { throw "Timed out waiting for loopback image fixture." }
        Start-Sleep -Milliseconds 50
    }
    $imageSearchApiFixture = Start-ImageSearchApiFixture `
        -Port $imageSearchApiPort `
        -WorkRoot $controlPlane `
        -ReadyPath $imageSearchApiReadyPath `
        -RequestPath $imageSearchApiRequestPath `
        -ImageUrl "http://127.0.0.1:$imageFixturePort/fixture.png" `
        -SecondImageUrl "http://127.0.0.1:$imageFixturePort/fixture-b.png" `
        -StdoutPath $imageSearchApiStdoutPath `
        -StderrPath $imageSearchApiStderrPath
    $fixtureDeadline = [DateTime]::UtcNow.AddSeconds(10)
    while (-not (Test-Path -LiteralPath $imageSearchApiReadyPath -PathType Leaf)) {
        if ($imageSearchApiFixture.HasExited) {
            throw "Image-search API fixture exited early: $(Read-BoundedRedactedText -Path $imageSearchApiStderrPath)"
        }
        if ([DateTime]::UtcNow -ge $fixtureDeadline) {
            throw "Timed out waiting for image-search API fixture."
        }
        Start-Sleep -Milliseconds 50
    }
    New-ImageSearchFixtureMcpPackage `
        -SourceZip $sourceImageSearchMcpZip `
        -DestinationZip $imageSearchMcpFixtureZip `
        -WorkRoot $controlPlane `
        -Endpoint "http://127.0.0.1:$imageSearchApiPort/res/v1/images/search"

    $stockFixtureScript = Join-Path $scriptRoot "fixtures\StockMonitorApiFixture.ps1"
    Assert-True (Test-Path -LiteralPath $stockFixtureScript -PathType Leaf) "Stock Monitor API fixture is missing: $stockFixtureScript"
    $stockApiFixture = Start-PowerShellFixtureProcess `
        -ScriptPath $stockFixtureScript `
        -Parameters @{ Port = $stockApiPort; ReadyPath = $stockApiReadyPath; RequestPath = $stockApiRequestPath } `
        -StdoutPath $stockApiStdoutPath `
        -StderrPath $stockApiStderrPath
    $stockFixtureDeadline = [DateTime]::UtcNow.AddSeconds(10)
    while (-not (Test-Path -LiteralPath $stockApiReadyPath -PathType Leaf)) {
        if ($stockApiFixture.HasExited) {
            throw "Stock Monitor API fixture exited early: $(Read-BoundedRedactedText -Path $stockApiStderrPath)"
        }
        if ([DateTime]::UtcNow -ge $stockFixtureDeadline) { throw "Timed out waiting for Stock Monitor API fixture." }
        Start-Sleep -Milliseconds 50
    }
    New-StockApiFixtureMcpPackage `
        -SourceZip $sourceStockApiMcpZip `
        -DestinationZip $stockApiMcpFixtureZip `
        -WorkRoot $controlPlane `
        -TestBaseUrl "http://127.0.0.1:$stockApiPort/"

    $env:LOOM_DAEMON_HOST = "127.0.0.1"
    $env:LOOM_DAEMON_PORT = [string]$port
    $env:LOOM_DAEMON_TOKEN = [Guid]::NewGuid().ToString("N") + [Guid]::NewGuid().ToString("N")
    $script:DaemonRequestHeaders = @{ Authorization = "Bearer $env:LOOM_DAEMON_TOKEN" }
    $env:LOOM_CONTROL_PLANE_ROOT = $controlPlane
    $env:LOOM_CONFIGURATION_ROOT = $configuration
    $env:LOOM_RUN_STORE_PATH = $runStore
    $env:LOOM_CAPABILITY_MANIFEST_DIR = Join-Path $controlPlane "discovery"
    $daemon = Start-Process -FilePath $daemonPath -WorkingDirectory $repoRoot -WindowStyle Hidden -PassThru -RedirectStandardOutput $stdoutPath -RedirectStandardError $stderrPath

    $ready = $false
    for ($attempt = 0; $attempt -lt 120; $attempt++) {
        Start-Sleep -Milliseconds 250
        try {
            $health = Invoke-WebRequest -Uri "$baseUrl/health" -UseBasicParsing -TimeoutSec 2
            if ([int]$health.StatusCode -eq 200) {
                $ready = $true
                break
            }
        }
        catch {
            if ($daemon.HasExited) {
                throw "Loom daemon exited before readiness. stderr=$(Read-BoundedRedactedText -Path $stderrPath)"
            }
        }
    }
    Assert-True $ready "Loom daemon did not become ready. stderr=$(Read-BoundedRedactedText -Path $stderrPath)"

    foreach ($frameworkId in $frameworkIds) {
        $zipPath = Join-Path $frameworkRootPath "$frameworkId.zip"
        Assert-True (Test-Path -LiteralPath $zipPath -PathType Leaf) "Framework ZIP missing: $zipPath"
        $null = Install-Zip -Url $baseUrl -ZipPath $zipPath -Prefix "/v1/frameworks"
    }
    $frameworkStatus = Invoke-LoomJson -Method Get -Url "$baseUrl/v1/frameworks" -Body $null
    foreach ($frameworkId in $frameworkIds) {
        $status = @($frameworkStatus.frameworks | Where-Object { [string]$_.id -eq $frameworkId }) | Select-Object -First 1
        Assert-True ($null -ne $status -and [bool]$status.installed -and [bool]$status.enabled -and [bool]$status.ready) "Framework is not ready after package installation: $frameworkId"
    }

    $installedImageSearchMcp = Install-McpZip -Url $baseUrl -ZipPath $imageSearchMcpFixtureZip
    Assert-True ([string]$installedImageSearchMcp.server.id -eq "neuro-image-search") "Independent image-search MCP package was not installed."
    $installedStockApiMcp = Install-McpZip -Url $baseUrl -ZipPath $stockApiMcpFixtureZip
    Assert-True ([string]$installedStockApiMcp.server.id -eq "stock-api") "Independent stock-api MCP package was not installed."
    Assert-True ([string]$installedStockApiMcp.server.package.version -eq "2.9.0") "Installed stock-api MCP version mismatch."
    $configuredMcp = Invoke-LoomJson `
        -Method Put `
        -Url "$baseUrl/v1/mcp/servers/neuro-image-search/credentials" `
        -Body @{ values = @{ brave_api_key = "loom-package-smoke-key" }; clear = @() }
    Assert-True ([bool]$configuredMcp.server.credentialBound) "Image-search MCP credential was not stored in the MCP scope."
    $installedMcpServers = Invoke-LoomJson -Method Get -Url "$baseUrl/v1/mcp/servers" -Body $null
    Assert-True ((@($installedMcpServers.servers | ForEach-Object { [string]$_.id } | Sort-Object) -join ",") -eq "neuro-image-search,stock-api") "Both independent MCP packages must be installed before Art execution."

    foreach ($case in $artCases) {
        $zipPath = if ($case.id -eq "custom-image-search") {
            $imageSearchArtFixtureZip
        }
        else {
            Join-Path $artRootPath "$($case.id).zip"
        }
        Assert-True (Test-Path -LiteralPath $zipPath -PathType Leaf) "Art ZIP missing: $zipPath"
        $null = Install-Zip -Url $baseUrl -ZipPath $zipPath -Prefix "/v1/arts"
    }
    $stockArtId = "custom-stock-monitor"
    $stockZipPath = Join-Path $artRootPath "$stockArtId.zip"
    Assert-True (Test-Path -LiteralPath $stockZipPath -PathType Leaf) "Stock Monitor Art ZIP missing: $stockZipPath"
    $null = Install-Zip -Url $baseUrl -ZipPath $stockZipPath -Prefix "/v1/arts"
    $tools = Invoke-LoomJson -Method Get -Url "$baseUrl/v1/tools" -Body $null
    foreach ($case in $artCases) {
        Assert-True (@($tools.tools | Where-Object { [string]$_.id -eq $case.id }).Count -eq 1) "Installed Art is not listed: $($case.id)"
    }
    Assert-True (@($tools.tools | Where-Object { [string]$_.id -eq $stockArtId }).Count -eq 1) "Installed Stock Monitor Art is not listed."

    $updatedTools = Invoke-LoomJson -Method Get -Url "$baseUrl/v1/tools" -Body $null
    $updatedImageSearch = @($updatedTools.tools | Where-Object { [string]$_.id -eq "custom-image-search" }) | Select-Object -First 1
    Assert-True ([string]$updatedImageSearch.metadata.mcp.packageId -eq "neuro.official/neuro-image-search") "Image-search Art does not reference the independent MCP package."
    Assert-True ($null -eq $updatedImageSearch.metadata.PSObject.Properties["artUserSettings"]) "Image-search Art must not receive MCP credential bindings."

    $colorTransferManagement = Invoke-LoomJson -Method Get -Url "$baseUrl/v1/arts/custom-1770131241684/management" -Body $null
    $colorTransferParameterIds = @($colorTransferManagement.parameters | ForEach-Object { [string]$_.id })
    Assert-True ($colorTransferParameterIds.Count -eq 19) "Color Transfer management does not expose all 19 RBF-era parameters."
    foreach ($key in $colorTransferParams.Keys) {
        Assert-True ($colorTransferParameterIds -contains $key) "Color Transfer management parameter is missing: $key"
    }
    Assert-True ([string](@($colorTransferManagement.parameters | Where-Object { [string]$_.id -eq "gamma" })[0].parameterType) -eq "number") "Color Transfer gamma parameter type was not preserved."
    Assert-True ([string](@($colorTransferManagement.parameters | Where-Object { [string]$_.id -eq "skin_protection" })[0].parameterType) -eq "boolean") "Color Transfer skin protection parameter type was not preserved."

    foreach ($case in $artCases) {
        if ($case.id -eq "custom-image-search") {
            if ($OtterImageSearchTestExecutable) {
                Invoke-OtterImageSearchJointTest -BaseUrl $baseUrl -WorkRoot $controlPlane `
                    -Executable $OtterImageSearchTestExecutable
            }
            else {
                Assert-InstalledImageSearchSelection -Url "$baseUrl/v1/tools/$($case.id)/execute" `
                    -Arguments $case.arguments -ImageA $image -ImageB $comparisonImage
            }
            continue
        }
        if ($case.id -eq "custom-remove-bg-cloud" -and
                (Test-BackgroundRemovalCredentialBroker -BaseUrl $baseUrl -Arguments $case.arguments)) {
            Write-Host "PASS installed/configured $($case.id) (no provider call)"
            continue
        }
        $executed = Invoke-LoomJson -Method Post -Url "$baseUrl/v1/tools/$($case.id)/execute" -Body @{ arguments = $case.arguments }
        Assert-True ([string]$executed.status -eq "succeeded") "Art execution failed: $($case.id) -> $($executed | ConvertTo-Json -Depth 20 -Compress)"
        $outputBase64 = ""
        $outputBase64Property = $executed.result.PSObject.Properties["output_base64"]
        if ($null -ne $outputBase64Property) {
            $outputBase64 = [string]$outputBase64Property.Value
        }
        $nestedOutputProperty = $executed.result.PSObject.Properties["output"]
        if ([string]::IsNullOrWhiteSpace($outputBase64) -and $null -ne $nestedOutputProperty) {
            $nestedOutputBase64Property = $nestedOutputProperty.Value.PSObject.Properties["output_base64"]
            if ($null -ne $nestedOutputBase64Property) {
                $outputBase64 = [string]$nestedOutputBase64Property.Value
            }
        }
        $contentProperty = $executed.result.PSObject.Properties["content"]
        if ([string]::IsNullOrWhiteSpace($outputBase64) -and $null -ne $contentProperty) {
            $outputBase64 = [string]@($contentProperty.Value)[0].data
        }
        if ([string]::IsNullOrWhiteSpace($outputBase64) -and $null -ne $nestedOutputProperty) {
            $nestedContentProperty = $nestedOutputProperty.Value.PSObject.Properties["content"]
            if ($null -ne $nestedContentProperty) {
                $outputBase64 = [string]@($nestedContentProperty.Value)[0].data
            }
        }
        Assert-True ($outputBase64.StartsWith("data:image/", [System.StringComparison]::Ordinal)) "Art execution did not return an image data URL: $($case.id)"
        if ($case.id -eq "image-ab-compare") {
            $comparisonBase64 = [string]$executed.result.comparison_image.content[0].data
            Assert-True ($comparisonBase64 -ceq $comparisonImage -and $outputBase64 -ceq $image) "A/B execution must return both original images on their distinct ports."
        }
        if ($case.id -eq "custom-1770131241684") {
            Assert-True ([string]$executed.result.algorithm -eq "oklab-statistical-transfer") "Installed Color Transfer did not execute the restored algorithm."
            $appliedParameterIds = @($executed.result.applied_params.PSObject.Properties.Name)
            Assert-True ($appliedParameterIds.Count -eq 19) "Installed Color Transfer did not receive all 19 parameters."
            foreach ($key in $colorTransferParams.Keys) {
                Assert-True ($appliedParameterIds -contains $key) "Installed Color Transfer did not apply parameter: $key"
            }
        }
        Write-Host "PASS installed/executed $($case.id)"
    }

    $stockHostCapabilities = @{
        apiVersion = "1.0"
        runtimes = @("declarative", "javascript")
        nodes = @("view", "row", "column", "stack", "scroll", "text", "image", "icon", "button", "input", "textarea", "number", "slider", "switch", "select", "progress", "divider", "spacer")
        transports = @("loom_resource", "shared_memory")
        capabilities = @("remote_resources", "surface.javascript.v1")
        input = @{ pointer = $true; hover = $true; touch = $true; keyboard = $true }
    }
    $stockAttach = Invoke-LoomJson -Method Post -Url "$baseUrl/v1/surfaces/attach" -Body @{
        artId = $stockArtId
        hookNodeId = "otter-node:stock-monitor-install-smoke"
        deviceId = "device-000-local"
        capabilities = $stockHostCapabilities
    }
    $stockInstanceId = [string]$stockAttach.instance.descriptor.instanceId
    $stockAttachmentProperty = @($stockAttach.instance.attachments.PSObject.Properties)[0]
    $stockAttachmentId = [string]$stockAttachmentProperty.Name
    $stockSnapshot = $stockAttachmentProperty.Value.snapshot
    Assert-True (-not [string]::IsNullOrWhiteSpace($stockInstanceId)) "Stock Monitor Surface instance id is missing."
    Assert-True (-not [string]::IsNullOrWhiteSpace($stockAttachmentId)) "Stock Monitor Surface attachment id is missing."
    Assert-True ([string]$stockSnapshot.runtime -eq "javascript") "Stock Monitor did not select the JavaScript Surface runtime."
    Assert-True (-not [string]::IsNullOrWhiteSpace([string]$stockSnapshot.entryResourceId)) "Stock Monitor JavaScript entry resource is missing."
    Assert-True (@($stockSnapshot.resourceLeases).Count -ge 1) "Stock Monitor JavaScript entry resource lease is missing."
    $stockEventId = "event:stock-refresh-$([Guid]::NewGuid().ToString('N'))"
    $stockAck = Invoke-LoomJson -Method Post -Url "$baseUrl/v1/surfaces/instances/$stockInstanceId/events" -Body @{
        protocolVersion = "loom.surface.v1"
        instanceId = $stockInstanceId
        attachmentId = $stockAttachmentId
        eventId = $stockEventId
        nodeId = "refresh"
        event = "click"
        action = "stock_refresh"
        class = "discrete"
        generation = [int64]$stockAttach.instance.descriptor.generation
        baseRevision = [int64]$stockSnapshot.revision
        payload = @{ code = "SZ000034" }
    }
    Assert-True ([string]$stockAck.status -in @("queued", "running")) "Stock Monitor refresh action was not accepted."
    $stockFinal = Wait-StockSurfaceAction -BaseUrl $baseUrl -InstanceId $stockInstanceId -EventId $stockEventId
    Assert-True ([string]$stockFinal.ack.status -eq "succeeded") "Stock Monitor Surface refresh failed: $($stockFinal.ack | ConvertTo-Json -Depth 10 -Compress)"
    $stockFormalQuote = $stockFinal.record.latestResult.outputs.quote.value
    Assert-True ([string]$stockFormalQuote.provider -eq "stock-api") "Installed Stock Monitor provider mismatch."
    Assert-True ([string]$stockFormalQuote.providerVersion -eq "2.9.0") "Installed Stock Monitor provider version mismatch."
    Assert-True ([string]$stockFormalQuote.source -eq "tencent") "Installed Stock Monitor quote source mismatch."
    Assert-True ([string]$stockFormalQuote.code -eq "SZ000034") "Installed Stock Monitor code mismatch."
    Assert-True ([double]$stockFormalQuote.price -eq 24.99) "Installed Stock Monitor price mismatch."
    Assert-True ([int]$stockFormalQuote.history.rowCount -eq 3) "Installed Stock Monitor formal history row count mismatch."
    Assert-True ([string]$stockFormalQuote.history.rowsIn -eq "authoritativeState.history") "Installed Stock Monitor formal history reference mismatch."
    $stockCurrentAttachment = Get-PropertyValue (Get-PropertyValue $stockFinal.record "attachments") $stockAttachmentId
    $installedStockHistoryRows = @($stockCurrentAttachment.snapshot.authoritativeState.history)
    Assert-True ($installedStockHistoryRows.Count -eq 3) "Installed Stock Monitor K-line count mismatch: count=$($installedStockHistoryRows.Count) history=$($stockFormalQuote.history | ConvertTo-Json -Depth 10 -Compress)"
    $favoriteCodes = @($stockCurrentAttachment.snapshot.authoritativeState.favoriteQuotes | ForEach-Object { [string]$_.code })
    Assert-True (($favoriteCodes -join ",") -eq "SZ000034,SH600519,HK00700,USAAPL") "Installed Stock Monitor did not populate the cross-market favorites: $($favoriteCodes -join ',')"
    Assert-True (@($stockCurrentAttachment.snapshot.authoritativeState.favoriteQuotes | Where-Object { $_.source -eq "tencent" }).Count -eq 4) "The favorites must retain the actual quote source."
    Assert-True ([string]$stockCurrentAttachment.snapshot.authoritativeState.status -eq "ready") "Installed Stock Monitor authoritative state is not ready."
    Assert-True $stockApiFixture.WaitForExit(10000) "Stock Monitor API fixture did not observe stock-api quote and K-line requests."
    $stockFixtureError = Read-BoundedRedactedText -Path $stockApiStderrPath
    Assert-True ([string]::IsNullOrWhiteSpace($stockFixtureError)) "Stock Monitor API fixture failed: $stockFixtureError"
    $capturedStockRequests = Read-BoundedUtf8Text -Path $stockApiRequestPath
    Assert-True ($capturedStockRequests -match '(?m)^GET https://qt\.gtimg\.cn/q=sz000034$') "Installed stock-api MCP did not request the Tencent quote."
    Assert-True ($capturedStockRequests -match '(?m)^GET https://qt\.gtimg\.cn/q=sz000034,sh600519,hk00700,usAAPL$') "Installed stock-api MCP did not request the Tencent favorites batch."
    Assert-True ($capturedStockRequests -match 'GET https://7\.push2his\.eastmoney\.com/api/qt/stock/kline/get\?') "Installed stock-api MCP did not request daily K-line data from the preferred history host."
    Write-Host "PASS installed/executed Surface custom-stock-monitor"

    Assert-True $imageSearchApiFixture.WaitForExit(10000) "Image-search API fixture did not observe the search request."
    Assert-True ($imageSearchApiFixture.ExitCode -eq 0) "Image-search API fixture failed: $(Read-BoundedRedactedText -Path $imageSearchApiStderrPath)"
    $capturedImageSearchRequests = Read-BoundedUtf8Text -Path $imageSearchApiRequestPath
    $searchRequests = @($capturedImageSearchRequests -split '\r?\n' | Where-Object { $_ -clike 'GET *' })
    $expectedSearchRequest = "GET /res/v1/images/search?q=loom%20package%20smoke&count=3&safesearch=strict HTTP/1.1"
    Assert-True ($searchRequests.Count -eq 3 -and @($searchRequests | Where-Object { $_ -cne $expectedSearchRequest }).Count -eq 0) "Image Search must not send its candidate ID to the provider."
    $credentialHeaders = [regex]::Matches($capturedImageSearchRequests, '(?im)^X-Subscription-Token:[ \t]*loom-package-smoke-key[ \t]*\r?$')
    Assert-True ($credentialHeaders.Count -eq 3) "Installed image-search MCP did not use its scoped fixture credential on all three provider requests."
    $capturedImageRequests = Read-BoundedUtf8Text -Path $imageFixtureRequestPath
    Assert-True ($capturedImageRequests -match '(?m)^GET /fixture\.png$') "Installed image-search Art did not download the selected image."
    Assert-True ($capturedImageRequests -match '(?m)^GET /fixture-b\.png$') "Installed image-search Art did not download candidate B."
    $uninstallImageSearch = Invoke-LoomJson `
        -Method Post `
        -Url "$baseUrl/v1/arts/neuro.official%2Fcustom-image-search/uninstall" `
        -Body @{ removeUnusedMcpServers = $true }
    Assert-True ([bool]$uninstallImageSearch.uninstalled) "Image-search Art uninstall did not succeed."
    Assert-True (@($uninstallImageSearch.removedMcpServers) -contains "neuro-image-search") "Unused image-search MCP server was not removed with the Art."
    $mcpAfterArtUninstall = Invoke-LoomJson -Method Get -Url "$baseUrl/v1/mcp/servers" -Body $null
    Assert-True ((@($mcpAfterArtUninstall.servers | ForEach-Object { [string]$_.id }) -join ",") -eq "stock-api") "Stock Monitor's MCP dependency must remain after image-search cleanup."
    $uninstallStockMonitor = Invoke-LoomJson `
        -Method Post `
        -Url "$baseUrl/v1/arts/neuro.official%2Fcustom-stock-monitor/uninstall" `
        -Body @{ removeUnusedMcpServers = $true }
    Assert-True ([bool]$uninstallStockMonitor.uninstalled) "Stock Monitor Art uninstall did not succeed."
    Assert-True (@($uninstallStockMonitor.removedMcpServers) -contains "stock-api") "Unused stock-api MCP server was not removed with the Art."
    $mcpAfterStockUninstall = Invoke-LoomJson -Method Get -Url "$baseUrl/v1/mcp/servers" -Body $null
    Assert-True (@($mcpAfterStockUninstall.servers).Count -eq 0) "Independent MCP servers remained after both dependent Arts were removed."
    if (-not [string]::IsNullOrWhiteSpace($largeImagePathResolved)) {
        $executed = Invoke-LoomJson `
            -Method Post `
            -Url "$baseUrl/v1/tools/custom-1770146354922/execute" `
            -Body @{
                arguments = @{
                    inputs = @{ input = $largeImagePathResolved }
                    params = @{ quality_num = 90; lossless = $true }
                }
            }
        Assert-True ([string]$executed.status -eq "succeeded") "Large-image compression failed: $($executed | ConvertTo-Json -Depth 20 -Compress)"
        $content = @($executed.result.content)
        Assert-True ($content.Count -eq 1 -and [string]$content[0].data -like "data:image/png;base64,*") "Large-image compression did not return a normalized image."
        $executionMetadata = $executed.result.PSObject.Properties["_loomExecution"].Value
        $diagnostics = $executionMetadata.PSObject.Properties["diagnostics"].Value
        Assert-True ([int64]$diagnostics.stdoutBytes -lt 65536) "Large-image compression leaked the image through framework stdout: $($diagnostics.stdoutBytes) bytes"
        Write-Host "PASS large-image compression: input=$((Get-Item -LiteralPath $largeImagePathResolved).Length) stdout=$($diagnostics.stdoutBytes) output=$(([string]$content[0].data).Length)"
    }
    $succeeded = $true
}
finally {
    Stop-ProcessTree -Process $daemon
    Stop-ProcessTree -Process $imageSearchApiFixture
    Stop-ProcessTree -Process $imageFixture
    Stop-ProcessTree -Process $stockApiFixture
    if (-not $succeeded) {
        foreach ($diagnostic in @(
            @{ label = "daemon stdout"; path = $stdoutPath },
            @{ label = "daemon stderr"; path = $stderrPath },
            @{ label = "image-search API stderr"; path = $imageSearchApiStderrPath },
            @{ label = "image fixture requests"; path = $imageFixtureRequestPath },
            @{ label = "image fixture stderr"; path = $imageFixtureStderrPath },
            @{ label = "stock fixture requests"; path = $stockApiRequestPath },
            @{ label = "stock fixture stderr"; path = $stockApiStderrPath }
        )) {
            Write-Host "--- $($diagnostic.label) ---"
            Write-Host (Read-BoundedRedactedText -Path $diagnostic.path)
        }
    }
    foreach ($name in $oldEnvironment.Keys) {
        [System.Environment]::SetEnvironmentVariable($name, $oldEnvironment[$name])
    }
    try {
        Remove-VerifiedTemporaryTree -Path $controlPlane
    }
    catch {
        Write-Warning "Sample Art smoke temporary cleanup was refused or failed: $($_.Exception.Message)"
    }
}

Write-Host "Loom sample Art install/execution smoke passed for $($artCases.Count + 1) Arts and 2 MCP packages."
