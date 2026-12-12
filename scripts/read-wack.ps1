param([Parameter(Mandatory)][string]$ReportPath)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$xml = New-Object System.Xml.XmlDocument
$xml.XmlResolver = $null
$xml.Load([IO.Path]::GetFullPath($ReportPath))
$report = $xml.SelectSingleNode('/REPORT')
$tests = $xml.SelectNodes('/REPORT/REQUIREMENTS/REQUIREMENT/TEST')
if (!$report -or !$report.GetAttribute('OVERALL_RESULT') -or !$tests.Count) {
    throw 'Empty or unrecognized WACK report.'
}
$optional = @()
$required = @()
foreach ($test in $tests) {
    $result = $test.SelectSingleNode('RESULT')
    if (!$result -or !$result.InnerText.Trim()) { throw 'Missing WACK test result.' }
    if ($result.InnerText.Trim() -eq 'PASS') { continue }
    $finding = [pscustomobject]@{
        name = $test.GetAttribute('NAME')
        result = $result.InnerText.Trim()
        messages = @($test.SelectNodes('MESSAGES/MESSAGE') | ForEach-Object { $_.GetAttribute('TEXT') })
    }
    if ($test.GetAttribute('OPTIONAL') -eq 'TRUE') { $optional += $finding }
    else { $required += $finding }
}
[pscustomobject]@{
    overall = $report.GetAttribute('OVERALL_RESULT')
    tests = $tests.Count
    requiredFailures = $required
    optionalFailures = $optional
}
