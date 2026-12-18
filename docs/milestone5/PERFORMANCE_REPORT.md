# CPU rasterization

benchmark.py starts a fresh CLI process per render, checks cpu_tile_raster and records render time plus end-to-end latency. Exclude the first warm-up of eleven trials. Nearest-rank p95 is the maximum for ten samples.

| Asset | Size | Render median ms | Render p95 ms | Wall median ms |
|---|---:|---:|---:|---:|
| Coat | 256 | 26.00 | 41.51 | 105.53 |
| Coat | 512 | 38.04 | 49.30 | 124.91 |
| Watch | 256 | 10.28 | 16.90 | 101.00 |
| Watch | 512 | 9.13 | 23.49 | 87.91 |

The 512 watch median came in below 256. Rerun in isolation before extrapolating. These times exclude offline portrait ray tracing. Studio is an optional multi-second CPU render for close review. GPU memory attribution, constrained memory tests, Linux Vulkan and macOS Metal remain unmeasured.
