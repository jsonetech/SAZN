param([switch]$Update)

# Optional tooling: unsafe-usage report for the workspace (cargo-geiger).
#
# NOT part of scripts/ci.ps1: BLUEPRINT §3.4 fixes the six DoD commands and
# this tool is advisory. Install it with `cargo install cargo-geiger --locked`.
#
# Usage:
#   pwsh -File scripts/geiger.ps1            # check against the baseline
#   pwsh -File scripts/geiger.ps1 -Update    # rewrite the baseline
#
# The baseline (scripts/geiger-baseline.json) records, per workspace crate,
# the unsafe usage found in that crate's own code. Any increase fails: the
# workspace forbids `unsafe_code` except the WASM C-ABI adapter, so every
# non-zero count must be justified in the baseline. Unsafe counts of external
# dependencies are printed for information only: they move with every
# dependency update and are not this repository's code.
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$baselinePath = Join-Path $PSScriptRoot "geiger-baseline.json"

# Workspace members, in the order of the root manifest.
$members = @(
    "sazn-core", "sazn-kkg", "sazn-safety", "sazn-receipt", "sazn-proto",
    "sazn-server", "sazn-client", "sazn-web", "sazn-nexus", "sazn-mcp", "xtask"
)

function Get-ManifestPath([string]$crate) {
    if ($crate -eq "xtask") {
        return (Join-Path $root "xtask/Cargo.toml")
    }
    Join-Path $root "crates/$crate/Cargo.toml"
}

# One cargo-geiger JSON report, parsed. cargo-geiger exits non-zero when it
# prints parse warnings about third-party files, so the JSON decides.
function Get-GeigerReport([string]$crate) {
    $manifest = Get-ManifestPath $crate
    $lines = & cargo geiger --manifest-path $manifest --output-format Json --quiet 2>$null
    $json = $lines -join "`n"
    if (-not $json) {
        throw "cargo geiger produced no report for $crate"
    }
    $json | ConvertFrom-Json
}

# The unsafe counters of one geiger package entry.
function Get-UnsafeCounts($package) {
    $used = $package.unsafety.used
    @{
        functions = $used.functions.unsafe_
        exprs     = $used.exprs.unsafe_
        impls     = $used.item_impls.unsafe_
        traits    = $used.item_traits.unsafe_
        methods   = $used.methods.unsafe_
    }
}

$firstParty = [ordered]@{}
# Every external package seen, once, keyed name@version.
$dependencyPackages = @{}
# Fixed counter list: enumerating a hashtable's Keys while updating its values
# is not allowed, and it keeps the print order stable.
$counters = @("functions", "exprs", "impls", "traits", "methods")

foreach ($crate in $members) {
    $report = Get-GeigerReport $crate
    # The report is rooted at the crate itself; everything else is its tree.
    $own = $report.packages | Where-Object { $_.package.id.name -eq $crate } | Select-Object -First 1
    if (-not $own) {
        throw "the geiger report of $crate does not contain the crate itself"
    }
    $firstParty[$crate] = Get-UnsafeCounts $own

    foreach ($package in $report.packages) {
        if ($null -ne $package.package.id.source) {
            $key = "$($package.package.id.name)@$($package.package.id.version)"
            $dependencyPackages[$key] = Get-UnsafeCounts $package
        }
    }
    $ownCounts = ($counters | ForEach-Object { "$_=$($firstParty[$crate][$_])" }) -join " "
    Write-Host ("{0,-14} first-party unsafe: {1}" -f $crate, $ownCounts)
}

$dependencyTotals = @{ functions = 0; exprs = 0; impls = 0; traits = 0; methods = 0 }
foreach ($counts in $dependencyPackages.Values) {
    foreach ($key in $counters) {
        $dependencyTotals[$key] += $counts[$key]
    }
}
Write-Host ""
Write-Host ("External dependencies: {0} packages" -f $dependencyPackages.Count)
Write-Host ("Unsafe totals (used): {0}" -f
    (($counters | ForEach-Object { "$_=$($dependencyTotals[$_])" }) -join " "))

if ($Update) {
    $firstParty | ConvertTo-Json -Depth 5 | Set-Content -Path $baselinePath -Encoding utf8
    Write-Host ""
    Write-Host "Baseline written to $baselinePath"
    exit 0
}

if (-not (Test-Path $baselinePath)) {
    throw "missing baseline: $baselinePath (run with -Update once)"
}
$baseline = Get-Content $baselinePath -Raw | ConvertFrom-Json

$failed = $false
foreach ($crate in $firstParty.Keys) {
    $expected = $baseline.$crate
    if (-not $expected) {
        Write-Host "FAIL: $crate is not in the baseline (run with -Update after justifying it)"
        $failed = $true
        continue
    }
    foreach ($key in $firstParty[$crate].Keys) {
        $actual = $firstParty[$crate][$key]
        if ($actual -gt $expected.$key) {
            Write-Host "FAIL: $crate $key unsafe usage grew: $($expected.$key) -> $actual"
            $failed = $true
        }
    }
}
if ($failed) {
    exit 1
}
Write-Host ""
Write-Host "geiger: OK (first-party unsafe usage within the baseline)"
