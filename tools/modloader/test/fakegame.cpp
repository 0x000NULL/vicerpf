// A stand-in for the title image: named victory-image-test.dll, over 64 MB of image (a large zeroed
// array), CreateFileW in its import table, and an entry point the loader calls after imports are bound.
#include <windows.h>

static char g_big[65 << 20];  // .bss: image size, not file size

extern "C" __declspec(dllexport) HANDLE openIt(const wchar_t* path) {
    g_big[0] = 1;
    return CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, nullptr, OPEN_EXISTING, 0, nullptr);
}

BOOL WINAPI DllMain(HINSTANCE, DWORD, void*) { return TRUE; }
