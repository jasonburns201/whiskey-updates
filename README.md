# Whiskey by SoChilla

**Xbox Series translation layer for Windows x64**, based on VODKA 0.9.1. Whiskey adapts the title's Xbox runtime calls, graphics commands, and shaders to run on a Windows PC with Direct3D 12. You supply the compatible title files and point the launcher at their folder. Compatibility is specific to the target title.

[Changelog](CHANGELOG.md) · [Download Whiskey.exe for Windows](https://github.com/jasonburns201/whiskey-updates/releases/latest/download/Whiskey.exe) · [Download the 1.0.2 source](source/1.0.2/Whiskey-1.0.2-source.zip) · [Build on Windows](docs/BUILD.md) · [Report an issue](https://github.com/jasonburns201/whiskey-updates/issues)

## What Whiskey changes

- **Frame pacing.** Helper threads follow the game's recording workload. Pending graphics uploads can wait on the GPU, freeing the game's main thread to continue.
- **Loading and shader caches.** Optional scheduling gives frame work priority during loading. Old shader-cache entries are cleaned during preparation.
- **Launcher and diagnostics.** Whiskey keeps its own settings, backs up saves before launch, and includes tools for measuring stutters and checking graphics capabilities.

## Install and launch

1. Download **[Whiskey.exe](https://github.com/jasonburns201/whiskey-updates/releases/latest/download/Whiskey.exe)** and double-click it.
2. On first launch, Whiskey downloads the launcher, the runtime (`vodka.exe`), compiled replacement shaders, Direct3D 12 Agility, and SDL3. It checks each file against the release manifest and installs Microsoft WebView2 if needed.
3. Choose your compatible title folder in the launcher. Its runtime manager handles the optional components for your graphics card.

Open the same downloaded executable each time. It checks GitHub, repairs missing or changed managed files, and then opens Whiskey. The default install folder is `%LOCALAPPDATA%\Whiskey\run`. To update an existing installation in place, close Whiskey and put the downloaded executable in the installation root, **one level above** the existing `run` folder. Older installations that used the PowerShell updater should switch to this executable once.

## Requirements

| Component | Windows build |
| --- | --- |
| OS and CPU | Windows 10 or 11 x64. The upstream baseline is x86-64-v3 with AVX2. The published 1.0.2 runtime is a tuned build. |
| Graphics | Direct3D 12 with Shader Model 6.6, enhanced barriers, Resource Binding Tier 3, and 32-lane waves. Upstream lists NVIDIA RTX or Radeon RX 6000 and newer with at least 8 GB VRAM. Radeon support is experimental. |
| Runtime files | Compatible replacement shaders, D3D12 Agility SDK runtime, and WebView2 for the launcher. Optional graphics features require their corresponding runtime libraries. |
| Game data | Your own compatible Xbox Series title files. Keep them outside the release repository. |

## Project layout

| Component | Role |
| --- | --- |
| `vodka.exe` | Whiskey's runtime executable. It retains the upstream filename. |
| Downloaded `Whiskey.exe` | Installs, verifies, updates, and starts Whiskey. |
| Installed `run/Whiskey.exe` | Application window for paths, settings, runtime management, and starting the title. |
| [`release/`](release/) | Matched executable pair and version metadata used by GitHub Actions. |

## Reporting issues

Include your Whiskey version, Windows version, CPU, GPU, driver version, and the steps that reproduce the problem. For a rendering or frame-pacing issue, include the graphics settings and whether the problem occurs after shader preparation. Attach a short relevant log excerpt with personal paths removed.

## License and credits

Whiskey is SoChilla's fork of **VODKA 0.9.1** by skuza and contributors, based on the larp/VIctory compatibility-layer work. Whiskey also incorporates changes from Vodka Continued and hardware capability checks from Hyperport. The core project uses GPL-3.0-or-later. Third-party components retain their own notices. [License](LICENSE) · [Whiskey credits](docs/CREDITS.md) · [Upstream VODKA](https://github.com/skuza-oss/vodka)
