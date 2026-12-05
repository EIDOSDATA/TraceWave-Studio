<#
.SYNOPSIS
    @brief 현행 Markdown 링크, 번호 체계, 승인 문서와 전환 그림을 검증한다.
.PARAMETER ScreenOnly
    @param ScreenOnly 화면 설계 문서와 전환 그림만 확인한다.
.PARAMETER Report
    @param Report 전체 진단을 쓸 JSON 경로다.
#>
[CmdletBinding()]
param([switch] $ScreenOnly, [string] $Report)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'documentation/validation.ps1')
$code = Split-Path -Parent $PSScriptRoot
$root = Split-Path -Parent $code
$docs = Join-Path $root '01_개발문서'
$baseline = Join-Path $docs '12_보관이력/01_승인기준선/01_삼점사'
$screens = Join-Path $docs '04_화면설계'
$encoding = [Text.UTF8Encoding]::new($false, $true)
$base = if ($ScreenOnly) { $screens } else { $docs }
Assert-Validation (Test-Path -LiteralPath (Join-Path $base 'README.md') -PathType Leaf) '문서 진입점이 없습니다.'
Assert-Validation (Test-Path -LiteralPath (Join-Path $screens 'README.md') -PathType Leaf) '화면 문서가 없습니다.'

$drawings = @(Get-ChildItem -LiteralPath (Join-Path $screens '02_전환도원본') -File -Filter '*.drawio' | Sort-Object Name)
$names = @('01_스튜디오_전체전환', '02_편집초안과_저장흐름', '03_객체이름과_식별자', '04_시작과_복구',
    '05_설계와_이차원편집', '06_해석준비', '07_결과조회', '08_결과비교', '09_출력과_검수', '10_설정과_이름변경',
    '11_기판교환과_원문수입', '12_측정기록과_정렬비교')
$alternate = @{
    '11_기판교환과_원문수입' = @('17_기판교환과_원문수입', 1420, 800)
    '12_측정기록과_정렬비교' = @('18_측정기록과_정렬비교', 1600, 1000)
}
Assert-Validation (Test-ValidationSequence $drawings.BaseName $names) '화면 그림의 누락 또는 미등록 그림이 있습니다.'

$documents = @(Get-ChildItem -LiteralPath $base -Recurse -File -Filter '*.md' | Where-Object {
    $relative = [IO.Path]::GetRelativePath($baseline, $_.FullName)
    $relative.StartsWith('..') -or $_.Name -ceq 'README.md'
} | Sort-Object FullName | Select-Object -ExpandProperty FullName)
if (!$ScreenOnly)
{
    $documents += @((Join-Path $root 'README.md'), (Join-Path $code 'README.md'))
    $documents += @(Get-ChildItem -LiteralPath (Join-Path $code 'ui') -Directory | Sort-Object Name | ForEach-Object {
        $readme = Join-Path $_.FullName 'README.md'
        if ([IO.File]::Exists($readme))
        {
            $readme
        }
    })
}
$missing = [Collections.Generic.List[object]]::new()
$links = 0
foreach ($document in $documents)
{
    $markdown = [regex]::Replace([IO.File]::ReadAllText($document, $encoding), '```.*?```', '', 'Singleline')
    foreach ($match in [regex]::Matches($markdown, '\]\(([^\n]+?)\)'))
    {
        ++$links
        $original = $match.Groups[1].Value
        $target = $original.Trim().Trim('<', '>')
        if ($target -cmatch '^(https?:|mailto:|#)')
        {
            continue
        }
        $target = [uri]::UnescapeDataString(($target -split '#', 2)[0])
        if (!$target)
        {
            continue
        }
        $target = ($target -csplit ' "', 2)[0]
        $location = [IO.Path]::GetFullPath((Join-Path (Split-Path -Parent $document) $target))
        if (!(Test-Path -LiteralPath $location))
        {
            $missing.Add([ordered]@{document = [IO.Path]::GetRelativePath($root, $document).Replace('\', '/'); target = $original})
        }
    }
}

$diagrams = @(foreach ($drawing in $drawings)
{
    $model = Read-ValidationXmlFile $drawing.FullName
    $cells = $model.SelectNodes('//mxCell')
    $ids = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($cell in $cells)
    {
        $id = $cell.GetAttribute('id')
        Assert-Validation ($id -and $ids.Add($id)) "DrawIO 셀 ID 중복 또는 누락. $($drawing.Name)"
    }
    Assert-Validation ($ids.Contains('0') -and $ids.Contains('1')) "DrawIO 기준 셀이 없습니다. $($drawing.Name)"
    $labels = [Collections.Generic.List[string]]::new()
    $edges = 0
    foreach ($cell in $cells)
    {
        if ($cell.GetAttribute('vertex') -eq '1')
        {
            Assert-Validation ($null -ne $cell.SelectSingleNode('mxGeometry')) "DrawIO 정점 기하가 없습니다. $($drawing.Name)"
            foreach ($label in ($cell.GetAttribute('value') -split '\r\n|[\r\n]'))
            {
                if ($label) { $labels.Add($label) }
            }
        }
        if ($cell.GetAttribute('edge') -eq '1')
        {
            ++$edges
            Assert-Validation ($null -ne $cell.SelectSingleNode('mxGeometry/mxPoint[@as="sourcePoint"]') -and
                $null -ne $cell.SelectSingleNode('mxGeometry/mxPoint[@as="targetPoint"]')) "DrawIO 연결 좌표가 없습니다. $($drawing.Name)"
            if ($names[0..2] -ccontains $drawing.BaseName -or $alternate.ContainsKey($drawing.BaseName))
            {
                Assert-Validation ($ids.Contains($cell.GetAttribute('source')) -and $ids.Contains($cell.GetAttribute('target'))) `
                    "DrawIO 연결 대상이 없습니다. $($drawing.Name)"
            }
        }
    }
    $image, $width, $height = if ($alternate.ContainsKey($drawing.BaseName)) { $alternate[$drawing.BaseName] } else { $drawing.BaseName, 1600, 1000 }
    $svgPath = Join-Path $screens "01_그림자료/$image.svg"
    $pngPath = Join-Path $screens "01_그림자료/$image.png"
    $svg = Read-ValidationXmlFile $svgPath
    $ns = [Xml.XmlNamespaceManager]::new($svg.NameTable)
    $ns.AddNamespace('svg', 'http://www.w3.org/2000/svg')
    $texts = @($svg.SelectNodes('/svg:svg/svg:text', $ns) | ForEach-Object { $_.InnerText })
    Assert-Validation (Test-ValidationSequence $labels $texts) "DrawIO와 SVG 텍스트가 다릅니다. $($drawing.Name)"
    Assert-Validation (Test-ValidationSequence (Read-PngSize $pngPath) @($width, $height)) "PNG 치수가 다릅니다. $image"
    [ordered]@{name = $drawing.BaseName; cells = $cells.Count; edges = $edges; drawio_sha256 = Get-ValidationSha256 $drawing.FullName;
        svg_sha256 = Get-ValidationSha256 $svgPath; png_sha256 = Get-ValidationSha256 $pngPath}
})

$folderCount = 0
$fileCount = 0
$baselineCount = 0
if (!$ScreenOnly)
{
    $folders = @((Get-Item -LiteralPath $docs)) + @(Get-ChildItem -LiteralPath $docs -Recurse -Directory)
    $numbered = @(Get-ChildItem -LiteralPath $docs -Recurse -File | Where-Object Name -CNE 'README.md')
    foreach ($folder in $folders)
    {
        Assert-Validation ($folder.Name -cmatch '^\d{2,}_[가-힣0-9_]+$') "개발 문서 폴더 이름 규칙 위반. $($folder.FullName)"
    }
    foreach ($file in $numbered)
    {
        Assert-Validation ($file.Name -cmatch '^\d{2,}_[가-힣A-Za-z0-9_]+\.[a-z]+$') "개발 문서 파일 이름 규칙 위반. $($file.FullName)"
    }
    foreach ($group in ($numbered | Group-Object DirectoryName))
    {
        $actual = @($group.Group.Name | ForEach-Object { [int]($_ -split '_', 2)[0] } | Sort-Object -Unique)
        Assert-Validation (Test-ValidationSequence $actual @(1..$actual.Count)) "폴더별 문서 번호 누락. $($group.Name)"
    }
    $folderCount = $folders.Count
    $fileCount = $numbered.Count
    $maps = Read-ValidationJson (Join-Path $docs '10_문서목록/01_이전경로대응.json')
    $approved = Read-ValidationJson (Join-Path $baseline '01_승인기록/02_승인반영목록.json')
    Assert-Validation ($approved.files.Count -eq 27 -and $approved.document_count -eq 27) '승인 기준선 문서 27개가 필요합니다.'
    foreach ($name in $approved.files.Keys)
    {
        $archived = [IO.Path]::GetFullPath((Join-Path $root $maps.approved_baseline_paths[$name]))
        $relative = [IO.Path]::GetRelativePath($baseline, $archived)
        Assert-Validation (!$relative.StartsWith('..') -and [IO.File]::Exists($archived)) "승인 원본을 찾을 수 없습니다. $name"
        $content = [IO.File]::ReadAllText($archived, $encoding).Replace("`r`n", "`n").Replace("`r", "`n")
        $stream = [IO.MemoryStream]::new($encoding.GetBytes($content), $false)
        try
        {
            $hash = (Get-FileHash -Algorithm SHA256 -InputStream $stream).Hash.ToLowerInvariant()
            Assert-Validation ($hash -ceq $approved.files[$name]) "보관한 승인 문서 해시가 다릅니다. $name"
        }
        finally
        {
            $stream.Dispose()
        }
        ++$baselineCount
    }
}

$result = [ordered]@{
    scope = if ($ScreenOnly) { 'screen' } else { 'current_development_docs' }
    approved_baseline_files_verified = $baselineCount
    folder_names_verified = $folderCount
    numbered_files_verified = $fileCount
    archive_link_scope = 'original_relative_context_preserved_not_current_links'
    documents = $documents.Count
    links_checked = $links
    broken_links = $missing.ToArray()
    diagrams = $diagrams
    native_gui_test = 'not_run'
    native_drawio_roundtrip = 'not_run'
}
Write-ValidationReport $Report $result
$result.Remove('diagrams')
ConvertTo-Json -InputObject $result -Depth 15 -Compress
Write-Output "DrawIO/SVG/PNG 구조 검사 $($diagrams.Count)개"
if ($missing.Count)
{
    throw '현재 개발 문서에 끊어진 링크가 있습니다.'
}
