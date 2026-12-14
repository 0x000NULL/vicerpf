// A stand-in for the title image: named victory-image-test.dll, over 64 MB of image (a large zeroed
// array), CreateFileW in its import table, and an entry point the loader calls after imports are bound.
#include <windows.h>

static volatile char g_big[65 << 20];  // .bss: image size, not file size

extern "C" __declspec(dllexport) HANDLE openIt(const wchar_t* path) {
    g_big[0] = 1;
    return CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, nullptr, OPEN_EXISTING, 0, nullptr);
}

// The game's archive signature switch (mov al,[rdx+8]; test al,1; sete dl; jmp), in executable memory,
// for the loader to find and patch; sigSwitch() reports whether it was patched.
#ifdef _MSC_VER
#pragma section(".text$vrpf", read, execute)
extern "C" __declspec(allocate(".text$vrpf")) const unsigned char g_sig[] = {0x8A, 0x42, 0x08, 0xA8, 0x01, 0x0F, 0x94, 0xC2, 0xE9, 0, 0, 0, 0};
#else
extern "C" __attribute__((section(".text"), used)) const unsigned char g_sig[] = {0x8A, 0x42, 0x08, 0xA8, 0x01, 0x0F, 0x94, 0xC2, 0xE9, 0, 0, 0, 0};
#endif

extern "C" __declspec(dllexport) const unsigned char* sigSwitch() { return g_sig; }

BOOL WINAPI DllMain(HINSTANCE, DWORD, void*) { return TRUE; }
