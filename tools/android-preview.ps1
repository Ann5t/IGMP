param(
    [string]$Catalog = "",
    [switch]$Lab,
    [switch]$X86Only,
    [switch]$Bundled,
    [int]$Code = 20,
    [string]$UpdatesUrl = '',
    [string]$Notices = ''
)
# -Bundled is the independent listening preview. The original debug flavor still supports ADB pairing.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (!$Catalog) { $Catalog = Join-Path $root '../IGMP-Soundscapes/out/preview' }
$key = (Get-Content -Raw -LiteralPath (Join-Path $Catalog 'public.hex')).Trim()
if ($key -cnotmatch '^[a-f0-9]{64}$') { throw 'Invalid preview key' }
$tools = Join-Path $env:ANDROID_HOME 'build-tools/35.0.0'
$jar = Join-Path $env:ANDROID_HOME 'platforms/android-35/android.jar'
$llvm = Join-Path $env:ANDROID_NDK_HOME 'toolchains/llvm/prebuilt/windows-x86_64/bin'
$env:PATH = "$env:JAVA_HOME/bin;$tools;$llvm;$env:PATH"
$env:IGMP_BUNDLE_UPDATES_URL = $null
if ($UpdatesUrl) {
    $uri = [uri]$UpdatesUrl
    if (!$Bundled -or !$uri.IsAbsoluteUri -or !$uri.Host -or $uri.UserInfo -or
        !$uri.Port -or !$UpdatesUrl.StartsWith('https://') -or
        $UpdatesUrl -match '[^!-~]|[@?#\\%]|/$|^https://[^/]+:(/|$)|/\.\.?(/|$)') {
        throw 'Use -Bundled and a plain HTTPS base without a trailing slash.'
    }
    $env:IGMP_BUNDLE_UPDATES_URL = $UpdatesUrl
}
if ($Bundled) {
    $env:IGMP_APK_KEY = $key
    $env:IGMP_PREVIEW_KEY = $null
    $env:IGMP_PREVIEW_LIBRARY = $null
} else {
    $env:IGMP_APK_KEY = $null
    $env:IGMP_PREVIEW_LIBRARY = 'paired'
    $env:IGMP_PREVIEW_KEY = $key
}
$env:IGMP_ANDROID_LAB = if ($Lab) {'1'} else {'0'}
$env:ANDROID_NDK_ROOT = $env:ANDROID_NDK_HOME
$flavor = if ($Lab) {'lab'} else {'preview'}
if ($Bundled) { $flavor = "listening-$flavor" }
$apk = "out/igmp-$flavor.apk"
$Catalog = (Resolve-Path -LiteralPath $Catalog).Path
if ($Notices) {
    if (!$Bundled) { throw 'Notices require a bundled preview.' }
    $Notices = (Resolve-Path -LiteralPath $Notices).Path
    python -B "$root/tools/runtime_notices.py" android --check $Notices
    if ($LASTEXITCODE) { throw 'Invalid Android dependency notices.' }
}
$src = "platforms/mobile"
Push-Location -LiteralPath $root
try {
    $metadata = cargo metadata --format-version 1 --no-deps --locked --offline | ConvertFrom-Json -AsHashtable
    $cargoOutput = $metadata.target_directory
    if (!$cargoOutput) { throw 'Missing Cargo output directory' }
    $dir = Join-Path $cargoOutput ('mobile-' + [guid]::NewGuid())
    New-Item -ItemType Directory -Force "$dir/classes", 'out' | Out-Null
    $extra = @()
    if ($Bundled) {
        $assets = New-Item -ItemType Directory -Path "$dir/assets"
        cargo run --locked -p igmp-player --example bundle -- $Catalog "$assets/library"
        Copy-Item -LiteralPath "$root/LICENSE" -Destination "$assets/LICENSE"
        if ($Notices) {
            Copy-Item -LiteralPath $Notices -Destination "$assets/THIRD-PARTY.zip"
        }
        $id = if ($Lab) { 'dev.igmp.listening.lab' } else { 'dev.igmp.listening' }
        $extra = @('--rename-manifest-package', $id)
    }
    aapt2 compile --dir "$src/res" -o "$dir/ui.zip"
    aapt2 link -I $jar --java "$dir/generated" --custom-package dev.igmp.preview --manifest "$src/AndroidManifest.xml" --version-code $Code --version-name "0.1.$Code-$flavor" @extra -o "$dir/base.apk" "$dir/ui.zip"
    $files = (Get-ChildItem "$src/java", "$dir/generated" -Recurse -Filter '*.java').FullName
    javac -Xlint:deprecation --release 17 -encoding UTF-8 -classpath $jar -d "$dir/classes" $files
    jar cf "$dir/classes.jar" -C "$dir/classes" .
    d8.bat --min-api 26 --lib $jar --output $dir "$dir/classes.jar"
    $targets = @('x86_64-linux-android:x86_64')
    if (!$X86Only) { $targets += 'aarch64-linux-android:arm64-v8a' }
    foreach ($pair in $targets) {
        $t, $abi = $pair.Split(':')
        $name = $t.Replace('-', '_')
        $upper = $name.ToUpperInvariant()
        [Environment]::SetEnvironmentVariable("CARGO_TARGET_${upper}_LINKER","$llvm/clang.exe")
        [Environment]::SetEnvironmentVariable("CARGO_TARGET_${upper}_RUSTFLAGS","-C link-arg=--target=${t}26 -C link-arg=-Wl,-z,max-page-size=16384")
        [Environment]::SetEnvironmentVariable("CC_$name","$llvm/${t}26-clang.cmd")
        [Environment]::SetEnvironmentVariable("CXX_$name","$llvm/${t}26-clang++.cmd")
        [Environment]::SetEnvironmentVariable("AR_$name","$llvm/llvm-ar.exe")
        cargo build --locked --release --target $t -p igmp-mobile -j 4
        New-Item -ItemType Directory "$dir/lib/$abi" | Out-Null
        Copy-Item -LiteralPath "$cargoOutput/$t/release/libigmp_mobile.so" -Destination "$dir/lib/$abi/"
        & "$llvm/llvm-strip.exe" --strip-unneeded "$dir/lib/$abi/libigmp_mobile.so"
    }
    Push-Location $dir
    try {
        # aapt2 -A on Windows writes nested assets with backslashes. AssetManager
        # only understands ZIP paths with '/'. jar always uses that separator.
        $entries = @('classes.dex', 'lib')
        if ($Bundled) { $entries += 'assets' }
        jar uf base.apk @entries
        if ($Bundled) {
            $paths = jar tf base.apk
            if ($paths -cnotcontains 'assets/library/catalog.json' -or
                    $paths -match '\\' -or !($paths -cmatch '^assets/library/blobs/[0-9a-f]{64}$')) {
                throw 'Invalid APK library paths'
            }
        }
        zipalign -P 16 -f 4 base.apk aligned.apk
    } finally { Pop-Location }
    $keys = Join-Path $env:LOCALAPPDATA 'IGMP/dev'
    New-Item -ItemType Directory -Path $keys -Force | Out-Null
    $store = Join-Path $keys 'preview-debug.jks'
    if (!(Test-Path -LiteralPath $store)) {
        keytool -genkeypair -keystore $store -alias igmp -storepass android -keypass android -keyalg RSA -keysize 2048 -validity 3650 -dname 'CN=IGMP Preview'
    }
    apksigner.bat sign --ks $store --ks-pass pass:android --out $apk "$dir/aligned.apk"
    apksigner.bat verify --verbose $apk
    zipalign -P 16 -c 4 $apk
    Write-Host "Built local $apk"
} finally { Pop-Location }
