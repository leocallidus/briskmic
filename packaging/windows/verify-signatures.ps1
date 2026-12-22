param(
    [Parameter(Mandatory = $true)][string]$Path,
    [switch]$RequireValid,
    [string]$ExpectedSubject = "",
    [switch]$DriverPackage
)
$ErrorActionPreference = "Stop"
if (-not (Test-Path $Path)) { Write-Host "MISSING $Path"; exit 2 }
$item = Get-Item $Path
$files = @()
if ($item.PSIsContainer) {
    if ($DriverPackage) {
        $files = @(Get-ChildItem $Path -Recurse -File | Where-Object { $_.Extension -in ".cat", ".sys", ".dll", ".exe" })
    } else {
        $files = @(Get-ChildItem $Path -Recurse -File | Where-Object { $_.Extension -in ".exe", ".sys", ".cat" })
    }
} else {
    $files = @($item)
}
$failed = $false
$validCount = 0
if ($files.Count -eq 0) {
    Write-Host "NO-SIGNED-BINARIES $Path"
    if ($RequireValid) { exit 1 } else { exit 0 }
}
foreach ($f in $files) {
    $sig = Get-AuthenticodeSignature -FilePath $f.FullName
    $status = [string]$sig.Status
    $subject = if ($sig.SignerCertificate) { $sig.SignerCertificate.Subject } else { "" }
    Write-Host ("{0} {1} subject=[{2}]" -f $status, $f.Name, $subject)
    if ($status -eq "Valid") {
        if ($ExpectedSubject -and ($subject -notlike "*$ExpectedSubject*")) {
            Write-Host "PUBLISHER-MISMATCH $($f.Name)"
            $failed = $true
        } else {
            $validCount++
        }
    } elseif ($RequireValid) {
        $failed = $true
    }
}
if ($DriverPackage -and $RequireValid) {
    $cats = @($files | Where-Object { $_.Extension -eq ".cat" })
    $sys = @($files | Where-Object { $_.Extension -eq ".sys" })
    if ($cats.Count -eq 0) { Write-Host "MISSING-CATALOG"; $failed = $true }
    if ($sys.Count -eq 0) { Write-Host "MISSING-DRIVER-BINARY"; $failed = $true }
}
if ($failed) { exit 1 }
Write-Host "PASS signatures (valid=$validCount, required=$RequireValid)"
exit 0
