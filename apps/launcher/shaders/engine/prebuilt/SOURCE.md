# Prebuilt native files

Built from this repository's `proxy\` after merging SCSKiller v1.4.9 (`05205ef1f6c3914b1f1245d133ebc710e2d30b52`) with
`-DSCSK_VERSION=1.4.9-exo.1`, Visual Studio 18 Build Tools (MSVC 14.52), Release:

```
cmake -S proxy -B <x64 folder> -A x64 -DSCSK_VERSION=1.4.9-exo.1
cmake -S proxy -B <x86 folder> -A Win32 -DSCSK_VERSION=1.4.9-exo.1
cmake --build <folder> --config Release
```

The tests (AppTests, OverlayIniTests) run the test-hook build in `proxy\build` instead, configured with
`-DSCSK_VERSION=0.0.0-internal.0`: that turns on SCSK_TEST_HOOKS, and it is never shipped.

These replace the 1.4.8 builds (`1.4.8-exo.1`), carrying Exo's own change (the recorder log's count of creates over
20 ms) plus upstream 1.4.9's `proxy\` update (the recorder's VAC check reads Steam's app info shards). A version other
than `0.0.0-internal*` leaves `SCSK_TEST_HOOKS` out, as a release's does. `native\x86\d3d9.dll` comes from the Win32
folder, everything else from the x64 one. publish-service.ps1 copies them into engine\out\service in the app's layout.

Not code-signed: SCSKiller's signature came with its release, and these are Exo's builds.

| File | SHA-256 | From |
| --- | --- | --- |
| native/VkLayer_scskiller.dll | 30b2013d6338fac5272d6ce725a1f6d760cf5ebc9c8099d45bdb7d7502d705e4 | built here |
| native/d3d12.dll | 2f601f9cdaeb4eb0c10c3d574a355b00952d264a185196d98e517303f57e5864 | built here |
| native/d3d9.dll | 5e3d809654c0e5b4c898e18715d3712b8973c9e0d1bf04d54ea7108e41d1219c | built here |
| native/fossilize-replay.exe | 5fecdd0f81d5951d4e212784f1523ebb11ce0c86fe703d7728b6de8e74007b13 | built here |
| native/preload/dinput8.dll | 468d2dda6aec07ce9da2112ea829c572cd3f1bc22b079441d98d14f545666250 | built here |
| native/preload/version.dll | d2c305b7aff3ac9e102c0faf519be46dbdce9f13cdd7d7128524384ae289781c | built here |
| native/preload/winmm.dll | b9599fe7a1c5669974c9eb5ea86d40d7398f7d7b11822e4fe273c79d266b0744 | built here |
| native/scskiller_ags.dll | 65ea7fcb5ce601faac98a25644ea9c54501b8f90b8c950a39716c76ec730c98e | built here |
| native/scskiller_warm.exe | 1f22b85d72823cdeddb8fbde9820803c650b806072b85c13df98d5e08d800fc7 | built here |
| native/segheap/scskiller_warm.exe | 62ca8a5bcb03a099806ae7ed8a539e38b9346822b43a49748c3bf92cd4bf3785 | built here |
| native/x86/d3d9.dll | 3bbce98f8cc56ae7c4c33da09c07a25388cbeeba0965d0af6fde4297266c3bdb | built here |
| native/amd_ags_x64.dll | 482b241ea855fdd59aaa7687c385ce4165b5340857e6a0e6d15ba27ecb65ee70 | AMD's, unchanged |
| zlib-ng2.dll | 454be2f3d10f804ace577198401431db5e95d0286b59589bc28a40085388e7c2 | SCSKiller 1.4.2's release, unchanged since 1.3.0 |
