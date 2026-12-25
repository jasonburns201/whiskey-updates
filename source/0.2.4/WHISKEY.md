# Whiskey 0.2

A private build for one PC. It is a modified version of **VODKA 0.9.1** by skuza and contributors
(commit b97d1a94), modified on 2026-12-24 and 2026-12-25. Licence: GPL-3.0-or-later, as for the original. See LICENSE.

## What is different from VODKA 0.9.1

Our own changes (Jason, with Claude):
- Helper threads that keep pace with the game's recording threads (`LARP_THIN_BALANCE*`).
- Copies to the graphics card that are still running are waited for by the card, not by the game's main thread (`LARP_LATE_COPIES`).
- A second chance for memory that arrives late (`LARP_LATE_MAP_MS`).
- Loading that gives way to the frame (`LARP_LOAD_FRAME_FIRST`, off unless asked for).
- Old shader files are cleaned up while shaders are prepared, not while the game runs (`LARP_CACHE_GC`).
- The game can come before other open programs when the processor is full (`LARP_GAME_FIRST`, off unless asked for).
- The launcher: Whiskey's own name, look and settings page, its own folder for settings, a copy of the saves before every start, no update check.
- Measuring tools for tests (`LARP_STAGE_TIMES`, `LARP_SAMPLE`, `LARP_AB`), off unless asked for.

Taken from **Vodka Continued** by ClemEsBot1 (https://git.gtahub.st/ClemEsBot1/vodka-continued, GPL-3.0-or-later),
which took most of them from pull requests to VODKA. Authors: Ibn-batutta, corych, lixonik, grosterr (groster17800), ClemEsBot1:
- fix(dstorage): keep fair starts after a staging bypass (Ibn-batutta)
- perf(dstorage): reuse idle scratch across stages (ابن بطّوطة)
- fix(pipelines): share one second of shader waits across a frame (ClemEsBot1)
- perf(shadow): bound scratch space for page merges (ابن بطّوطة)
- fix(rt): reject stale returns after a pool drain (ابن بطّوطة)
- fix(staging): reclaim idle upload arenas (ابن بطّوطة)
- fix(mips): reclaim queued detiles after claims (Ibn-batutta)
- fix(list): drop buffers of idle command lists (ابن بطّوطة)
- fix(host): release read-back holds when their submission completes (corych)
- fix(mips): keep compaction progress across pressure changes (ابن بطّوطة)
- fix(mips): count cap evictions once per trim (ابن بطّوطة)
- perf(mips): retire sparse textures after unlocking (ابن بطّوطة)
- fix(mips): process ready textures before waiting (Ibn-batutta)
- fix(heaps): wake upload waiters when space returns (Ibn-batutta)
- fix(pager): reclaim idle blocks after reads (Ibn-batutta)
- fix(texevents): stop counting settled texture reads (Ibn-batutta)
- fix(pipeline): publish a drawn pipeline before saving it (ابن بطّوطة)
- fix(draw): refresh buffer views after a cut (lixonik)
- fix(shadow): place 12-byte buffer views near the start of a copy (grosterr)
- fix(draw): read padded promoted views from the fed copy (grosterr)
- fix(poolheap): keep mapped resources until the card is done (ClemEsBot1)
- fix(pipelines): stop holding every frame for a shader already given up on (ClemEsBot1)

## Hyperport (Zetra, GPL-3.0-or-later, github.com/mr-zetra/hyperport)

- which features the graphics card check asks for (launcher, `pcsetup/card.rs`)
