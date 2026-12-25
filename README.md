# Whiskey

**Xbox Series translation layer for Windows x64**, based on VODKA 0.9.1. Whiskey adapts the title's Xbox runtime calls, graphics commands, and shaders to run on a Windows PC with Direct3D 12. You supply the compatible title files and point the launcher at their folder. Compatibility is specific to the target title.

[Changelog](CHANGELOG.md) · [Download the latest update](https://github.com/jasonburns201/whiskey-updates/releases/latest) · [Download the 0.2.7 source](source/0.2.7/Whiskey-0.2.7-source.zip) · [Build on Windows](docs/BUILD.md) · [Report an issue](https://github.com/jasonburns201/whiskey-updates/issues)

## What Whiskey changes

- **Frame pacing.** Helper threads follow the game's recording workload. Pending graphics uploads can wait on the GPU, freeing the game's main thread to continue.
- **Loading and shader caches.** Optional scheduling gives frame work priority during loading. Old shader-cache entries are cleaned during preparation.
- **Launcher and diagnostics.** Whiskey keeps its own settings, backs up saves before launch, and includes tools for measuring stutters and checking graphics capabilities.

## Update an existing installation

The Windows release contains a matched launcher and runtime for installations that already have Whiskey's compiled replacement shaders and runtime dependencies. The release manifest identifies the compatible shader set.

1. Close Whiskey and the game.
2. From the same release, save `Start-Whiskey.ps1` and `github-repository.txt` in the Whiskey installation folder, **one level above** `run\`.
3. From that folder, start Whiskey with the command below. The script downloads changed executables, checks their SHA-256 hashes against the release manifest, and opens the launcher after verification succeeds.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\Start-Whiskey.ps1
```

Use this entry point for subsequent launches. Starting the 0.2.4 executable directly skips the online check. The public update channel requires a connection to GitHub. For a fresh build, follow the [Windows build guide](docs/BUILD.md).

## Requirements

| Component | Windows build |
| --- | --- |
| OS and CPU | Windows 10 or 11 x64. The upstream baseline is x86-64-v3 with AVX2. The published 0.2.7 runtime is a tuned build. |
| Graphics | Direct3D 12 with Shader Model 6.6, enhanced barriers, Resource Binding Tier 3, and 32-lane waves. Upstream lists NVIDIA RTX or Radeon RX 6000 and newer with at least 8 GB VRAM. Radeon support is experimental. |
| Runtime files | Compatible replacement shaders, D3D12 Agility SDK runtime, and WebView2 for the launcher. Optional graphics features require their corresponding runtime libraries. |
| Game data | Your own compatible Xbox Series title files. Keep them outside the release repository. |

## Project layout

| Component | Role |
| --- | --- |
| `vodka.exe` | Whiskey's runtime executable. It retains the upstream filename. |
| `Whiskey.exe` | Windows launcher for paths, settings, runtime management, and starting the title. |
| `Start-Whiskey.ps1` | Checks the public release and starts an existing installation. |
| [`release/`](release/) | Matched executable pair and version metadata used by GitHub Actions. |

## Reporting issues

Include your Whiskey version, Windows version, CPU, GPU, driver version, and the steps that reproduce the problem. For a rendering or frame-pacing issue, include the graphics settings and whether the problem occurs after shader preparation. Attach a short relevant log excerpt with personal paths removed.

## License and credits

Whiskey is Jason's fork of **VODKA 0.9.1** by skuza and contributors, based on the larp/VIctory compatibility-layer work. Whiskey also incorporates changes from Vodka Continued and hardware capability checks from Hyperport. The core project uses GPL-3.0-or-later. Third-party components retain their own notices. [License](LICENSE) · [Whiskey credits](docs/CREDITS.md) · [Upstream VODKA](https://github.com/skuza-oss/vodka)
