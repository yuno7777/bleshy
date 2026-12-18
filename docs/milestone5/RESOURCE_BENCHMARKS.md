# Release measurements

Windows 11, Core i7-13620H, 16 GB, RTX 4060 Laptop, Vulkan. The original twenty scenes use 1080p High hero renders. telemetry.json preserves individual measurements.

| Range | 7f540e8 | Updated first 20 |
|---|---:|---:|
| Generation ms | 1.44–558.03 | 1.27–1207.23 |
| Hero render ms | 32.23–236.30 | 14.64–200.25 |
| Working set MiB | 222.32–234.15 | 221.86–232.50 |

The slowest observed generation increased. Working set is sampled, not a peak allocation measurement. Builds and other loads overlapped portions of the runs. No speedup claim is supported. See PERFORMANCE_REPORT.md for the separate CPU run.
