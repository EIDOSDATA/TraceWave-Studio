<#
.SYNOPSIS
    @brief 현재 개발 문서와 보존 참고 자료의 작업 트리 목록을 생성한다.
.PARAMETER Date
    @param Date 목록 기준의 한국 날짜를 yyyy-MM-dd로 지정한다.
.PARAMETER OutputDirectory
    @param OutputDirectory 생성할 기계 목록과 요약의 폴더를 지정한다.
#>
[CmdletBinding()]
param([string] $Date, [string] $OutputDirectory)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'documentation/validation.ps1')
$code = Split-Path -Parent $PSScriptRoot
$root = Split-Path -Parent $code
$docs = Join-Path $root '01_개발문서'
if (!$Date)
{
    $Date = [DateTimeOffset]::UtcNow.ToOffset([TimeSpan]::FromHours(9)).ToString('yyyy-MM-dd')
}
$dateValue = [datetime]::ParseExact($Date, 'yyyy-MM-dd', [Globalization.CultureInfo]::InvariantCulture)
if (!$OutputDirectory)
{
    $OutputDirectory = Join-Path $docs '10_문서목록'
}

function Get-DocumentCategory([string] $Relative)
{
    $parts = $Relative.Split('/')
    $name = $parts[-1]
    $suffix = [IO.Path]::GetExtension($name).ToLowerInvariant()
    if ($Relative.StartsWith('01_개발문서/12_보관이력/01_승인기준선/', [StringComparison]::Ordinal))
    {
        if ($name -ceq 'README.md')
        {
            return 'document_navigation', '승인 원문과 현행 편집본의 보관/탐색 안내; 승인 원문 아님'
        }
        return 'approved_baseline_archive', '승인 당시 원문/manifest 보존; 현행 편집본과 구분'
    }
    if ($parts[0] -ceq '00_참고자료')
    {
        if ($suffix -ceq '.pdf')
        {
            return 'reference_original_pdf', '파일 목록/해시; 전 페이지 내용 재검증 아님'
        }
        if ($suffix -ceq '.md' -or $name.StartsWith('readme', [StringComparison]::OrdinalIgnoreCase))
        {
            return 'reference_guide', '안내/분류/사용 조건 내용 검토'
        }
        if ($Relative.Contains('search_text') -or $suffix -ceq '.txt')
        {
            return 'reference_extracted_text', '전체 파일 텍스트 읽기/구조 목록; 개별 수식 재검증 아님'
        }
        if ($suffix -cin @('.csv', '.json', '.jsonl', '.xlsx'))
        {
            return 'reference_index_or_data', '파일 목록/근거 연결; 상세 검사 범위는 analysis_review'
        }
        if ($suffix -cin @('.py', '.ps1', '.sh', '.js'))
        {
            return 'reference_support_tool', '자료 묶음의 지원 도구; 파일 목록/해시'
        }
        return 'reference_original_or_asset', '파일 목록/해시; 원문 내용 재검증 아님'
    }
    if ($Relative.StartsWith('Code/runtime_profiles/', [StringComparison]::Ordinal))
    {
        if ($name.StartsWith('python-', [StringComparison]::Ordinal) -or $name -cin @('native-windows-x64.json',
            'windows-internal-bundle-x64.json', 'openems-wsl-build.json', 'vtk-headless.json', 'wsl-development.json'))
        {
            return 'runtime_definition', '빌드, 설치 또는 실행에 사용하는 고정 환경과 의존성'
        }
        return 'historical_verification', '당시 실행 기록 보존; 새 실행/합격 아님'
    }
    if ($parts[0] -ceq '01_개발문서')
    {
        $folder = $parts[1]
        if ($Relative.StartsWith('01_개발문서/07_검증/01_구현감사/', [StringComparison]::Ordinal))
        {
            return 'current_traceability', '기계 생성/구조 대조; AC 합격 아님'
        }
        if ($folder -ceq '07_검증' -and $parts.Length -eq 4 -and $parts[2] -ceq '02_실행화면' -and $suffix -cin @('.jpg', '.png'))
        {
            return 'native_screen_evidence', 'Windows 프로그램을 실행해 캡처한 당시 화면'
        }
        $ordinal = 0
        if ($folder -ceq '07_검증' -and $parts.Length -eq 3 -and [int]::TryParse(($name -split '_', 2)[0], [ref]$ordinal) -and $ordinal -ge 7)
        {
            return 'verification_record', '해당 개정의 실행 근거와 판정 조건'
        }
        if ($folder -ceq '10_문서목록')
        {
            return 'document_catalog', '분류/경로 대응'
        }
        if ($folder -ceq '04_화면설계' -and $suffix -cin @('.png', '.svg', '.drawio'))
        {
            return 'screen_design_asset', '화면 근거 또는 설계 그림; 실제 GUI 시험과 별도'
        }
        if ($folder -ceq '12_보관이력')
        {
            if ($name -ceq 'README.md')
            {
                return 'document_navigation', '최초 제안과 현재 계약의 연결 안내'
            }
            return 'historical_proposal', '제안 본문/현재 계약의 권위 관계 검토'
        }
        if ($folder -ceq '11_검토기록' -and $suffix -ceq '.json')
        {
            return 'documentation_validation_record', '문서 링크/그림 구조 검수; 제품 수용 아님'
        }
        if ($suffix -ceq '.md')
        {
            if ($parts.Length -eq 2 -or $name -ceq 'README.md')
            {
                return 'document_navigation', '해당 분야의 진입점과 담당 계약 연결'
            }
            return "current_$folder", '본문과 담당 기능 및 이력의 관계 검토'
        }
        return 'documentation_asset', '문서/시안 자산 보존'
    }
    return 'repository_guide', '개발 문서 진입/현재 상태 검토'
}

$git = (Get-Command git -CommandType Application | Select-Object -First 1).Source
$options = [Diagnostics.ProcessStartInfo]::new($git)
$options.WorkingDirectory = $root
$options.ArgumentList.Add('ls-files')
$options.ArgumentList.Add('-z')
$options.ArgumentList.Add('--')
$options.ArgumentList.Add('00_참고자료')
$options.ArgumentList.Add('Code/runtime_profiles')
$options.UseShellExecute = $false
$options.RedirectStandardOutput = $true
$options.StandardOutputEncoding = [Text.UTF8Encoding]::new($false, $true)
$process = [Diagnostics.Process]::Start($options)
try
{
    $tracked = $process.StandardOutput.ReadToEnd().Split([char]0, [StringSplitOptions]::RemoveEmptyEntries)
    $process.WaitForExit()
    Assert-Validation ($process.ExitCode -eq 0) 'Git 추적 참고 자료와 런타임 기록을 읽을 수 없습니다.'
}
finally
{
    $process.Dispose()
}

$paths = [Collections.Generic.SortedSet[string]]::new([StringComparer]::Ordinal)
foreach ($path in $tracked)
{
    if ([IO.File]::Exists((Join-Path $root $path)))
    {
        [void]$paths.Add($path)
    }
}
foreach ($file in Get-ChildItem -LiteralPath $docs -File -Recurse)
{
    if ($file.Name -cnotin @('02_문서목록.json', '03_문서집계.md'))
    {
        [void]$paths.Add([IO.Path]::GetRelativePath($root, $file.FullName).Replace('\', '/'))
    }
}
[void]$paths.Add('README.md')
[void]$paths.Add('Code/README.md')
foreach ($folder in Get-ChildItem -LiteralPath (Join-Path $code 'ui') -Directory)
{
    if ([IO.File]::Exists((Join-Path $folder.FullName 'README.md')))
    {
        [void]$paths.Add("Code/ui/$($folder.Name)/README.md")
    }
}

$counts = [Collections.Generic.SortedDictionary[string,int]]::new([StringComparer]::Ordinal)
$byHash = [ordered]@{}
$encoding = [Text.UTF8Encoding]::new($false, $true)
$lineBreak = '\r\n|[\r\n\v\f\x1c-\x1e\x85\u2028\u2029]'
$records = @(foreach ($relative in $paths)
{
    $path = Join-Path $root $relative
    $file = Get-Item -LiteralPath $path
    $role, $scope = Get-DocumentCategory $relative
    $hash = Get-ValidationSha256 $path
    $row = [ordered]@{path = $relative; category = $role; review_scope = $scope;
        bytes = $file.Length; working_tree_sha256 = $hash}
    if ($file.Extension -in @('.md', '.txt'))
    {
        try
        {
            $body = $encoding.GetString([IO.File]::ReadAllBytes($path)).TrimStart([char]0xfeff)
            $lineCount = 0
            if ($body)
            {
                $lineCount = [regex]::Split($body, $lineBreak).Length
                if ($body -match "(?:$lineBreak)\z")
                {
                    --$lineCount
                }
            }
            $row.text_lines = $lineCount
            $row.text_status = 'utf8_read'
        }
        catch [Text.DecoderFallbackException]
        {
            $row.text_status = 'encoding_requires_source_specific_reader'
        }
    }
    if (!$counts.ContainsKey($role))
    {
        $counts[$role] = 0
    }
    ++$counts[$role]
    if (!$byHash.Contains($hash))
    {
        $byHash[$hash] = [Collections.Generic.List[string]]::new()
    }
    $byHash[$hash].Add($relative)
    $row
})
$duplicates = @(foreach ($group in $byHash.Values)
{
    if ($group.Count -gt 1)
    {
        ,$group.ToArray()
    }
})
$inventory = [ordered]@{
    schema = 'rfad.documentation-inventory/0.1'
    date_kst = $dateValue.ToString('yyyy-MM-dd')
    scope = 'current_development_docs_and_preserved_reference_files'
    exclusions = @('Git/build/venv/.local', '제품 코드와 테스트 fixture', '이 파일과 생성 요약(자기 해시 순환 제외)')
    not_claimed = @('PDF 전 페이지/수식 재검증', '새 GUI/FDTD/실측 시험', 'R1 수용 완료')
    counts_by_category = $counts
    records = $records
    identical_byte_groups = $duplicates
}

$labels = @{
    approved_baseline_archive = '승인 기준선 원문과 기록'; current_traceability = '요구와 구현의 추적 자료'
    document_catalog = '문서 목록과 이전 경로'; document_navigation = '개발 문서 안내'
    documentation_asset = '개발 문서의 부속 자료'; documentation_validation_record = '문서 검사 기록'
    historical_proposal = '최초 제안'; historical_verification = '과거 환경 및 실행 기록'
    native_screen_evidence = 'Windows 앱 실행 캡처'; reference_extracted_text = '참고자료에서 추출한 텍스트'
    reference_guide = '참고자료 사용 안내'; reference_index_or_data = '참고자료 색인과 자료표'
    reference_original_or_asset = '원본 웹페이지, 이미지 및 기타 첨부'; reference_original_pdf = '참고자료 PDF'
    reference_support_tool = '참고자료에 포함된 도구'; repository_guide = '저장소 및 빌드 안내'
    runtime_definition = '빌드 및 실행 환경 정의'; screen_design_asset = '화면 설계 그림'
    verification_record = '개정별 검증 보고서와 실행 자료'
}
$format = [Globalization.CultureInfo]::InvariantCulture
$lines = @(
    '# 문서와 참고 자료 전수 파일 집계', '',
    "$($inventory.date_kst) KST 기준이다. [파일 목록](02_문서목록.json)에서 경로, 용도, 파일 크기, 작업 트리의 SHA-256과 확인 범위를 찾을 수 있다.", '',
    '| 용도 | 파일 수 |', '| --- | ---: |'
)
$lines += @(foreach ($item in $counts.GetEnumerator())
{
    $label = if ($labels.ContainsKey($item.Key)) { $labels[$item.Key] } else { $item.Key -creplace '^current_', '' }
    "| $label | $($item.Value.ToString('N0', $format)) |"
})
$lines += @('', "총 $($records.Count.ToString('N0', $format))개 파일이다. 바이트가 같은 파일은 $($duplicates.Count.ToString('N0', $format))개 그룹이며 원문, 추출본, 실행 기록 등 각 출처를 보존한다.", '',
    '자기 참조를 피하기 위해 이 집계와 기계 목록 두 파일은 수량에서 제외한다. 원문 PDF, 표와 프로그램 예제를 읽고 대조한 결과는 [참고자료 분류](05_참고자료분류.md)에서, 원본 식별값의 알려진 차이는 [출처 검토 기록](../11_검토기록/05_해석과_참고자료_검토.md)에서 확인한다.')
Write-ValidationReport (Join-Path $OutputDirectory '02_문서목록.json') $inventory
[IO.File]::WriteAllText([IO.Path]::GetFullPath((Join-Path $OutputDirectory '03_문서집계.md')), ($lines -join "`n") + "`n", $encoding)
ConvertTo-Json -InputObject ([ordered]@{files = $records.Count; categories = $counts; identical_groups = $duplicates.Count}) -Compress
