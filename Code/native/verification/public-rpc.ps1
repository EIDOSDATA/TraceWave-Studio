<#
.SYNOPSIS
    @brief 네이티브 RF 검증 도구가 공개 stdio 요청과 결과 기록을 공유한다.
#>

$utf8 = [Text.UTF8Encoding]::new($false, $true)

function Send-Frame($Session, [string] $Method, [System.Collections.IDictionary] $Parameters, [switch] $Notification)
{
    $frame = [ordered]@{jsonrpc = '2.0'; method = $Method; params = $Parameters}
    if (!$Notification)
    {
        $frame.id = [guid]::NewGuid().ToString()
    }
    $Session.Process.StandardInput.WriteLine((ConvertTo-Json -InputObject $frame -Depth 40 -Compress))
    $Session.Process.StandardInput.Flush()
    if ($Notification)
    {
        return
    }
    $line = $Session.Process.StandardOutput.ReadLineAsync().WaitAsync([TimeSpan]::FromSeconds(20)).GetAwaiter().GetResult()
    Assert-Validation ($null -ne $line) "공개 RF 검증에서 $Method 응답 없이 프로세스가 종료됐습니다."
    $response = ConvertFrom-Json -AsHashtable -Depth 60 -InputObject $line
    Assert-Validation ($response.id -ceq $frame.id) "공개 $Method 응답과 요청 ID가 다릅니다."
    return $response
}

function Open-Session([string] $Mode, [switch] $Runtime)
{
    $start = [Diagnostics.ProcessStartInfo]::new($Core)
    [void]$start.ArgumentList.Add($Mode)
    [void]$start.ArgumentList.Add($Workspace)
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardInputEncoding = $utf8
    $start.StandardOutputEncoding = $utf8
    $start.StandardErrorEncoding = $utf8
    [void]$start.Environment.Remove('TRACEWAVE_OPENEMS')
    if ($Runtime)
    {
        $start.Environment['TRACEWAVE_OPENEMS'] = $OpenEms
    }
    else
    {
        $start.Environment['TRACEWAVE_OPENEMS'] = Join-Path $Workspace 'unavailable/openEMS.exe'
    }
    $process = [Diagnostics.Process]::Start($start)
    $session = @{Process = $process; Errors = $process.StandardError.ReadToEndAsync(); Mode = $Mode}
    try
    {
        if ($Mode -ceq 'mcp-workspace')
        {
            $hello = Send-Frame $session 'initialize' @{protocolVersion = '2025-11-25'}
            Assert-Validation ($hello.result.protocolVersion -ceq '2025-11-25') 'MCP 초기화에 실패했습니다.'
            Send-Frame $session 'notifications/initialized' @{} -Notification
        }
        return $session
    }
    catch
    {
        Close-Session $session
        throw
    }
}

function Close-Session($Session)
{
    try
    {
        $Session.Process.StandardInput.Close()
        if (!$Session.Process.WaitForExit(15000))
        {
            $Session.Process.Kill($true)
            $Session.Process.WaitForExit()
        }
        Assert-Validation ($Session.Process.ExitCode -eq 0) ($Session.Errors.GetAwaiter().GetResult())
    }
    finally
    {
        $Session.Process.Dispose()
    }
}

function Invoke-Public($Session, [string] $Method, [System.Collections.IDictionary] $Envelope, [string] $ExpectedError)
{
    if ($Session.Mode -ceq 'mcp-workspace')
    {
        $arguments = @{}
        foreach ($key in $Envelope.Keys)
        {
            if ($key -cne 'contract_version')
            {
                $arguments[$key] = $Envelope[$key]
            }
        }
        $wire = Send-Frame $Session 'tools/call' @{name = $Method; arguments = $arguments}
        Assert-Validation ($null -ne $wire.result) "MCP의 $Method 응답 형식이 다릅니다."
        $result = $wire.result.structuredContent
        $failed = $wire.result.isError
    }
    else
    {
        $wire = Send-Frame $Session $Method $Envelope
        $failed = $null -ne $wire.error
        $result = if ($failed) { $wire.error } else { $wire.result }
    }
    if ($ExpectedError)
    {
        Assert-Validation ($failed -and $result.data.domain_code -ceq $ExpectedError) "예상 거절 오류가 다릅니다. $Method"
        return
    }
    $details = if ($failed) { ConvertTo-Json -InputObject $result -Depth 20 -Compress } else { '' }
    Assert-Validation (!$failed -and $null -ne $result) "공개 요청이 실패했습니다. $Method $details"
    return $result
}

function New-Envelope([System.Collections.IDictionary] $Context, [System.Collections.IDictionary] $InputValue, [string] $Epoch)
{
    $envelope = @{contract_version = 'rfad.api/2.0'; context = $Context; input = $InputValue}
    if ($Epoch)
    {
        $envelope.request_key_epoch = $Epoch
        $envelope.request_key = [guid]::NewGuid().ToString()
    }
    return $envelope
}

function Wait-Job($Session, $Receipt, [int] $Seconds)
{
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($timer.Elapsed.TotalSeconds -lt $Seconds)
    {
        $status = Invoke-Public $Session 'job.status' (New-Envelope @{} @{job_id = $Receipt.job_id})
        if ($status.state -ceq 'completed')
        {
            return $status.events[-1].operation_result
        }
        if ($status.state -cin @('cancelled', 'failed', 'interrupted'))
        {
            throw ('RF 검증 단계가 완료되기 전에 종료됐습니다. ' + (ConvertTo-Json $status.events[-1] -Depth 15 -Compress))
        }
        Start-Sleep -Milliseconds 200
    }
    throw "RF 검증 단계의 조회 시간이 초과됐습니다. $($Receipt.job_id)"
}

# @brief 표준 출력과 선택한 새 파일에 동일한 검증 결과를 기록한다.
function Publish-Verification([System.Collections.IDictionary] $Result, [string] $Path)
{
    $output = ConvertTo-Json -Depth 40 -InputObject $Result
    if ($Path)
    {
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($Path))
        $file = [IO.File]::Open($Path, [IO.FileMode]::CreateNew)
        try
        {
            $bytes = $utf8.GetBytes($output)
            $file.Write($bytes, 0, $bytes.Length)
        }
        finally
        {
            $file.Dispose()
        }
    }
    $output
}
