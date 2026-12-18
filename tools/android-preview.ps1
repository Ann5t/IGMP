param(
    [string]$Catalog = "",
    [switch]$Lab,
    [switch]$X86Only,
    [int]$Code = 17
)
# Local debug builds. Package installation and catalog pairing are separate.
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
$env:IGMP_PREVIEW_LIBRARY = 'paired'
$env:IGMP_PREVIEW_KEY = $key
$env:IGMP_ANDROID_LAB = if ($Lab) {'1'} else {'0'}
$env:ANDROID_NDK_ROOT = $env:ANDROID_NDK_HOME
$flavor = if ($Lab) {'lab'} else {'preview'}
$apk = "out/igmp-$flavor.apk"
$src = "platforms/mobile"
Push-Location -LiteralPath $root
try {
    $metadata = cargo metadata --format-version 1 --no-deps --locked --offline | ConvertFrom-Json -AsHashtable
    $cargoOutput = $metadata.target_directory
    if (!$cargoOutput) { throw 'Missing Cargo output directory' }
    $dir = Join-Path $cargoOutput ('mobile-' + [guid]::NewGuid())
    New-Item -ItemType Directory -Force "$dir/classes", 'out' | Out-Null
    aapt2 link -I $jar --manifest "$src/AndroidManifest.xml" --version-code $Code --version-name "0.1.$Code-$flavor" -o "$dir/base.apk"
    $files = (Get-ChildItem "$src/java" -Recurse -Filter '*.java').FullName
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
        jar uf base.apk classes.dex lib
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
