// vicerpf_mods: the game opens the rebuilt archives of `vicerpf mod pack` in place of its own.
//
// Drop vicerpf_mods.dll into VIctory's mods folder (%LOCALAPPDATA%\victory\mods) and the rebuilt archives
// into rpf\ beside it, at their paths in the package: rpf\common.rpf, rpf\pack\story000\story000.rpf.
// When the game opens an archive for reading and rpf\ holds one at the same path, it is given that one.
// The game install is never written to.
//
// How: VIctory maps the title image (LdrRegisterDllNotification sees it), then resolves its imports and
// calls its entry point. A hook on the entry point runs once the imports are in place; it hooks the
// CreateFileW and CreateFile2 the title imports (VIctory's own, which its DirectStorage OpenFile goes
// through too). Log: vicerpf_mods.log beside the DLL, with every .rpf the game opens.
#include <windows.h>
#include <MinHook.h>
#include <atomic>
#include <cstdio>
#include <cstdint>
#include <cstring>
#include <cwctype>
#include <mutex>
#include <string>
#include <utility>
#include <vector>

namespace {

std::wstring g_dir;
FILE* g_log = nullptr;
std::mutex g_lock;
std::vector<std::pair<std::wstring, std::wstring>> g_mods;  // (path the game's ends with, rebuilt archive)
std::atomic<int> g_seen{0};

void logf(const wchar_t* fmt, ...) {
    if (!g_log) return;
    std::lock_guard<std::mutex> lock(g_lock);
    va_list ap;
    va_start(ap, fmt);
    vfwprintf(g_log, fmt, ap);
    va_end(ap);
    fputwc(L'\n', g_log);
    fflush(g_log);
}

const wchar_t kSep = static_cast<wchar_t>(0x5C);  // backslash

std::wstring lower(std::wstring s) {
    for (auto& c : s) c = c == L'/' ? kSep : static_cast<wchar_t>(towlower(c));
    return s;
}

// Every .rpf under `dir` (recursively), keyed by its path from the rpf folder.
void findMods(const std::wstring& dir, const std::wstring& rel) {
    WIN32_FIND_DATAW fd;
    HANDLE h = FindFirstFileW((dir + kSep + L"*").c_str(), &fd);
    if (h == INVALID_HANDLE_VALUE) return;
    do {
        std::wstring n = fd.cFileName;
        if (n == L"." || n == L"..") continue;
        if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) {
            findMods(dir + kSep + n, rel + kSep + n);
        } else if (n.size() > 4 && lower(n.substr(n.size() - 4)) == L".rpf") {
            g_mods.emplace_back(lower(rel + kSep + n), dir + kSep + n);
        }
    } while (FindNextFileW(h, &fd));
    FindClose(h);
}

// The rebuilt archive for `path`, or null.
const wchar_t* modFor(const wchar_t* path, DWORD access) {
    if (!path) return nullptr;
    std::wstring p = lower(path);
    if (p.size() <= 4 || p.compare(p.size() - 4, 4, L".rpf") != 0) return nullptr;
    if (g_seen.fetch_add(1) < 400) logf(L"open %s", path);
    if (access & (GENERIC_WRITE | GENERIC_ALL)) return nullptr;
    for (auto& m : g_mods) {
        const std::wstring& key = m.first;
        if (p.size() >= key.size() && p.compare(p.size() - key.size(), key.size(), key) == 0) {
            logf(L"  -> %s", m.second.c_str());
            return m.second.c_str();
        }
    }
    return nullptr;
}

using CreateW = HANDLE(WINAPI*)(LPCWSTR, DWORD, DWORD, LPSECURITY_ATTRIBUTES, DWORD, DWORD, HANDLE);
using Create2 = HANDLE(WINAPI*)(LPCWSTR, DWORD, DWORD, DWORD, void*);
CreateW g_createW = nullptr;
Create2 g_create2 = nullptr;

HANDLE WINAPI hkCreateW(LPCWSTR path, DWORD access, DWORD share, LPSECURITY_ATTRIBUTES sa, DWORD disp, DWORD flags, HANDLE tmpl) {
    const wchar_t* mod = modFor(path, access);
    return g_createW(mod ? mod : path, access, share, sa, disp, flags, tmpl);
}

HANDLE WINAPI hkCreate2(LPCWSTR path, DWORD access, DWORD share, DWORD disp, void* params) {
    const wchar_t* mod = modFor(path, access);
    return g_create2(mod ? mod : path, access, share, disp, params);
}

// The function the image's import table holds for `name` (resolved by now), or null.
void* imported(uint8_t* base, const char* name) {
    auto dos = reinterpret_cast<IMAGE_DOS_HEADER*>(base);
    auto nt = reinterpret_cast<IMAGE_NT_HEADERS64*>(base + dos->e_lfanew);
    auto& dir = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
    if (!dir.VirtualAddress) return nullptr;
    for (auto d = reinterpret_cast<IMAGE_IMPORT_DESCRIPTOR*>(base + dir.VirtualAddress); d->Name; d++) {
        DWORD first = d->OriginalFirstThunk ? d->OriginalFirstThunk : d->FirstThunk;
        auto names = reinterpret_cast<IMAGE_THUNK_DATA64*>(base + first);
        auto iat = reinterpret_cast<IMAGE_THUNK_DATA64*>(base + d->FirstThunk);
        for (; names->u1.AddressOfData; names++, iat++) {
            if (IMAGE_SNAP_BY_ORDINAL64(names->u1.Ordinal)) continue;
            auto by = reinterpret_cast<IMAGE_IMPORT_BY_NAME*>(base + names->u1.AddressOfData);
            if (strcmp(reinterpret_cast<const char*>(by->Name), name) == 0) return reinterpret_cast<void*>(iat->u1.Function);
        }
    }
    return nullptr;
}

template <typename F>
void hook(void* target, void* detour, F* orig, const wchar_t* what) {
    if (!target) {
        logf(L"%s: not imported", what);
        return;
    }
    MH_STATUS st = MH_CreateHook(target, detour, reinterpret_cast<void**>(orig));
    if (st == MH_OK) st = MH_EnableHook(target);
    logf(L"%s at %p: %S", what, target, MH_StatusToString(st));
}

uint8_t* g_base = nullptr;
using Entry = void* (*)(void*, void*, void*, void*);
Entry g_entry = nullptr;
std::atomic<bool> g_filesHooked{false};

void hookFiles() {
    if (g_filesHooked.exchange(true)) return;
    hook(imported(g_base, "CreateFileW"), reinterpret_cast<void*>(&hkCreateW), &g_createW, L"CreateFileW");
    hook(imported(g_base, "CreateFile2"), reinterpret_cast<void*>(&hkCreate2), &g_create2, L"CreateFile2");
}

// The title's entry point: its imports are resolved by now.
void* hkEntry(void* a, void* b, void* c, void* d) {
    hookFiles();
    return g_entry(a, b, c, d);
}

void install(uint8_t* base) {
    g_base = base;
    logf(L"game image at %p", base);
    if (MH_Initialize() != MH_OK) {
        logf(L"MinHook did not start");
        return;
    }
    auto nt = reinterpret_cast<IMAGE_NT_HEADERS64*>(base + reinterpret_cast<IMAGE_DOS_HEADER*>(base)->e_lfanew);
    void* entry = base + nt->OptionalHeader.AddressOfEntryPoint;
    MH_STATUS st = MH_CreateHook(entry, reinterpret_cast<void*>(&hkEntry), reinterpret_cast<void**>(&g_entry));
    if (st == MH_OK) st = MH_EnableHook(entry);
    logf(L"entry point at %p: %S", entry, MH_StatusToString(st));
}

struct UNICODE_STR { USHORT Length, MaximumLength; PWSTR Buffer; };
struct NotifyData { ULONG Flags; const UNICODE_STR* FullDllName; const UNICODE_STR* BaseDllName; PVOID DllBase; ULONG SizeOfImage; };
using Callback = VOID(CALLBACK*)(ULONG reason, const NotifyData* data, PVOID ctx);
using Register = LONG(NTAPI*)(ULONG flags, Callback cb, PVOID ctx, PVOID* cookie);
std::atomic<bool> g_done{false};

VOID CALLBACK onDll(ULONG reason, const NotifyData* d, PVOID) {
    if (reason != 1 || g_done || !d->BaseDllName || !d->BaseDllName->Buffer) return;  // 1: loaded
    size_t len = d->BaseDllName->Length / sizeof(wchar_t);
    if (len < 14 || _wcsnicmp(d->BaseDllName->Buffer, L"victory-image-", 14) != 0 || d->SizeOfImage < (64u << 20)) return;
    if (g_done.exchange(true)) return;
    install(static_cast<uint8_t*>(d->DllBase));
}

}  // namespace

BOOL WINAPI DllMain(HINSTANCE inst, DWORD reason, void*) {
    if (reason != DLL_PROCESS_ATTACH) return TRUE;
    DisableThreadLibraryCalls(inst);
    wchar_t path[MAX_PATH];
    GetModuleFileNameW(inst, path, MAX_PATH);
    g_dir = path;
    g_dir.resize(g_dir.find_last_of(L"/\x5C"));
    g_log = _wfsopen((g_dir + kSep + L"vicerpf_mods.log").c_str(), L"w, ccs=UTF-8", _SH_DENYNO);
    findMods(g_dir + kSep + L"rpf", L"");
    logf(L"vicerpf_mods: %zu rebuilt archives under %s", g_mods.size(), (g_dir + kSep + L"rpf").c_str());
    for (auto& m : g_mods) logf(L"  %s", m.first.c_str());
    // VIctory loads mods before it maps the title image
    auto reg = reinterpret_cast<Register>(GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "LdrRegisterDllNotification"));
    PVOID cookie = nullptr;
    LONG s = reg ? reg(0, onDll, nullptr, &cookie) : -1;
    logf(L"loader notification: %s", s == 0 ? L"registered" : L"FAILED");
    return TRUE;
}
