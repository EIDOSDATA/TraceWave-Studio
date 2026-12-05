<#
.SYNOPSIS
    @brief 승인 시안 84개와 보존한 렌더 근거를 원본 파일에서 확인한다.
.PARAMETER RenderReport
    @param RenderReport 새 브라우저 렌더 결과를 추가로 대조할 JSON이다.
.PARAMETER RenderedFolder
    @param RenderedFolder 원본과 별도로 렌더한 PNG 사본이 있는 폴더다.
.PARAMETER GalleryReport
    @param GalleryReport 새 둘러보기 동작 결과를 추가로 대조할 JSON이다.
.PARAMETER Report
    @param Report 원본과 별도로 결과를 쓸 JSON 경로다.
#>
[CmdletBinding()]
param([string] $RenderReport, [string] $RenderedFolder, [string] $GalleryReport, [string] $Report)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'documentation/validation.ps1')
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$screens = Join-Path $root '01_개발문서/04_화면설계'
$assetRoot = Join-Path $screens '03_구현시안'
$approvedPath = Join-Path $screens '17_구현시안_검증.json'
$manifest = Read-ValidationJson (Join-Path $screens '13_전체화면목록.json')
$approved = Read-ValidationJson $approvedPath
Assert-Validation (!$RenderedFolder -or $RenderReport) '독립 PNG 사본의 렌더 결과 JSON이 필요합니다.'
if ($Report)
{
    $relative = [IO.Path]::GetRelativePath($screens, [IO.Path]::GetFullPath($Report))
    Assert-Validation ($relative.StartsWith('..' + [IO.Path]::DirectorySeparatorChar)) '검증 결과는 승인 시안 폴더 밖에 쓰십시오.'
}
Assert-Validation ($manifest.screen_count -eq 84 -and $manifest.records.Count -eq 84 -and $approved.records.Count -eq 84 -and
    $approved.screens -eq 84 -and $approved.asset_files -eq 252 -and $approved.text_width_or_viewport_failures -eq 0) '승인 시안 84개가 필요합니다.'
$approvedIds = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
$screenIds = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
$knownFiles = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
$represented = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
$renderIndex = @{}
$identicalRenders = 0
if ($RenderReport)
{
    foreach ($row in (Read-ValidationJson $RenderReport).records)
    {
        Assert-Validation (!$renderIndex.ContainsKey($row.name)) "중복 렌더 결과입니다. $($row.name)"
        $renderIndex[$row.name] = $row
    }
    Assert-Validation ($renderIndex.Count -eq 84) '현재 브라우저 렌더 결과 84개가 필요합니다.'
}

$results = @(for ($index = 0; $index -lt $manifest.records.Count; ++$index)
{
    $row = $manifest.records[$index]
    $baseline = $approved.records[$index]
    $stem = $row.stem
    Assert-Validation ($stem -cmatch '^\d{2}_[가-힣0-9_]+$' -and [int]$stem.Substring(0, 2) -eq $index + 1) "화면 이름 또는 순서가 다릅니다. $stem"
    Assert-Validation ($row.id -and $screenIds.Add($row.id) -and $approvedIds.Add($baseline.id) -and
        $row.id -ceq $baseline.id -and $stem -ceq $baseline.stem -and $row.notes) "승인 화면 ID 또는 설명을 대조할 수 없습니다. $stem"
    foreach ($id in $row.approved_ui)
    {
        [void]$represented.Add($id)
    }
    Assert-Validation ($row.assets.Count -eq 3 -and $baseline.sha256.Count -eq 3) "승인 화면의 세 가지 원본이 필요합니다. $stem"
    $paths = @{}
    $hashes = [ordered]@{}
    foreach ($kind in @('png', 'svg', 'drawio'))
    {
        Assert-Validation ($row.assets.Contains($kind) -and $baseline.sha256.Contains($kind)) "원본 확장자가 없습니다. $stem"
        $expected = "$stem.$kind"
        $path = [IO.Path]::GetFullPath((Join-Path $screens $row.assets[$kind]))
        Assert-Validation ([IO.Path]::GetRelativePath($assetRoot, $path) -ceq $expected -and $knownFiles.Add($expected) -and
            [IO.File]::Exists($path)) "원본 경로나 이름이 다릅니다. $stem"
        Assert-Validation (([IO.File]::GetAttributes($path) -band [IO.FileAttributes]::ReparsePoint) -eq 0) "원본 파일이 연결점입니다. $path"
        $paths[$kind] = $path
        $hashes[$kind] = Get-ValidationSha256 $path
        Assert-Validation ($hashes[$kind] -ceq $baseline.sha256[$kind]) "승인 원본의 SHA-256이 다릅니다. $expected"
    }

    $svg = Read-ValidationXmlFile $paths.svg
    $ns = [Xml.XmlNamespaceManager]::new($svg.NameTable)
    $ns.AddNamespace('svg', 'http://www.w3.org/2000/svg')
    Assert-Validation (!$svg.SelectSingleNode('//svg:image | //svg:foreignObject', $ns)) "이미지 또는 HTML에 의존하는 SVG입니다. $stem"
    $texts = @($svg.SelectNodes('/svg:svg/svg:text', $ns) | ForEach-Object { $_.InnerText })
    $drawio = Read-ValidationXmlFile $paths.drawio
    $diagram = $drawio.SelectSingleNode('/mxfile/diagram')
    Assert-Validation ($null -ne $diagram -and $diagram.GetAttribute('id') -ceq $row.id) "DrawIO 화면 ID가 다릅니다. $stem"
    $cells = $diagram.SelectNodes('.//mxCell')
    $cellIds = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    $cellTexts = [Collections.Generic.List[string]]::new()
    $stencils = 0
    foreach ($cell in $cells)
    {
        Assert-Validation ($cellIds.Add($cell.GetAttribute('id'))) "DrawIO 셀 ID가 중복됩니다. $stem"
        if ($cell.HasAttribute('value'))
        {
            $cellTexts.Add($cell.GetAttribute('value'))
        }
        $shape = [regex]::Match($cell.GetAttribute('style'), 'shape=stencil\(([^)]*)\)')
        if ($shape.Success)
        {
            $raw = [IO.MemoryStream]::new([Convert]::FromBase64String($shape.Groups[1].Value), $false)
            try
            {
                $content = [IO.Compression.DeflateStream]::new($raw, [IO.Compression.CompressionMode]::Decompress)
                try
                {
                    $stencil = Read-ValidationXml $content
                    Assert-Validation ($null -ne $stencil.SelectSingleNode('/shape/foreground/path')) "편집 가능한 원래 벡터가 없습니다. $stem"
                }
                finally
                {
                    $content.Dispose()
                }
            }
            finally
            {
                $raw.Dispose()
            }
            ++$stencils
        }
    }
    Assert-Validation (Test-ValidationSequence $texts $cellTexts) "SVG와 DrawIO 문자열이 다릅니다. $stem"
    $size = @(Read-PngSize $paths.png)
    Assert-Validation ((Test-ValidationSequence $size @($row.width, $row.height)) -and (Test-ValidationSequence $size $baseline.size) -and
        (Test-ValidationSequence $size @([int]$svg.DocumentElement.GetAttribute('width'), [int]$svg.DocumentElement.GetAttribute('height')))) `
        "시안 이미지 치수가 다릅니다. $stem"
    Assert-Validation ($texts.Count -eq $baseline.text_count -and $cells.Count -eq $baseline.drawio_cells -and
        $stencils -eq $baseline.editable_polygon_stencils) "원본 텍스트·벡터 구조가 다릅니다. $stem"
    if ($RenderReport)
    {
        $rendered = $renderIndex["$stem.svg"]
        $renderHash = $hashes.png
        if ($RenderedFolder)
        {
            $renderedPng = Join-Path $RenderedFolder "$stem.png"
            $renderHash = Get-ValidationSha256 $renderedPng
            Assert-Validation (Test-ValidationSequence $size (Read-PngSize $renderedPng)) "독립 렌더 PNG의 치수가 다릅니다. $stem"
        }
        Assert-Validation ($rendered -and $rendered.svgSha256 -ceq $hashes.svg -and $rendered.pngSha256 -ceq $renderHash -and
            $rendered.textCount -eq $texts.Count -and !$rendered.failures.Count -and
            (Test-ValidationSequence $size @($rendered.width, $rendered.height))) "브라우저 렌더 결과나 현재 원본이 다릅니다. $stem"
        if ($renderHash -ceq $hashes.png)
        {
            ++$identicalRenders
        }
    }
    [ordered]@{id = $row.id; stem = $stem; size = $size; text_count = $texts.Count;
        drawio_cells = $cells.Count; editable_polygon_stencils = $stencils; sha256 = $hashes}
})
Assert-Validation ($represented.SetEquals([string[]]@(1..24 | ForEach-Object { 'UI-{0:00}' -f $_ }))) '승인 UI 대응이 다릅니다.'
Assert-Validation ($knownFiles.SetEquals([string[]]@(Get-ChildItem -LiteralPath $assetRoot -File -Force | Select-Object -ExpandProperty Name))) `
    '시안 자료 폴더에 누락되거나 등록되지 않은 파일이 있습니다.'

$gallery = if ($GalleryReport) { Read-ValidationJson $GalleryReport } else { $approved.gallery }
if ($gallery)
{
    Assert-Validation ($gallery.gallery_sha256 -ceq (Get-ValidationSha256 (Join-Path $screens '16_전체화면_둘러보기.html')) -and
        $gallery.gallery_screens -eq 84 -and $gallery.local_images_loaded -eq 84 -and
        !$gallery.page_errors.Count -and !$gallery.missing_resources.Count) '둘러보기의 원본 또는 로컬 자원이 다릅니다.'
    foreach ($field in @('search', 'workspace_filter', 'modal_open', 'next_previous', 'keyboard_navigation', 'original_size', 'escape_close'))
    {
        Assert-Validation ($gallery[$field] -eq $true) "둘러보기 검수 기록을 확인할 수 없습니다. $field"
    }
}
$result = [ordered]@{
    schema = $approved.schema
    approved_record_date_kst = $approved.date_kst
    screens = $results.Count
    approved_ui_coverage = $represented.Count
    asset_files = $knownFiles.Count
    text_width_or_viewport_failures = $approved.text_width_or_viewport_failures
    renderer = $approved.renderer
    scope = $approved.scope
    render_evidence = if ($RenderedFolder) { 'fresh_copies_hashes_checked' } elseif ($RenderReport) { 'current_report_checked' } else { 'approved_record_hashes_checked' }
    rendered_pngs_matching_approved = if ($RenderReport) { $identicalRenders } else { $null }
    gallery_evidence = if ($GalleryReport) { 'current_report_checked' } elseif ($gallery) { 'approved_record_hashes_checked' } else { 'no_record' }
    native_wx_gui_test = 'not_run'
    native_drawio_roundtrip = 'not_run'
    records = $results
}
Write-ValidationReport $Report $result
$result.Remove('records')
ConvertTo-Json -InputObject $result -Depth 10 -Compress
