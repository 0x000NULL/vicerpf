// Checks vicerpf_mods.dll without the game: loads it from a folder with rpf\common.rpf and a rebuilt
// store rpf\data\ttdb\ui\x.ttpf, then the stand-in title image, whose CreateFileW of a path below its
// game folder (<folder>\game, the current folder: VIctory gives the title its folder as a drive, G:\)
// must open the rebuilt copy instead, and of a store of the same name elsewhere (pack\p\...) its own.
// Usage: harness.exe <folder with vicerpf_mods.dll and victory-image-test.dll> [image file name] [<folder>\game\title.exe]
// The image name is the layer's: victory-image-test.dll (default), larp-image-test.dll, darner-image-test.dll.
// With the third argument the harness copies the stand-in there as the original executable (the loader takes it
// from this process's command line) and also opens the files by their full paths, as Larp and VODKA do.
#include <windows.h>
#include <cstdio>
#include <string>

static const std::wstring sep(1, static_cast<wchar_t>(0x5C));

// `path` (folders made as needed) holding `text`.
static bool put(const std::wstring& path, const char* text) {
    for (size_t at = path.find(sep); at != std::wstring::npos; at = path.find(sep, at + 1)) CreateDirectoryW(path.substr(0, at).c_str(), nullptr);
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
    std::wstring store = L"data" + sep + L"ttdb" + sep + L"ui" + sep + L"x.ttpf";
    put(dir + sep + L"rpf" + sep + L"common.rpf", "MOD");
    put(dir + sep + L"rpf" + sep + store, "STORE");
    put(dir + sep + L"game" + sep + L"common.rpf", "ORIG");
    put(dir + sep + L"game" + sep + L"other.rpf", "OTHER");
    put(dir + sep + L"game" + sep + store, "GAMESTORE");
    put(dir + sep + L"game" + sep + L"pack" + sep + L"p" + sep + store, "PACKSTORE");
    put(dir + sep + L"rpf" + sep + L"gone.rpf", "GONE");
    put(dir + sep + L"game" + sep + L"gone.rpf", "GAMEGONE");
    std::wstring image = dir + sep + (argc > 2 ? argv[2] : L"victory-image-test.dll");
    const wchar_t* exe = argc > 3 ? argv[3] : nullptr;
    if (exe && !CopyFileW(image.c_str(), exe, FALSE)) { printf("FAIL: could not copy the stand-in to the original executable's path\n"); return 1; }
    if (!LoadLibraryW((dir + sep + L"vicerpf_mods.dll").c_str())) { printf("FAIL: vicerpf_mods.dll did not load\n"); return 1; }
    // listed at load, removed before the game opens it (an uninstall while the game runs)
    DeleteFileW((dir + sep + L"rpf" + sep + L"gone.rpf").c_str());
    HMODULE game = LoadLibraryW(image.c_str());
    if (!game) { printf("FAIL: the stand-in image did not load\n"); return 1; }
    using Open = HANDLE (*)(const wchar_t*);
    auto open = reinterpret_cast<Open>(GetProcAddress(game, "openIt"));
    SetCurrentDirectoryW((dir + sep + L"game").c_str());
    wchar_t cwd[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH, cwd);
    std::wstring gameDir(cwd);
    std::wstring drive(cwd, 2);  // "C:": "C:common.rpf" is common.rpf in the current folder, as VIctory's G:\common.rpf
    std::string a = first(open(L"common.rpf"));
    std::string d = first(open((drive + L"common.rpf").c_str()));
    std::string b = first(open(L"other.rpf"));
    std::string s = first(open((L"." + sep + store).c_str()));
    std::string p = first(open((L"pack" + sep + L"p" + sep + store).c_str()));
    std::string g = first(open(L"gone.rpf"));
    // full host paths (C:\...\game\common.rpf, \\?\C:\...\game\...): the loader knows the game folder from the original executable
    std::string ha, hs, hp;
    if (exe) {
        ha = first(open((gameDir + sep + L"common.rpf").c_str()));
        hs = first(open((L"\\\\?\\" + gameDir + sep + store).c_str()));
        hp = first(open((gameDir + sep + L"pack" + sep + L"p" + sep + store).c_str()));
    }
    bool hostOk = !exe || (ha == "MOD" && hs == "STORE" && hp == "PACKSTORE");
    using Sig = const unsigned char* (*)();
    const unsigned char* sig = reinterpret_cast<Sig>(GetProcAddress(game, "sigSwitch"))();
    bool patched = sig[5] == 0x30 && sig[6] == 0xD2 && sig[7] == 0x90;  // sete dl -> xor dl,dl; nop
    bool ok = a == "MOD" && d == "MOD" && b == "OTHER" && s == "STORE" && p == "PACKSTORE" && g == "GAMEGONE" && patched && hostOk;
    printf("%s: common.rpf read %s (with a drive %s), other.rpf read %s, the store read %s, the pack's store of that name read %s, a rebuilt file removed after load read %s, signature check %s",
           ok ? "PASS" : "FAIL", a.c_str(), d.c_str(), b.c_str(), s.c_str(), p.c_str(), g.c_str(), patched ? "off" : "on");
    if (exe) printf("; by full path: common.rpf read %s, the store (\\\\?\\) read %s, the pack's store read %s", ha.c_str(), hs.c_str(), hp.c_str());
    printf("\n");
    return ok ? 0 : 1;
}
