// Checks vicerpf_mods.dll without the game: loads it from a folder with rpf\common.rpf, then the stand-in
// title image, whose CreateFileW of <game>\common.rpf must open the rebuilt copy instead.
// Usage: harness.exe <folder with vicerpf_mods.dll and victory-image-test.dll>
#include <windows.h>
#include <cstdio>
#include <string>

static bool put(const std::wstring& path, const char* text) {
    HANDLE h = CreateFileW(path.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, 0, nullptr);
    if (h == INVALID_HANDLE_VALUE) return false;
    DWORD n = 0;
    WriteFile(h, text, static_cast<DWORD>(strlen(text)), &n, nullptr);
    CloseHandle(h);
    return true;
}

static std::string first(HANDLE h) {
    char buf[16] = {};
    DWORD n = 0;
    ReadFile(h, buf, 15, &n, nullptr);
    CloseHandle(h);
    return std::string(buf, n);
}

int wmain(int argc, wchar_t** argv) {
    if (argc < 2) return 2;
    std::wstring dir = argv[1];
    std::wstring sep(1, static_cast<wchar_t>(0x5C));
    CreateDirectoryW((dir + sep + L"rpf").c_str(), nullptr);
    CreateDirectoryW((dir + sep + L"game").c_str(), nullptr);
    put(dir + sep + L"rpf" + sep + L"common.rpf", "MOD");
    put(dir + sep + L"game" + sep + L"common.rpf", "ORIG");
    put(dir + sep + L"game" + sep + L"other.rpf", "OTHER");
    if (!LoadLibraryW((dir + sep + L"vicerpf_mods.dll").c_str())) { printf("FAIL: vicerpf_mods.dll did not load\n"); return 1; }
    HMODULE game = LoadLibraryW((dir + sep + L"victory-image-test.dll").c_str());
    if (!game) { printf("FAIL: the stand-in image did not load\n"); return 1; }
    using Open = HANDLE (*)(const wchar_t*);
    auto open = reinterpret_cast<Open>(GetProcAddress(game, "openIt"));
    std::string a = first(open((dir + sep + L"game" + sep + L"common.rpf").c_str()));
    std::string b = first(open((dir + sep + L"game" + sep + L"other.rpf").c_str()));
    using Sig = const unsigned char* (*)();
    const unsigned char* sig = reinterpret_cast<Sig>(GetProcAddress(game, "sigSwitch"))();
    bool patched = sig[5] == 0x30 && sig[6] == 0xD2 && sig[7] == 0x90;  // sete dl -> xor dl,dl; nop
    bool ok = a == "MOD" && b == "OTHER" && patched;
    printf("%s: common.rpf read %s, other.rpf read %s, signature check %s\n", ok ? "PASS" : "FAIL", a.c_str(),
           b.c_str(), patched ? "off" : "on");
    return ok ? 0 : 1;
}
