<#
.SYNOPSIS
    @brief 공개 네이티브 RF 캠페인의 준비, 실행과 불변 판정 재열기를 검증한다.
.PARAMETER Core
    @param Core 검수할 tracewave-core 실행 파일이다.
.PARAMETER OpenEms
    @param OpenEms nf2ff와 같은 폴더에 있는 네이티브 openEMS 실행 파일이다.
.PARAMETER Workspace
    @param Workspace 새 시험을 게시할 아직 존재하지 않는 작업 영역 경로다.
.PARAMETER PrepareOnly
    @param PrepareOnly 세 고정 격자의 준비와 불변 판정까지만 확인한다.
.PARAMETER ProjectId
    @param ProjectId 재개할 작업 영역의 프로젝트 식별자다.
.PARAMETER ValidationId
    @param ValidationId 재개할 RF 검증의 식별자다.
.PARAMETER Report
    @param Report 결과를 저장할 새 JSON 파일 경로다.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $Core,
    [Parameter(Mandatory)] [string] $OpenEms,
    [Parameter(Mandatory)] [string] $Workspace,
    [switch] $PrepareOnly,
    [guid] $ProjectId = [guid]::Empty,
    [guid] $ValidationId = [guid]::Empty,
    [string] $Report
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'documentation/validation.ps1')
$Core = (Get-Item -LiteralPath $Core).FullName
$OpenEms = (Get-Item -LiteralPath $OpenEms).FullName
$Workspace = [IO.Path]::GetFullPath($Workspace)
$resume = $ValidationId -ne [guid]::Empty
Assert-Validation ($resume -eq ($ProjectId -ne [guid]::Empty)) '재개할 프로젝트와 캠페인 식별자를 함께 지정하십시오.'
Assert-Validation ($resume -eq (Test-Path -LiteralPath $Workspace -PathType Container)) '신규 검증에는 새 작업 영역, 재개에는 기존 작업 영역을 지정하십시오.'
if ($Report)
{
    $Report = [IO.Path]::GetFullPath($Report)
    Assert-Validation (!(Test-Path -LiteralPath $Report)) '이전 검증 보고서를 덮어쓸 수 없습니다.'
}
if (!$resume)
{
    [void][IO.Directory]::CreateDirectory($Workspace)
}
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

# @brief 명시적으로 요청한 단계만 실행하고 실패 또는 실행 중 단계를 다시 접수하지 않는다.
function Invoke-Phase($Session, [string] $CaseId, [string] $Phase, [int] $Seconds)
{
    $current = Invoke-Public $Session 'rf.validation.get' (New-Envelope $context ($identity + @{report_id = $null}))
    $case = $current.cases | Where-Object case_id -CEQ $CaseId
    $entry = $case.phase_states[$Phase]
    if ($entry)
    {
        Assert-Validation ($entry.state -ceq 'completed') "이전 단계를 재시도할 수 없습니다. $CaseId / $Phase / $($entry.state)"
        return
    }
    $request = New-Envelope $context ($identity + @{case_id = $CaseId; phase = $Phase}) $epoch
    $ticket = Invoke-Public $Session 'rf.validation.advance' $request
    $replayed = Invoke-Public $Session 'rf.validation.advance' $request
    Assert-Validation ($ticket.job_id -ceq $replayed.job_id) "같은 RF 요청이 중복 접수됐습니다. $CaseId / $Phase"
    if ($Phase -ceq 'solve')
    {
        Write-Information "$CaseId 실제 openEMS 실행 $($ticket.job_id)" -InformationAction Continue
    }
    $result = Wait-Job $Session $ticket $Seconds
    $phaseJobs.Add(@{case_id = $CaseId; phase = $Phase; job_id = $ticket.job_id; result = $result})
}

$cases = @('dipole-1', 'dipole-2', 'dipole-3')
$phaseJobs = [Collections.Generic.List[object]]::new()
$reports = [Collections.Generic.List[object]]::new()
$projectPath = 'projects/independent-rf'
$jsonRpc = Open-Session 'serve-workspace' -Runtime
try
{
    $epoch = (Invoke-Public $jsonRpc 'capabilities.get' (New-Envelope @{} @{})).idempotency_policy.request_key_epoch
    if ($resume)
    {
        $context = @{project_id = $ProjectId.ToString()}
        $identity = @{validation_id = $ValidationId.ToString()}
        $openRequest = New-Envelope @{} @{path = $projectPath; open_mode = 'open'} $epoch
        $opened = Wait-Job $jsonRpc (Invoke-Public $jsonRpc 'project.open' $openRequest) 30
        Assert-Validation ($opened.project_id -ceq $context.project_id) '작업 영역의 프로젝트 식별자가 다릅니다.'
        $view = Invoke-Public $jsonRpc 'rf.validation.get' (New-Envelope $context ($identity + @{report_id = $null}))
        Assert-Validation ($view.snapshot.revision_id -ceq $opened.revision_id) '캠페인의 봉인 개정과 현재 프로젝트 개정이 다릅니다.'
        $offset = 0
        do
        {
            $prior = Invoke-Public $jsonRpc 'rf.validation.reports' (New-Envelope $context ($identity + @{offset = $offset; limit = 25}))
            foreach ($reportEntry in $prior.items)
            {
                $reports.Add($reportEntry)
            }
            $offset = $prior.next_offset
        } while ($null -ne $offset)
        $reports.Reverse()
    }
    else
    {
        $newProject = New-Envelope @{} @{path = $projectPath; open_mode = 'create'; name = '독립 RF 캠페인'} $epoch
        $opened = Wait-Job $jsonRpc (Invoke-Public $jsonRpc 'project.open' $newProject) 30
        $context = @{project_id = $opened.project_id}
        $review = @{expected_revision = $opened.revision_id; name = '고정 PEC 세 격자와 차단 사례'}
        $preview = Invoke-Public $jsonRpc 'rf.validation.preview' (New-Envelope $context $review)
        Assert-Validation ($preview.execution_available -and $preview.definition.cases.Count -eq 9) '고정 RF 정의와 실행 조건이 다릅니다.'
        $review.review_hash = $preview.review_hash
        $creation = New-Envelope $context $review $epoch
        $created = Invoke-Public $jsonRpc 'rf.validation.create' $creation
        $replayed = Invoke-Public $jsonRpc 'rf.validation.create' $creation
        Assert-Validation ($replayed.validation_id -ceq $created.validation_id) '같은 캠페인 생성 요청이 중복 접수됐습니다.'
        $identity = @{validation_id = $created.validation_id}
        foreach ($blocked in @('sheet-1', 'sheet-2', 'sheet-3', 'finite_feed-1', 'finite_feed-2', 'finite_feed-3'))
        {
            $attempt = New-Envelope $context ($identity + @{case_id = $blocked; phase = 'plan'}) $epoch
            Invoke-Public $jsonRpc 'rf.validation.advance' $attempt 'E_UNSUPPORTED'
        }
    }
    foreach ($caseId in $cases)
    {
        Invoke-Phase $jsonRpc $caseId 'plan' 30
        Invoke-Phase $jsonRpc $caseId 'prepare' 130
        if (!$resume -and $caseId -ceq $cases[0])
        {
            $attempt = New-Envelope $context ($identity + @{case_id = $caseId; phase = 'solve'}) $epoch
            Invoke-Public $jsonRpc 'rf.validation.advance' $attempt 'E_CONFLICT'
        }
    }
    if ($reports.Count -eq 0)
    {
        $reports.Add((Invoke-Public $jsonRpc 'rf.validation.assess' (New-Envelope $context $identity $epoch)))
    }
    if (!$PrepareOnly)
    {
        foreach ($caseId in $cases)
        {
            Invoke-Phase $jsonRpc $caseId 'solve' 330
        }
    }
    $saved = Wait-Job $jsonRpc (Invoke-Public $jsonRpc 'project.save' (New-Envelope $context @{expected_revision = $opened.revision_id} $epoch)) 30
    Assert-Validation ($saved.saved_revision -ceq $opened.revision_id) '검증 중 프로젝트 개정이 바뀌었습니다.'
}
finally
{
    Close-Session $jsonRpc
}

if (!$PrepareOnly)
{
    $mcp = Open-Session 'mcp-workspace' -Runtime
    try
    {
        $epoch = (Invoke-Public $mcp 'capabilities.get' (New-Envelope @{} @{})).idempotency_policy.request_key_epoch
        foreach ($caseId in $cases)
        {
            Invoke-Phase $mcp $caseId 'postprocess' 130
        }
        $last = Invoke-Public $mcp 'rf.validation.get' (New-Envelope $context ($identity + @{report_id = $reports[-1].report_id}))
        if (@($last.rows | Where-Object state -CEQ 'identical').Count -ne 3)
        {
            $reports.Add((Invoke-Public $mcp 'rf.validation.assess' (New-Envelope $context $identity $epoch)))
        }
    }
    finally
    {
        Close-Session $mcp
    }
}

$reopen = Open-Session 'mcp-workspace'
try
{
    $epoch = (Invoke-Public $reopen 'capabilities.get' (New-Envelope @{} @{})).idempotency_policy.request_key_epoch
    $openRequest = New-Envelope @{} @{path = $projectPath; open_mode = 'open'} $epoch
    $reopened = Wait-Job $reopen (Invoke-Public $reopen 'project.open' $openRequest) 30
    $originalDocument = ConvertTo-Json -InputObject $opened.document -Depth 40 -Compress
    $reopenedDocument = ConvertTo-Json -InputObject $reopened.document -Depth 40 -Compress
    Assert-Validation ($reopened.revision_id -ceq $opened.revision_id -and $reopened.saved_revision -ceq $opened.revision_id -and
        $reopenedDocument -ceq $originalDocument) '다시 연 프로젝트의 개정 또는 원본이 바뀌었습니다.'
    foreach ($receipt in $reports)
    {
        $request = New-Envelope $context ($identity + @{report_id = $receipt.report_id})
        $record = Invoke-Public $reopen 'rf.validation.get' $request
        Assert-Validation ($record.assessment_hash -ceq $receipt.assessment_hash -and $record.status -ceq 'partial_evidence') '보존 판정 해시나 상태가 다릅니다.'
        Assert-Validation (!$record.physics_validated -and $null -eq $record.manufacturing -and $null -eq $record.measurement) '미정 검증 조건이 임의로 확정됐습니다.'
    }
    if (!$PrepareOnly)
    {
        $matches = @($record.rows | Where-Object state -CEQ 'identical')
        Assert-Validation ($matches.Count -eq 3 -and $record.usage.native_solves.value -eq 3 -and
            $record.usage.worker_calls.value -eq 9) '보존한 세 재후처리 또는 누적 작업 수가 다릅니다.'
    }
}
finally
{
    Close-Session $reopen
}

$output = ConvertTo-Json -Depth 40 -InputObject ([ordered]@{workspace = $Workspace; prepare_only = [bool]$PrepareOnly;
    resumed = $resume; project_id = $opened.project_id; revision_id = $opened.revision_id; validation_id = $identity.validation_id;
    jobs = $phaseJobs; reports = $reports; usage = $record.usage; physics_validated = $false})
if ($Report)
{
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($Report))
    $file = [IO.File]::Open($Report, [IO.FileMode]::CreateNew)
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
