# Dot-source from the build script. No global Cargo configuration is changed.
$roots = [ordered]@{
    $HOME = '/rust-home'
    (Join-Path $HOME '.cargo') = '/cargo'
    (Join-Path $HOME '.rustup') = '/rustup'
    $project = '/lumabrowse'
}
if ($env:CARGO_HOME) { $roots[$env:CARGO_HOME] = '/cargo' }
if ($env:RUSTUP_HOME) { $roots[$env:RUSTUP_HOME] = '/rustup' }
$remaps = foreach ($entry in $roots.GetEnumerator()) {
    foreach ($prefix in @($entry.Key, $entry.Key.Replace('\','/'))) {
        "--remap-path-prefix=$prefix=$($entry.Value)"
    }
}
$flags = if ($env:CARGO_ENCODED_RUSTFLAGS) { $env:CARGO_ENCODED_RUSTFLAGS -split [char]31 } elseif ($env:RUSTFLAGS) { $env:RUSTFLAGS -split '\s+' }
$env:CARGO_ENCODED_RUSTFLAGS = (@($flags | Where-Object { $_ -and $_ -notin $remaps }) + $remaps) -join [char]31
