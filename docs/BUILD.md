# Build Whiskey on Windows

These steps compile the Whiskey 0.2.4 runtime, replacement shaders, and launcher from the 0.2.4 source tree. The GitHub release workflow publishes executables that a maintainer has already built. Running that workflow alone does not compile Rust or HLSL.

## Get the 0.2.7 source

Extract [Whiskey-0.2.7-source.zip](../source/0.2.7/Whiskey-0.2.7-source.zip) into a writable directory. The SHA-256 of this archive is **213D24ACA841B05298569F85400D50C4E0C05FDDB5BFF70F02A3785C52063360**. Start from the extracted source root for the Cargo commands below.

## Get the 0.2.4 source

[Download the exact source archive](https://github.com/jasonburns201/whiskey-updates/releases/download/live-51830111830-1/Whiskey-0.2.4-source.zip) and extract it into a writable folder. Its SHA-256 is `BD27CA742D4AA7D0ACD00AEEE979ECA071C03F4398BA59D9146BC5D9C44EF121`. Alternatively, clone this repository and open [source/0.2.4](../source/0.2.4/). Run the build commands below from that directory.

## Install the toolchain

Use an x64 Windows machine with Git, Rust via rustup, Visual Studio Build Tools with **Desktop development with C++** and the Windows SDK, and the x64 DirectX Shader Compiler (`dxc.exe`). The source pins Rust **1.98.1** and the **x86_64-pc-windows-msvc** target. For launcher UI development, install Node.js 24 and pnpm 11. Running the launcher requires the WebView2 Runtime.

## Compile the runtime and shaders

Open Developer PowerShell for Visual Studio. Start in the source directory that contains `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, and the `apps` and `crates` directories. The examples use Cargo's default target directories.

```powershell
cargo build --release --locked -p larp --bin vodka
```

The runtime binary is `target\release\vodka.exe`. Its build script compiles the HLSL under `shaders\replace\` and stages the results under `target\shader-replace\` with the default configuration. If shader compilation fails, check which SDK compiler is installed. Set `$env:DXC` to the full path to the intended x64 `dxc.exe`, then rerun the build.

## Compile the launcher

From the same source directory, build the web interface before compiling the Tauri launcher.

```powershell
Push-Location launcher
pnpm install --frozen-lockfile
pnpm run build
Pop-Location
cargo build --release --locked --manifest-path launcher/src-tauri/Cargo.toml
```

The launcher is a separate Cargo workspace. Its default output is `launcher\src-tauri\target\release\larp-launcher.exe`. Whiskey packages that file as `Whiskey.exe`. A custom `CARGO_TARGET_DIR` changes the output locations.

## Try a local build

Use a separate writable test folder. Place the launcher beside `vodka.exe`, name the launcher `Whiskey.exe`, and copy the compiled `shader-replace` directory alongside them. Use matching Direct3D 12 Agility SDK runtime files and the optional runtime libraries required for your settings. Open the test launcher directly, select your own title folder, and use **System → Runtimes** to inspect the runtime setup. Keep the live updater pointed at your regular installation so it cannot replace your test binaries.

## Run checks

From the source root, run either check independently. Game data is unnecessary for these source checks.

```powershell
.\scripts\check.ps1 -Scope Runtime
.\scripts\check.ps1 -Scope Launcher
```

These commands build from the published project's locked dependencies. The distributed 0.2.4 runtime used CPU tuning and profile-guided optimization, so a normal release build can produce a different executable hash.

## Publish a finished update

In the maintainer's Whiskey installation, put the matched `Whiskey.exe`, `vodka.exe`, and build-generated `version.json` in `versions\<version>\`. Run **Publish GitHub update.cmd** and enter that version. It stages the three files in the release repository's `release/` directory and pushes them to `main`. A maintainer working directly in a clone can update those same three files and push the commit instead.

The [publishing workflow](../.github/workflows/publish.yml) computes each binary's SHA-256 digest, uploads the assets to a draft, and publishes the finished release. Check the [Actions run](https://github.com/jasonburns201/whiskey-updates/actions) and the [latest release](https://github.com/jasonburns201/whiskey-updates/releases/latest). The current updater expects shader set `2e23df24e840`. A release that changes shaders also needs a distribution path for the matching shader files.
