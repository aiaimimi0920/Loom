param(
    [Parameter(Mandatory = $true)][int]$Port,
    [Parameter(Mandatory = $true)][string]$ReadyPath,
    [Parameter(Mandatory = $true)][string]$RequestPath
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

function Write-Utf8NoBom {
    param([string]$Path, [string]$Value)
    $parent = Split-Path -Parent $Path
    if ($parent) { New-Item -ItemType Directory -Force -Path $parent | Out-Null }
    [IO.File]::WriteAllText($Path, $Value, [Text.UTF8Encoding]::new($false))
}

function Write-Response {
    param(
        [System.Net.HttpListenerContext]$Context,
        [string]$Body,
        [string]$ContentType,
        [int]$StatusCode = 200
    )
    $bytes = [Text.UTF8Encoding]::new($false).GetBytes($Body)
    $Context.Response.StatusCode = $StatusCode
    $Context.Response.ContentType = $ContentType
    $Context.Response.ContentLength64 = $bytes.Length
    $Context.Response.OutputStream.Write($bytes, 0, $bytes.Length)
    $Context.Response.OutputStream.Close()
}

function Write-JsonResponse {
    param(
        [System.Net.HttpListenerContext]$Context,
        [object]$Value,
        [int]$StatusCode = 200
    )
    Write-Response `
        -Context $Context `
        -Body ($Value | ConvertTo-Json -Depth 30 -Compress) `
        -ContentType "application/json; charset=utf-8" `
        -StatusCode $StatusCode
}

$listener = [System.Net.HttpListener]::new()
$listener.Prefixes.Add("http://127.0.0.1:$Port/")
$listener.IgnoreWriteExceptions = $true
$listener.Start()
Write-Utf8NoBom -Path $RequestPath -Value ""
Write-Utf8NoBom -Path $ReadyPath -Value "ready`n"

$served = @{}
try {
    while ($served.Count -lt 3) {
        $context = $listener.GetContext()
        if ($context.Request.Url.AbsolutePath -ne "/proxy") {
            Write-JsonResponse -Context $context -Value @{ error = "not found" } -StatusCode 404
            continue
        }
        $target = [Uri]::UnescapeDataString([string]$context.Request.QueryString["url"])
        [IO.File]::AppendAllText(
            $RequestPath,
            "$($context.Request.HttpMethod) $target`n",
            [Text.UTF8Encoding]::new($false)
        )
        if ($target -cmatch '^https://qt\.gtimg\.cn/q=(sz000034(?:,sh600519,hk00700,usAAPL)?)$') {
            $codes = $Matches[1].Split(",")
            $rows = foreach ($code in $codes) {
                $fields = New-Object string[] 35
                $fields[1] = if ($code -ceq "sz000034") { "Digital China" } else { "Fixture $code" }
                $fields[3] = "24.99"
                $fields[4] = "24.89"
                $fields[33] = "25.20"
                $fields[34] = "24.60"
                'v_{0}="{1}"' -f $code, ($fields -join "~")
            }
            Write-Response -Context $context -Body ($rows -join ";`n") -ContentType "text/plain"
            $served[$(if ($codes.Count -eq 1) { "quote" } else { "favorites" })] = $true
        }
        elseif ($target -match 'push2his\.eastmoney\.com/api/qt/stock/kline/get\?' -and $target -match 'secid=0(?:%2E|\.)000034' -and $target -match 'klt=(?:1|101)(?:&|$)') {
            Write-JsonResponse -Context $context -Value ([ordered]@{
                rc = 0
                data = [ordered]@{ klines = @(
                    "2026-08-14 14:45,24.50,24.60,24.80,24.30,100000",
                    "2026-08-14 14:50,24.62,24.75,24.90,24.55,120000",
                    "2026-08-14 14:55,24.80,24.99,25.20,24.60,150000"
                ) }
            })
            $served["history"] = $true
        }
        elseif ($target -match '^https://stock\.xueqiu\.com/v5/stock/realtime/(?:pankou|quotec)\.json\?') {
            Write-JsonResponse -Context $context -Value @{ error_code = 0; data = $null }
        }
        else {
            throw "Unexpected stock-api target: $target"
        }
    }
}
finally {
    $listener.Stop()
    $listener.Close()
}
