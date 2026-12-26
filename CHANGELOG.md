# Whiskey changelog

## 1.0.4

- A dedicated worker batches small draw-data pieces into larger chunks. Previously, the frame waited on this work, which the build notes put at about 2 ms per frame.
- The worker preserves the draw data byte for byte, retaining the 1.0.3 flicker fix.

## 1.0.3

- On GeForce RTX 20 and 30 series cards, Whiskey copies small draw data and reserves direct GPU reads for large pieces to address flicker.
- If the game modifies data before the GPU reads it, Whiskey falls back to copying that piece.

## 1.0.2

- Download one Windows executable. It fetches and verifies the launcher, core, shaders, and runtime libraries, and checks for WebView2 before opening Whiskey.
- The launcher and public project credits now use **SoChilla**.
- GeForce RTX 20 and 30 series cards now fetch drawing data directly by default. In the maintainer's in-run comparison, this produced about 9% more FPS and roughly one-third as many pauses over 100 ms. The setting can be disabled under **Settings → Whiskey → Card reads for itself**.

## 1.0.1

- Introduced direct GPU reads on GeForce RTX 20 and 30 series as an opt-in setting.

## 1.0.0

- Refreshed the profile-guided optimization data and added a build-time check that the tuning profile matches. The game core followed the tested 0.2.7 code.

## 0.2.7

- Reduced CPU work in draw calls by reusing descriptor-heap lookups. Descriptor copies avoid temporary vector allocations, and ray-tracing scratch and map lookups are batched. These changes adapt lixonik's Vodka Continued proposals #50 and #51.
- Performance tests count repeated requests to unpack the same data, helping identify redundant loading work.
- Removed **Give back empty memory**. Local testing found that the experimental setting reclaimed little memory.

## 0.2.6

- Enabled **Loading steps back** by default. One loading thread can unpack at full speed while the others use spare CPU time. Local driving tests observed fewer stutters, with results varying between runs.
- Preserved prepared shaders across most updates and began shader preparation earlier. Changing audio or controller settings now preserves the warm-cache manifest.
- Fixed dark speckles on road materials illuminated by headlights. Credit to ClemEsBot1, following rison1337's VODKA #1566.
- The launcher rediscovers files after folders move and prompts for paths it still needs.
- Added **Give back empty memory** as an opt-in experiment. It was removed in 0.2.7.
- Integrated six fixes from Vodka Continued: preserve the warm-cache manifest after audio or controller changes (rodziggy), continue when Windows refuses a thread (rodziggy), run a queued task as a serialized port closes (rodziggy), retry reads up to 16 MiB after a decode failure (hombx), serialize the first bind of a raw reflection pipeline (Ibn-batutta), and wait for distant-window culling (Ibn-batutta).

## 0.2.5

- Introduced **Loading steps back** as an opt-in scheduling mode for driving stutters.
- Added **Get everything ready** beside Play to download compatible GPU add-ons and prepare shaders.
- Whiskey builds retain their own add-ons instead of copying them from an existing VODKA installation.
- Benchmark tests restart automatically if the benchmark camera gets stuck.