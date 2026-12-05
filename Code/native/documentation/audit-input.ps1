<#
.SYNOPSIS
    @brief 현행 승인 연결 문서, 코드·시험 근거와 실행 중인 공개 기능을 읽는다.
#>

function Get-AuditText([string] $Path)
{
    return $auditEncoding.GetString([IO.File]::ReadAllBytes($Path)).Replace("`r`n", "`n").Replace("`r", "`n")
}

function Get-AuditReference([string] $Path, [string] $Text, [string] $GitRef = '')
{
    $bytes = $auditEncoding.GetBytes($Text)
    $stream = [IO.MemoryStream]::new($bytes, $false)
    try
    {
        $reference = [ordered]@{
            path = [IO.Path]::GetRelativePath($root, $Path).Replace('\', '/')
            text_sha256 = (Get-FileHash -Algorithm SHA256 -InputStream $stream).Hash.ToLowerInvariant()
            utf8_bytes = $bytes.Length
        }
        if ($GitRef)
        {
            $reference.git_ref = $GitRef
        }
        return $reference
    }
    finally
    {
        $stream.Dispose()
    }
}

function Start-AuditProcess([string] $Executable, [string[]] $Arguments, [switch] $InputFrame)
{
    $start = [Diagnostics.ProcessStartInfo]::new($Executable)
    $start.WorkingDirectory = $root
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.StandardOutputEncoding = $auditEncoding
    if ($InputFrame)
    {
        $start.RedirectStandardInput = $true
        $start.StandardInputEncoding = $auditEncoding
    }
    foreach ($argument in $Arguments)
    {
        $start.ArgumentList.Add($argument)
    }
    return [Diagnostics.Process]::Start($start)
}

function Read-AuditHistoricalText([string] $Relative)
{
    $reference = 'r1-rc10'
    $probe = Start-AuditProcess $auditGit @('cat-file', 'blob', "${reference}:$Relative")
    try
    {
        $text = $probe.StandardOutput.ReadToEnd()
        $probe.WaitForExit()
        Assert-Validation ($probe.ExitCode -eq 0) "공개 RC10에서 보존 근거를 찾지 못했습니다. $Relative"
        return $text.Replace("`r`n", "`n").Replace("`r", "`n"), $reference
    }
    finally
    {
        $probe.Dispose()
    }
}

function Resolve-AuditEvidence([string] $Evidence)
{
    $relative, $symbol = $Evidence -csplit '::', 2
    $path = [IO.Path]::GetFullPath((Join-Path $code $relative))
    $repositoryPath = [IO.Path]::GetRelativePath($root, $path).Replace('\', '/')
    Assert-Validation ($repositoryPath -cmatch '^(Code|01_개발문서)/') "저장소 범위 밖의 근거입니다. $Evidence"
    if (!$auditEvidence.ContainsKey($repositoryPath))
    {
        $gitRef = ''
        if ([IO.File]::Exists($path))
        {
            $text = Get-AuditText $path
        }
        else
        {
            $text, $gitRef = Read-AuditHistoricalText $repositoryPath
        }
        $auditEvidence[$repositoryPath] = [ordered]@{text = $text; reference = Get-AuditReference $path $text $gitRef}
    }
    if ($symbol)
    {
        Assert-Validation ([IO.Path]::GetExtension($path) -ceq '.py') "지원하지 않는 역사 시험 심볼 형식입니다. $Evidence"
        Assert-AuditTestSymbol $auditEvidence[$repositoryPath].text $symbol $Evidence
    }
}

function Assert-AuditTestSymbol([string] $Text, [string] $Symbol, [string] $Evidence)
{
    $names = $Symbol.Split('.')
    Assert-Validation ($names.Count -in 1..2 -and !($names | Where-Object { $_ -cnotmatch '^[A-Za-z_][A-Za-z0-9_]*$' })) `
        "지원하지 않는 역사 시험 심볼 형식입니다. $Evidence"
    $text = [regex]::Replace($Text, '(?s)"""(?:[^\\]|\\.)*?"""|''{3}(?:[^\\]|\\.)*?''{3}', '')
    $top = [regex]::Matches($text, '(?m)^(?:async )?(?:class|def)\s+(?<name>[A-Za-z_][A-Za-z0-9_]*)\b')
    $index = -1
    for ($number = 0; $number -lt $top.Count; ++$number)
    {
        if ($top[$number].Groups['name'].Value -ceq $names[0])
        {
            $index = $number
            break
        }
    }
    Assert-Validation ($index -ge 0) "시험 심볼이 없습니다. $Evidence"
    if ($names.Count -eq 2)
    {
        $start = $top[$index].Index
        $end = if ($index + 1 -lt $top.Count) { $top[$index + 1].Index } else { $text.Length }
        $parent = $text.Substring($start, $end - $start)
        Assert-Validation ($parent.StartsWith('class ') -and [regex]::IsMatch($parent,
            '(?m)^    (?:async )?def\s+' + [regex]::Escape($names[1]) + '\b')) "시험 심볼이 없습니다. $Evidence"
    }
}

function Read-NativeAuditCapabilities([string] $Executable)
{
    $folder = Join-Path ([IO.Path]::GetTempPath()) ('tracewave-implementation-audit-' + [guid]::NewGuid().ToString('N'))
    $process = Start-AuditProcess $Executable @('serve-workspace', $folder) -InputFrame
    try
    {
        $request = @{jsonrpc = '2.0'; id = 'implementation-audit'; method = 'capabilities.get';
            params = @{contract_version = 'rfad.api/2.0'; context = @{}; input = @{}}}
        $process.StandardInput.WriteLine((ConvertTo-Json -InputObject $request -Depth 8 -Compress))
        $process.StandardInput.Close()
        $read = $process.StandardOutput.ReadLineAsync()
        Assert-Validation ($read.Wait(15000) -and $read.Result) '현재 Rust 코어의 공개 기능 조회가 완료되지 않았습니다.'
        $response = ConvertFrom-Json -InputObject $read.Result -AsHashtable
        Assert-Validation ($response.id -ceq 'implementation-audit' -and $response.result.methods) '코어 공개 기능의 응답이 다릅니다.'
        return $response.result
    }
    finally
    {
        if (!$process.WaitForExit(2000))
        {
            $process.Kill()
            $process.WaitForExit()
        }
        $process.Dispose()
        if (Test-Path -LiteralPath $folder -PathType Container)
        {
            $resolved = (Resolve-Path -LiteralPath $folder).Path
            $tempRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\', '/')
            Assert-Validation ((Split-Path -Parent $resolved) -eq $tempRoot -and
                (Split-Path -Leaf $resolved) -cmatch '^tracewave-implementation-audit-[a-f0-9]{32}$') '감사의 임시 작업 영역 경로가 다릅니다.'
            Remove-Item -LiteralPath $resolved -Recurse -Force
        }
    }
}

function Write-AuditMarkdown([string] $Output, $Audit, [switch] $Check)
{
    $path = [IO.Path]::GetFullPath($Output)
    $folder = Split-Path -Parent $path
    $lines = [Collections.Generic.List[string]]::new()
    $lines.AddRange([string[]]@('# 기능별 구현 대조', '',
        "기능별 상태와 남은 범위는 $($Audit.review_date_kst) 검토 개정 $($Audit.reviewed_commit.Substring(0, 7))의 기록이다.", '',
        '승인 요구의 근거와 현재 Rust 코어의 공개 기능 조회를 대조했다. 요구 수용에는 해당 개정의 실행 증거가 필요하다.', '',
        '## 승인 공개 API', '', '| 승인 ID | 메서드 | 현재 코어 응답 |', '| --- | --- | --- |'))
    foreach ($api in $Audit.public_api)
    {
        $status = if ($api.advertised) { '등록됨' } else { '미등록' }
        $lines.Add("| $($api.id) | ``$($api.method)`` | $status |")
    }
    foreach ($row in $Audit.functions)
    {
        $steps = if ($row.next_steps.Count) { $row.next_steps -join '/' } else { 'R1 이후' }
        $lines.AddRange([string[]]@('', "## $($row.id)", '', "상태 $($row.implementation_status) · 담당 단계 $steps", '',
            $row.implemented, '', '남은 범위', ''))
        foreach ($gap in $row.gaps)
        {
            $lines.Add("- $gap")
        }
        foreach ($category in @('code', 'tests', 'evidence'))
        {
            $label = @{code = '코드'; tests = '시험'; evidence = '기존 실행과 설명 근거'}[$category]
            $lines.AddRange([string[]]@('', $label, ''))
            foreach ($evidence in $row[$category])
            {
                $source = [IO.Path]::GetFullPath((Join-Path $code (($evidence -csplit '::', 2)[0])))
                $relative = [IO.Path]::GetRelativePath($root, $source).Replace('\', '/')
                $ref = $auditEvidence[$relative].reference.git_ref
                if ($ref)
                {
                    $lines.Add("- ``$evidence`` · 공개 $ref 보존 근거")
                }
                else
                {
                    $link = [IO.Path]::GetRelativePath($folder, $source).Replace('\', '/')
                    $lines.Add("- [$evidence](<$link>)")
                }
            }
            if (!$row[$category].Count)
            {
                $lines.Add('- 해당 분야의 근거 없음.')
            }
        }
        $lines.AddRange([string[]]@('', '계약 확인', ''))
        foreach ($note in $row.contract_notes)
        {
            $lines.Add("- $note")
        }
    }
    $text = ($lines -join "`n") + "`n"
    if ($Check)
    {
        Assert-Validation ((Get-AuditText $path) -ceq $text) '기능별 대조 Markdown이 현재 입력과 코어 기능 응답으로 재현되지 않습니다.'
    }
    else
    {
        [void][IO.Directory]::CreateDirectory($folder)
        [IO.File]::WriteAllText($path, $text, $auditEncoding)
    }
}
