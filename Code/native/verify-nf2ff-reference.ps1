<#
.SYNOPSIS
    @brief 고정 PEC 다이폴 한 격자의 네이티브 FDTD와 NF2FF를 공개 요청으로 검증한다.
.PARAMETER Core
    @param Core 검수할 tracewave-core 실행 파일이다.
.PARAMETER OpenEms
    @param OpenEms nf2ff와 같은 폴더에 있는 openEMS 실행 파일이다.
.PARAMETER Workspace
    @param Workspace 아직 존재하지 않는 시험 작업 영역이다.
.PARAMETER GridMm
    @param GridMm 고정 격자 3, 2.5 또는 2 mm를 지정한다.
.PARAMETER Report
    @param Report 결과를 저장할 새 JSON 파일이다.
.PARAMETER PrepareOnly
    @param PrepareOnly 준비한 입력과 원본을 실행기 없는 세션에서 다시 연다.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $Core,
    [Parameter(Mandatory)] [string] $OpenEms,
    [Parameter(Mandatory)] [string] $Workspace,
    [Parameter(Mandatory)] [ValidateScript({$_ -in @(3.0, 2.5, 2.0)})] [double] $GridMm,
    [string] $Report,
    [switch] $PrepareOnly
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'documentation/validation.ps1')
. (Join-Path $PSScriptRoot 'verification/public-rpc.ps1')

$Core = (Get-Item -LiteralPath $Core).FullName
$OpenEms = (Get-Item -LiteralPath $OpenEms).FullName
$Workspace = [IO.Path]::GetFullPath($Workspace)
Assert-Validation (!(Test-Path -LiteralPath $Workspace)) '아직 존재하지 않는 작업 영역을 지정하십시오.'
if ($Report)
{
    $Report = [IO.Path]::GetFullPath($Report)
    Assert-Validation (!(Test-Path -LiteralPath $Report)) '이전 검증 보고서를 덮어쓸 수 없습니다.'
}
[void][IO.Directory]::CreateDirectory($Workspace)

# @brief 공개 파일 참조의 바이트와 해시가 정확히 일치할 때만 그 내용을 읽는다.
function Read-ReferenceArtifact($Reference)
{
    $uri = $Reference.uri
    Assert-Validation ($uri -and ![IO.Path]::IsPathRooted($uri) -and !$uri.Contains('\') -and
        !$uri.Contains(':') -and ('..' -cnotin $uri.Split('/'))) '시험 파일의 작업 영역 상대 경로가 필요합니다.'
    $folder = if ($uri.StartsWith("$projectPath/solver-artifacts/", [StringComparison]::Ordinal))
    {
        Join-Path $Workspace $projectPath
    }
    else
    {
        $Workspace
    }
    $path = Join-Path $folder $uri
    $bytes = [IO.File]::ReadAllBytes($path)
    $digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
    Assert-Validation ($bytes.Length -eq $Reference.bytes -and $digest -ceq $Reference.sha256) "봉인한 시험 파일의 내용이 다릅니다. $uri"
    return ConvertFrom-Json -AsHashtable -Depth 60 -InputObject ($utf8.GetString($bytes))
}

# @brief 접수한 작업과 같은 키의 영수증을 비교하고 최초 종료만 기다린다.
function Invoke-VerificationJob($Session, [string] $Method, [System.Collections.IDictionary] $Envelope, [int] $Seconds)
{
    $ticket = Invoke-Public $Session $Method $Envelope
    $replayed = Invoke-Public $Session $Method $Envelope
    Assert-Validation ($ticket.job_id -and $ticket.job_id -ceq $replayed.job_id) "같은 요청이 중복 접수됐습니다. $Method"
    $result = Wait-Job $Session $ticket $Seconds
    $jobs.Add(@{method = $Method; job_id = $ticket.job_id; state = 'completed'})
    return $result
}

$jobs = [Collections.Generic.List[object]]::new()
$projectPath = 'projects/one-grid-reference'
$profile = 'rfad.openems.reference-benchmark/0.1'
$peer = Open-Session 'serve-workspace' -Runtime
try
{
    $epoch = (Invoke-Public $peer 'capabilities.get' (New-Envelope @{} @{})).idempotency_policy.request_key_epoch
    $new = New-Envelope @{} @{path = $projectPath; open_mode = 'create'; name = '고정 PEC 다이폴 단일 격자'} $epoch
    $opened = Invoke-VerificationJob $peer 'project.open' $new 30
    $context = @{project_id = $opened.project_id}
    $snapshotRequest = New-Envelope $context @{expected_revision = $opened.revision_id; description = '고정 합성 다이폴 참조'} $epoch
    $snapshot = Invoke-VerificationJob $peer 'snapshot.create' $snapshotRequest 30
    $original = Read-ReferenceArtifact $snapshot.artifact
    $inputValue = @{snapshot = @{snapshot_id = $snapshot.snapshot_id; content_hash = $snapshot.content_hash};
        analysis_profile = $profile; runtime_profile = 'auto'; settings = @{case = 'pec-dipole-nf2ff'; grid_mm = $GridMm}}
    $plan = Invoke-VerificationJob $peer 'solver.plan' (New-Envelope $context $inputValue $epoch) 30
    $planRef = $plan.analysis_plan
    $prepared = Invoke-VerificationJob $peer 'solver.prepare' (New-Envelope $context @{
        analysis_plan = @{plan_id = $planRef.plan_id; content_hash = $planRef.content_hash}; budget = @{timeout_seconds = 120}
    } $epoch) 130
    $preparation = Read-ReferenceArtifact $prepared.preparation_artifact
    Assert-Validation ($preparation.profile -ceq $profile -and $preparation.mesh_statistics.fdtd_executed -ceq $false) '준비 자료의 프로파일 또는 단계가 다릅니다.'
    $reportBody = [ordered]@{schema = 'rfad.reference-worker-verification/0.1'; workspace = $Workspace; case = 'pec-dipole-nf2ff';
        grid_mm = $GridMm; prepare_only = [bool]$PrepareOnly; jobs = $jobs; project_id = $opened.project_id;
        runtime_identity = $preparation.runtime_identity; snapshot = $snapshot; analysis_plan = $planRef; prepared_plan = $prepared.prepared_plan;
        preparation_artifact = $prepared.preparation_artifact; mesh_statistics = $preparation.mesh_statistics;
        physics_validated = $false; formal_convergence = 'not_established'; manufacturing = $null; measurement = $null}
    if (!$PrepareOnly)
    {
        $preparedRef = $prepared.prepared_plan
        $task = @{kind = 'em_analysis'; prepared_plan = @{prepared_plan_id = $preparedRef.prepared_plan_id; content_hash = $preparedRef.content_hash};
            execution_mode = 'solve_and_postprocess'}
        Write-Information "실제 openEMS 실행 $GridMm mm" -InformationAction Continue
        $run = Invoke-VerificationJob $peer 'job.submit' (New-Envelope $context @{task_plan = $task; budget = @{timeout_seconds = 300}} $epoch) 330
        $normalized = Read-ReferenceArtifact $run.normalized_result
        $assessment = Read-ReferenceArtifact $run.independent_reference
        $radiation = Read-ReferenceArtifact $run.radiation_result
        Assert-Validation ($radiation.frequencies.Count -eq 1 -and $normalized.termination.iterations -gt 0 -and
            $assessment.schema -ceq 'rfad.dipole-independent-assessment/0.1') '실제 종료나 원거리장의 독립 기준 근거를 확인할 수 없습니다.'
        $view = Invoke-Public $peer 'result.open' (New-Envelope $context @{artifact_id = $run.artifact_id})
        $reportBody.artifact_id = $run.artifact_id
        $reportBody.normalized_result = $run.normalized_result
        $reportBody.termination = $normalized.termination
        $reportBody.independent_assessment = $assessment
    }
}
finally
{
    Close-Session $peer
}

$reopen = Open-Session 'mcp-workspace'
try
{
    $caps = Invoke-Public $reopen 'capabilities.get' (New-Envelope @{} @{})
    $epoch = $caps.idempotency_policy.request_key_epoch
    $before = ConvertTo-Json -Depth 40 -Compress -InputObject $original
    $after = ConvertTo-Json -Depth 40 -Compress -InputObject (Read-ReferenceArtifact $snapshot.artifact)
    $reopenRequest = New-Envelope @{} @{path = $projectPath; open_mode = 'open'} $epoch
    $project = Invoke-VerificationJob $reopen 'project.open' $reopenRequest 30
    Assert-Validation ($after -ceq $before -and $project.revision_id -ceq $opened.revision_id) '다시 연 프로젝트의 저장 개정이나 봉인 원본이 다릅니다.'
    if ($PrepareOnly)
    {
        $again = Read-ReferenceArtifact $prepared.preparation_artifact
        Assert-Validation ($again.profile -ceq $preparation.profile) '다시 읽은 준비 자료의 해시나 프로파일이 다릅니다.'
    }
    else
    {
        $againView = Invoke-Public $reopen 'result.open' (New-Envelope $context @{artifact_id = $run.artifact_id})
        Assert-Validation ((ConvertTo-Json -Depth 40 -Compress -InputObject $view) -ceq
            (ConvertTo-Json -Depth 40 -Compress -InputObject $againView)) '실행기가 없는 세션에서 개별 결과가 달라졌습니다.'
        $task.execution_mode = 'postprocess_only'
        $task.raw_result_id = $run.artifact_id
        $repeated = Invoke-VerificationJob $reopen 'job.submit' (New-Envelope $context @{task_plan = $task; budget = @{timeout_seconds = 120}} $epoch) 130
        $derived = Read-ReferenceArtifact $repeated.normalized_result
        $execution = $derived.raw_manifest.execution.process
        Assert-Validation ($execution.fdtd_executed -ceq $false -and $execution.nf2ff_executed -ceq $false -and
            $run.radiation_result.sha256 -ceq $repeated.radiation_result.sha256 -and
            $run.independent_reference.sha256 -ceq $repeated.independent_reference.sha256 -and
            (ConvertTo-Json -Depth 20 -Compress -InputObject $normalized.samples) -ceq
            (ConvertTo-Json -Depth 20 -Compress -InputObject $derived.samples)) '후처리의 원시 실행 경계 또는 결과 일치 범위가 다릅니다.'
        [void](Read-ReferenceArtifact $run.normalized_result)
        $reportBody.postprocess_result = $repeated.normalized_result
        $reportBody.postprocess_identical = $true
    }
}
finally
{
    Close-Session $reopen
}

$reportBody.status = if ($PrepareOnly) { 'prepared' } else { 'completed' }
$reportBody.native_solves_requested = [int](!$PrepareOnly)
$reportBody.worker_invocations_requested = if ($PrepareOnly) { 1 } else { 3 }
$reportBody.reopened_without_runtime = $true
Publish-Verification $reportBody $Report
