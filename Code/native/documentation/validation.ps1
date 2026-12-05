<#
.SYNOPSIS
    @brief 문서와 시안 두 검증 명령의 파일·XML·PNG 검사에 사용한다.
#>

function Read-ValidationJson([string] $Path)
{
    return ConvertFrom-Json -InputObject ([IO.File]::ReadAllText($Path)) -AsHashtable
}

function Read-ValidationXml([IO.Stream] $Stream)
{
    $settings = [Xml.XmlReaderSettings]::new()
    $settings.DtdProcessing = [Xml.DtdProcessing]::Prohibit
    $settings.XmlResolver = $null
    $settings.MaxCharactersInDocument = 16777216
    $reader = [Xml.XmlReader]::Create($Stream, $settings)
    try
    {
        $document = [Xml.XmlDocument]::new()
        $document.XmlResolver = $null
        $document.Load($reader)
        return ,$document
    }
    finally
    {
        $reader.Dispose()
    }
}

function Read-ValidationXmlFile([string] $Path)
{
    $stream = [IO.File]::OpenRead($Path)
    try
    {
        return ,(Read-ValidationXml $stream)
    }
    finally
    {
        $stream.Dispose()
    }
}

function Get-ValidationSha256([string] $Path)
{
    return (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash.ToLowerInvariant()
}

function Read-PngSize([string] $Path)
{
    $stream = [IO.File]::OpenRead($Path)
    try
    {
        $header = [byte[]]::new(24)
        $offset = 0
        while ($offset -lt $header.Length)
        {
            $read = $stream.Read($header, $offset, $header.Length - $offset)
            if (!$read)
            {
                throw "PNG 머리말이 잘렸습니다. $Path"
            }
            $offset += $read
        }
        if ([BitConverter]::ToString($header, 0, 8) -cne '89-50-4E-47-0D-0A-1A-0A' -or
            [Text.Encoding]::ASCII.GetString($header, 12, 4) -cne 'IHDR')
        {
            throw "PNG 머리말을 읽을 수 없습니다. $Path"
        }
        $width = ([int]$header[16] -shl 24) -bor ([int]$header[17] -shl 16) -bor ([int]$header[18] -shl 8) -bor $header[19]
        $height = ([int]$header[20] -shl 24) -bor ([int]$header[21] -shl 16) -bor ([int]$header[22] -shl 8) -bor $header[23]
        return @($width, $height)
    }
    finally
    {
        $stream.Dispose()
    }
}

function Assert-Validation([bool] $Condition, [string] $Message)
{
    if (!$Condition)
    {
        throw $Message
    }
}

function Test-ValidationSequence($Actual, $Expected)
{
    return [string]::Equals((ConvertTo-Json -InputObject @($Actual) -Compress -Depth 10),
        (ConvertTo-Json -InputObject @($Expected) -Compress -Depth 10), [StringComparison]::Ordinal)
}

function Write-ValidationReport([string] $Path, $Result)
{
    if ($Path)
    {
        $destination = [IO.Path]::GetFullPath($Path)
        [void][IO.Directory]::CreateDirectory((Split-Path -Parent $destination))
        [IO.File]::WriteAllText($destination, ((ConvertTo-Json -InputObject $Result -Depth 30) + "`n"),
            [Text.UTF8Encoding]::new($false))
    }
}
