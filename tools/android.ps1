param([int]$Code=16)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
Set-Location (Join-Path $PSScriptRoot '..')
$tools=Join-Path $env:ANDROID_HOME 'build-tools/35.0.0'
$jar=Join-Path $env:ANDROID_HOME 'platforms/android-35/android.jar'
$llvm=Join-Path $env:ANDROID_NDK_HOME 'toolchains/llvm/prebuilt/windows-x86_64/bin'
$env:PATH="$env:JAVA_HOME/bin;$tools;$llvm;$env:PATH"
$dir="target/apk-"+[guid]::NewGuid()
New-Item -ItemType Directory -Force "$dir/classes",out | Out-Null
foreach($pair in @('x86_64-linux-android:x86_64','aarch64-linux-android:arm64-v8a')){
 $t,$abi=$pair.Split(':')
 $key=$t.Replace('-','_').ToUpperInvariant()
 [Environment]::SetEnvironmentVariable("CARGO_TARGET_${key}_LINKER","$llvm/clang.exe")
 [Environment]::SetEnvironmentVariable("CARGO_TARGET_${key}_RUSTFLAGS","-C link-arg=--target=${t}26 -C link-arg=-Wl,-z,max-page-size=16384")
 [Environment]::SetEnvironmentVariable("CC_"+$t.Replace("-","_"),"$llvm/${t}26-clang.cmd")
 [Environment]::SetEnvironmentVariable("CXX_"+$t.Replace("-","_"),"$llvm/${t}26-clang++.cmd")
 [Environment]::SetEnvironmentVariable("AR_"+$t.Replace("-","_"),"$llvm/llvm-ar.exe")
 $env:ANDROID_NDK_ROOT=$env:ANDROID_NDK_HOME
 cargo build --locked --release --target $t -p igmp-core -j 2
 cargo build --locked --target $t -p igmp-android -j 2
 New-Item -ItemType Directory "$dir/lib/$abi"|Out-Null
 Copy-Item "target/$t/debug/libigmp_android.so" "$dir/lib/$abi/"
 Copy-Item "target/$t/release/libigmp_core.so" "$dir/lib/$abi/"
}
$src='platforms/android'
aapt2 link -I $jar --manifest "$src/AndroidManifest.xml" --version-code $Code --version-name "0.1.$Code" -o "$dir/base.apk"
$files=(Get-ChildItem "$src/src" -Recurse -Filter *.java).FullName
javac -Xlint:deprecation --release 17 -encoding UTF-8 -classpath $jar -d "$dir/classes" $files
jar cf "$dir/classes.jar" -C "$dir/classes" .
d8.bat --min-api 26 --lib $jar --output $dir "$dir/classes.jar"
Push-Location $dir
try {jar uf base.apk classes.dex lib;zipalign -P 16 -f 4 base.apk aligned.apk} finally {Pop-Location}
$keys="$env:LOCALAPPDATA/IGMP/dev"
New-Item -ItemType Directory -Path $keys -Force|Out-Null
$store="$keys/debug.jks"
if(!(Test-Path $store)){keytool -genkeypair -keystore $store -alias igmp -storepass android -keypass android -keyalg RSA -keysize 2048 -validity 3650 -dname 'CN=IGMP Debug'}
apksigner.bat sign --ks $store --ks-pass pass:android --out out/igmp-debug.apk "$dir/aligned.apk"
apksigner.bat verify --verbose out/igmp-debug.apk
