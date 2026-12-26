# Whiskey 1.0.4 benchmark

Latest completed **virage-reference** run matching the released runtime's SHA-256. Finished 2026-12-26 04:33 UTC.

| Average FPS | Median FPS | 1% low FPS | P95 frame time | P99 frame time |
| ---: | ---: | ---: | ---: | ---: |
| **19.0** | **19.5** | **9.4** | 80.3 ms | 95.3 ms |

**Test settings:** AMD Ryzen 5 3600X 6-Core Processor (12 threads), NVIDIA GeForce RTX 3070 Ti, 1920x1080, series-s, dlss performance, frame generation off.
<!-- overview:end -->

Across 8,541 timed frames: median frame time **51.3 ms**. Equal-weight average of pass FPS: **20.3 FPS**. Median FPS is 1,000 divided by median frame time in milliseconds. The 1% low uses 1,000 divided by the mean frame time of the slowest 1% of frames, rounded up to a whole frame.

| Pass / route | Frames | Average FPS | Median FPS | P50 ms | P95 ms | P99 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1. abismo-key-road | 1,775 | 29.5 | 30.0 | 33.3 | 41.9 | 47.5 |
| 2. vice-city-downtown-1 | 1,072 | 17.9 | 18.0 | 55.4 | 65.0 | 72.2 |
| 3. atlantic-coast | 1,168 | 19.5 | 19.9 | 50.4 | 63.9 | 73.6 |
| 4. port-gellhorn-road | 1,071 | 21.0 | 21.2 | 47.2 | 56.3 | 65.0 |
| 5. jason-house | 862 | 18.7 | 19.1 | 52.5 | 65.0 | 71.3 |
| 6. fast-drive | 2,593 | 15.1 | 15.3 | 65.5 | 92.2 | 108.2 |

**Benchmark VRAM:** median 4,797 MB, peak 5,236 MB, median budget 7,249 MB. Over-target samples: 0 of 10,176.

## Latest completed PC session for this version

Separate session, started 2026-12-25 21:55 (local log time). Recorded 92 minutes at 2-second intervals.

| PC log metric | Measurement |
| --- | --- |
| Average / slowest five-second window | 17.1 / 9.2 FPS |
| Stutters over 100 ms | 590 (8.0/min), longest 495 ms |
| CPU | AMD Ryzen 5 3600X 6-Core Processor, 93% busy (70% game, 22% other) |
| GPU | NVIDIA GeForce RTX 3070 Ti, 44% busy, peak 54 °C and 144 W (limit 290 W) |
| Peak GPU memory | 7.4 of 8.0 GB |
| System memory | 20.2 GB peak game usage, 1.7 GB minimum free of 24 GB |
| Disk 1 | 6% busy, peak 100%, slowest read 9 ms |
| Disk 2 | 0% busy, peak 100%, slowest read 284 ms |
| Bottleneck estimate from logger | processor 83% |
