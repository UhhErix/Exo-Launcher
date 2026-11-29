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

These replace the 1.4.8 builds (`1.4.8-exo.1`). They carry upstream 1.4.9's `proxy\` update (the recorder's VAC check
reads Steam's app info shards) and Exo's own warm changes: the start watchdog and its journal resume (`warm.cpp`,
`warm_watch.h`, `warm_items.h`) and the memory-restart trigger (`warm_memory.h`, `proxy.cpp`'s `warm_main`). The
recorder log's over-20 ms counters are upstream's again. A version other
than `0.0.0-internal*` leaves `SCSK_TEST_HOOKS` out, as a release's does. `native\x86\d3d9.dll` comes from the Win32
folder, everything else from the x64 one. publish-service.ps1 copies them into engine\out\service in the app's layout.

Not code-signed: SCSKiller's signature came with its release, and these are Exo's builds.

| File | SHA-256 | From |
| --- | --- | --- |
| native/VkLayer_scskiller.dll | 30b2013d6338fac5272d6ce725a1f6d760cf5ebc9c8099d45bdb7d7502d705e4 | built here |
| native/d3d12.dll | 901bebe3e7d24e6bc13392fb0e8e18fd5ed984e93ffad7730b9057912dd387ee | built here |
| native/d3d9.dll | 800d21a7a85ae7ef267d751d96634ddc7473a3a84443e72ebd8465a34a9f31b7 | built here |
| native/fossilize-replay.exe | 5fecdd0f81d5951d4e212784f1523ebb11ce0c86fe703d7728b6de8e74007b13 | built here |
| native/preload/dinput8.dll | 09f9fd4ef0c47bf6458cb61055f1a4bf841773bfccb314f85354d173cac26954 | built here |
| native/preload/version.dll | 002a84a58364fd9d1e68af4b53dd5b3a5e2a1bd49233000468cb910d77c1c094 | built here |
| native/preload/winmm.dll | ded3dcbd5fb4ffd5e91b1df5a7244e8de02ee0239b84455331c9c5bb3198d496 | built here |
| native/scskiller_ags.dll | 6e9be29b62547b0215ff69040194585373a8e6c7bf2fe3315fb714a7cb2ff9ec | built here |
| native/scskiller_warm.exe | dc998ddba737d0dfd1e497e9acd94cb4a2910fa87104c6d4e5dc0ab90dcb1dc5 | built here |
| native/segheap/scskiller_warm.exe | f8059930b0fbcaf69e7d336e1a21667891ea2631236a58273d85f42b76b50520 | built here |
| native/x86/d3d9.dll | 3bbce98f8cc56ae7c4c33da09c07a25388cbeeba0965d0af6fde4297266c3bdb | built here |
| native/amd_ags_x64.dll | 482b241ea855fdd59aaa7687c385ce4165b5340857e6a0e6d15ba27ecb65ee70 | AMD's, unchanged |
| zlib-ng2.dll | 454be2f3d10f804ace577198401431db5e95d0286b59589bc28a40085388e7c2 | SCSKiller 1.4.2's release, unchanged since 1.3.0 |
