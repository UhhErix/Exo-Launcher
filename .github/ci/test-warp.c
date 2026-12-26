// CI only. Load the pinned WARP runtime before Rune creates a DX12 device.
#include <windows.h>

static void __cdecl load_warp(void) {
    WCHAR path[MAX_PATH];
    DWORD n = GetEnvironmentVariableW(L"EXO_TEST_WARP", path, MAX_PATH);
    if (!n || n >= MAX_PATH ||
        !LoadLibraryExW(path, NULL, LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR)) {
        ExitProcess(126);
    }
}

#pragma section(".CRT$XCU", read)
__declspec(allocate(".CRT$XCU")) void (__cdecl *setup_warp)(void) = load_warp;
