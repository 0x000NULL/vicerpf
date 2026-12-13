// vicerpf_mods: the game opens the rebuilt archives of `vicerpf mod pack` in place of its own.
//
// Drop vicerpf_mods.dll into VIctory's mods folder (%LOCALAPPDATA%\victory\mods) and the rebuilt archives
// into rpf\ beside it, at their paths in the package: rpf\common.rpf, rpf\pack\story000\story000.rpf.
// When the game opens a file for reading and rpf\ holds one at the same path below the game folder, it
// is given that one: rebuilt archives, and rebuilt texture stores (rpf\data\ttdb\ui\ttdb_ui.ttpf). The
// whole path counts, as one store name is in several places (data\ttdb\ui\ttdb_ui.ttpf and
// pack\core_restofworld\data\ttdb\ui\ttdb_ui.ttpf). The game install is never written to.
//
// How: VIctory maps the title image (LdrRegisterDllNotification sees it), then resolves its imports and
// calls its entry point. A hook on the entry point runs once the imports are in place; it hooks the
// CreateFileW and CreateFile2 the title imports (VIctory's own, which its DirectStorage OpenFile goes
// through too). Log: vicerpf_mods.log beside the DLL, with every .rpf and .ttpf the game opens, and (the
// first 200,000) reads of the rebuilt files: their offsets show which entries the game used.
#include <windows.h>
#include <winternl.h>
#include <share.h>
#include <MinHook.h>
#include <algorithm>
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
std::wstring g_gameDir;
FILE* g_log = nullptr;
std::mutex g_lock;
std::vector<std::pair<std::wstring, std::wstring>> g_mods;  // (path below the game folder, rebuilt file)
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

// Every file under `dir` (recursively), keyed by its path from the rpf folder.
void findMods(const std::wstring& dir, const std::wstring& rel) {
    WIN32_FIND_DATAW fd;
    HANDLE h = FindFirstFileW((dir + kSep + L"*").c_str(), &fd);
    if (h == INVALID_HANDLE_VALUE) return;
    do {
        std::wstring n = fd.cFileName;
        if (n == L"." || n == L"..") continue;
        if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) {
            findMods(dir + kSep + n, rel + kSep + n);
        } else {
            g_mods.emplace_back(lower(rel + kSep + n), dir + kSep + n);
        }
    } while (FindNextFileW(h, &fd));
    FindClose(h);
}

std::wstring normParts(const wchar_t* path) {
    std::wstring p = lower(path), out;
    if (p.compare(0, 4, L"\\\\?\\") == 0 || p.compare(0, 4, L"\\??\\") == 0) p.erase(0, 4);
    size_t at = p.find(L':');
    at = at == std::wstring::npos ? 0 : at + 1;
    while (at < p.size()) {
        size_t end = p.find(kSep, at);
        if (end == std::wstring::npos) end = p.size();
        std::wstring part = p.substr(at, end - at);
        if (!part.empty() && part != L".") out += kSep + part;
        at = end + 1;
    }
    return out;
}

// `path` below the game folder, as the keys are: lowercase, a backslash before each part, "." parts left
// out. Layers give the title the game folder as a drive (G:\common.rpf, G:\.\data\ttdb\ui\ttdb_ui.ttpf)
// or open real host paths under the game folder (C:\Games\...\game\common.rpf).
std::wstring belowGame(const wchar_t* path) {
    std::wstring out = normParts(path);
    if (!g_gameDir.empty() && out.size() > g_gameDir.size() &&
        out.compare(0, g_gameDir.size(), g_gameDir) == 0 && out[g_gameDir.size()] == kSep) {
        out.erase(0, g_gameDir.size());
    }
    return out;
}

bool endsWith(const std::wstring& s, const wchar_t* tail) {
    size_t n = wcslen(tail);
    return s.size() >= n && s.compare(s.size() - n, n, tail) == 0;
}

// The rebuilt file for `path`, or null.
const wchar_t* modFor(const wchar_t* path, DWORD access) {
    if (!path) return nullptr;
    std::wstring p = belowGame(path);
    if ((endsWith(p, L".rpf") || endsWith(p, L".ttpf")) && g_seen.fetch_add(1) < 400) logf(L"open %s", path);
    if (access & (GENERIC_WRITE | GENERIC_ALL)) return nullptr;
    for (auto& m : g_mods) {
        if (p == m.first) {
            logf(L"  -> %s", m.second.c_str());
            return m.second.c_str();
        }
    }
    return nullptr;
}

using CreateW = HANDLE(WINAPI*)(LPCWSTR, DWORD, DWORD, LPSECURITY_ATTRIBUTES, DWORD, DWORD, HANDLE);
using Create2 = HANDLE(WINAPI*)(LPCWSTR, DWORD, DWORD, DWORD, void*);
using Read = BOOL(WINAPI*)(HANDLE, LPVOID, DWORD, LPDWORD, LPOVERLAPPED);
CreateW g_createW = nullptr;
Create2 g_create2 = nullptr;
Read g_read = nullptr;
using Close = BOOL(WINAPI*)(HANDLE);
Close g_close = nullptr;

// Handles of rebuilt files, for the read log: reads on them are logged (offset, length), so which
// entries of a rebuilt archive the game read can be told afterwards (vicerpf ls -l gives the offsets).
const int kMaxHandles = 64;
std::atomic<HANDLE> g_handles[kMaxHandles];
const wchar_t* g_handleMod[kMaxHandles];
std::atomic<int> g_nHandles{0};
std::atomic<int> g_reads{0};

void remember(HANDLE h, const wchar_t* mod) {
    if (!mod || h == INVALID_HANDLE_VALUE) return;
    std::lock_guard<std::mutex> lock(g_lock);
    int count = g_nHandles.load();
    for (int i = 0; i < count; i++) {
        HANDLE empty = nullptr;
        if (g_handleMod[i] == mod && g_handles[i].compare_exchange_strong(empty, h)) return;
    }
    if (count >= kMaxHandles) return;
    g_handleMod[count] = mod;
    g_handles[count].store(h);
    g_nHandles.store(count + 1);
}

BOOL WINAPI hkRead(HANDLE h, LPVOID buf, DWORD n, LPDWORD got, LPOVERLAPPED ov) {
    int count = g_nHandles.load();
    for (int i = 0; i < count; i++) {
        if (g_handles[i].load() != h) continue;
        if (g_reads.fetch_add(1) < 200000) {
            unsigned long long off = 0;
            if (ov) {
                off = (static_cast<unsigned long long>(ov->OffsetHigh) << 32) | ov->Offset;
            } else {
                LARGE_INTEGER zero{}, pos{};
                SetFilePointerEx(h, zero, &pos, FILE_CURRENT);
                off = static_cast<unsigned long long>(pos.QuadPart);
            }
            logf(L"read %s 0x%llX +0x%lX", g_handleMod[i], off, n);
        }
        break;
    }
    return g_read(h, buf, n, got, ov);
}

// a closed handle's value is reused for other files: forget it
BOOL WINAPI hkClose(HANDLE h) {
    int count = g_nHandles.load();
    for (int i = 0; i < count; i++) {
        HANDLE cur = h;
        g_handles[i].compare_exchange_strong(cur, nullptr);
    }
    return g_close(h);
}

// A rebuilt file listed at load that does not open now (removed or locked since, by an uninstall or a
// rebuild while the game runs): the game gets its own file, and the log says so.
bool fallBack(HANDLE h, const wchar_t* mod, const wchar_t* path) {
    if (!mod || h != INVALID_HANDLE_VALUE) return false;
    logf(L"  %s did not open (error %lu): the game's own %s is opened", mod, GetLastError(), path);
    return true;
}

HANDLE WINAPI hkCreateW(LPCWSTR path, DWORD access, DWORD share, LPSECURITY_ATTRIBUTES sa, DWORD disp, DWORD flags, HANDLE tmpl) {
    const wchar_t* mod = modFor(path, access);
    // rebuilt archives are shared for writing: vicerpf mod live writes same-size edits into them
    DWORD modShare = mod ? share | FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE : share;
    HANDLE h = g_createW(mod ? mod : path, access, modShare, sa, disp, flags, tmpl);
    if (fallBack(h, mod, path)) return g_createW(path, access, share, sa, disp, flags, tmpl);
    remember(h, mod);
    return h;
}

HANDLE WINAPI hkCreate2(LPCWSTR path, DWORD access, DWORD share, DWORD disp, void* params) {
    const wchar_t* mod = modFor(path, access);
    DWORD modShare = mod ? share | FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE : share;
    HANDLE h = g_create2(mod ? mod : path, access, modShare, disp, params);
    if (fallBack(h, mod, path)) return g_create2(path, access, share, disp, params);
    remember(h, mod);
    return h;
}

const uint8_t* rvaPtr(const uint8_t* hdr, size_t fileSize, DWORD rva, bool asFile) {
    if (!asFile) return hdr + rva;
    auto dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(hdr);
    if (fileSize < sizeof(IMAGE_DOS_HEADER) || dos->e_magic != IMAGE_DOS_SIGNATURE) return nullptr;
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS64*>(hdr + dos->e_lfanew);
    if (rva < nt->OptionalHeader.SizeOfHeaders) return rva < fileSize ? hdr + rva : nullptr;
    auto sec = IMAGE_FIRST_SECTION(nt);
    for (WORD i = 0; i < nt->FileHeader.NumberOfSections; i++) {
        DWORD va = sec[i].VirtualAddress;
        DWORD span = (std::max)(sec[i].Misc.VirtualSize, sec[i].SizeOfRawData);
        if (rva >= va && rva < va + span) {
            DWORD off = rva - va;
            if (off >= sec[i].SizeOfRawData) return nullptr;
            size_t fileOff = static_cast<size_t>(sec[i].PointerToRawData) + off;
            return fileOff < fileSize ? hdr + fileOff : nullptr;
        }
    }
    return nullptr;
}

// The RVA of the import table slot for `name` in the image at `hdr`, or 0.
DWORD importSlot(const uint8_t* hdr, size_t fileSize, bool asFile, const char* name) {
    auto dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(hdr);
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS64*>(hdr + dos->e_lfanew);
    auto& dir = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
    if (!dir.VirtualAddress) return 0;
    auto d = reinterpret_cast<const IMAGE_IMPORT_DESCRIPTOR*>(rvaPtr(hdr, fileSize, dir.VirtualAddress, asFile));
    if (!d) return 0;
    for (; d->Name; d++) {
        DWORD first = d->OriginalFirstThunk ? d->OriginalFirstThunk : d->FirstThunk;
        auto names = reinterpret_cast<const IMAGE_THUNK_DATA64*>(rvaPtr(hdr, fileSize, first, asFile));
        if (!names) continue;
        for (DWORD i = 0; names[i].u1.AddressOfData; i++) {
            if (IMAGE_SNAP_BY_ORDINAL64(names[i].u1.Ordinal)) continue;
            auto by = reinterpret_cast<const IMAGE_IMPORT_BY_NAME*>(rvaPtr(hdr, fileSize, static_cast<DWORD>(names[i].u1.AddressOfData), asFile));
            if (by && strcmp(reinterpret_cast<const char*>(by->Name), name) == 0) return d->FirstThunk + i * 8;
        }
    }
    return 0;
}

// Where the title's entry point and import slots are. VIctory maps a copy of the title with neither in
// its header (so mapping it runs nothing) and fills the slots itself; they are read from the original
// executable, the .exe on VIctory's command line. Without one (a plain image), from the image itself.
DWORD g_entryRva = 0, g_slotW = 0, g_slot2 = 0, g_sigRva = 0;

const uint8_t kSigCheck[] = {0x8A, 0x42, 0x08, 0xA8, 0x01, 0x0F, 0x94, 0xC2, 0xE9};

// The RVA of the only match of `pat` in the executable sections of the image mapped at `hdr`, or 0.
DWORD findCode(const uint8_t* hdr, const uint8_t* pat, size_t n) {
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS64*>(hdr + reinterpret_cast<const IMAGE_DOS_HEADER*>(hdr)->e_lfanew);
    auto sec = IMAGE_FIRST_SECTION(nt);
    DWORD found = 0, hits = 0;
    for (WORD i = 0; i < nt->FileHeader.NumberOfSections; i++) {
        if (!(sec[i].Characteristics & IMAGE_SCN_MEM_EXECUTE)) continue;
        DWORD len = (std::min)(sec[i].Misc.VirtualSize, sec[i].SizeOfRawData);
        const uint8_t* p = hdr + sec[i].VirtualAddress;
        for (DWORD j = 0; j + n <= len; j++)
            if (p[j] == pat[0] && memcmp(p + j, pat, n) == 0) { found = sec[i].VirtualAddress + j; hits++; }
    }
    return hits == 1 ? found : 0;
}

// The process's own command line, from its PEB: VIctory answers GetCommandLineW with the title's.
std::wstring processCommandLine() {
    auto peb = reinterpret_cast<PEB*>(NtCurrentTeb()->ProcessEnvironmentBlock);
    if (!peb || !peb->ProcessParameters) return GetCommandLineW();
    const UNICODE_STRING& s = peb->ProcessParameters->CommandLine;
    return std::wstring(s.Buffer, s.Length / sizeof(wchar_t));
}

// The command line's arguments: split on spaces outside double quotes, quotes dropped. Enough for paths
// (shell32's CommandLineToArgvW returns nothing when called during a DLL load notification).
std::vector<std::wstring> splitArgs(const std::wstring& line) {
    std::vector<std::wstring> out;
    std::wstring cur;
    bool quoted = false, any = false;
    for (wchar_t c : line) {
        if (c == L'"') { quoted = !quoted; any = true; }
        else if ((c == L' ' || c == L'\t') && !quoted) {
            if (any || !cur.empty()) out.push_back(cur);
            cur.clear();
            any = false;
        } else cur += c;
    }
    if (any || !cur.empty()) out.push_back(cur);
    return out;
}

void readLayout(const uint8_t* mapped) {
    std::wstring line = processCommandLine();
    logf(L"command line: %s", line.c_str());
    std::vector<std::wstring> args = splitArgs(line);
    const uint8_t* hdr = mapped;
    size_t fileSize = 0;
    bool asFile = false;
    HANDLE hFile = INVALID_HANDLE_VALUE, hMap = nullptr;
    const void* fileView = nullptr;
    // Read the original .exe via a plain MEM_MAPPED data view rather than LoadLibraryExW(LOAD_LIBRARY_AS_IMAGE_RESOURCE),
    // which briefly maps a second MEM_IMAGE view of the title that concurrent VirtualQuery mod scanners (e.g. LarpFPV)
    // can mistake for the live game image right before FreeLibrary unmaps it.
    for (size_t i = 1; i < args.size() && !fileView; i++) {
        const std::wstring& a = args[i];
        if (a.size() > 4 && _wcsicmp(a.c_str() + a.size() - 4, L".exe") == 0 && GetFileAttributesW(a.c_str()) != INVALID_FILE_ATTRIBUTES) {
            wchar_t full[MAX_PATH * 4] = {};
            DWORD n = GetFullPathNameW(a.c_str(), MAX_PATH * 4, full, nullptr);
            std::wstring exePath = (n > 0 && n < MAX_PATH * 4) ? std::wstring(full, n) : a;
            size_t slash = exePath.find_last_of(L"/\x5C");
            if (slash != std::wstring::npos) {
                g_gameDir = normParts(exePath.substr(0, slash).c_str());
                logf(L"game folder key: %s", g_gameDir.c_str());
            }
            hFile = g_createW ? g_createW(a.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING, 0, nullptr)
                              : CreateFileW(a.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING, 0, nullptr);
            LARGE_INTEGER sz{};
            if (hFile != INVALID_HANDLE_VALUE && GetFileSizeEx(hFile, &sz) && sz.QuadPart > 0x1000) {
                hMap = CreateFileMappingW(hFile, nullptr, PAGE_READONLY, 0, 0, nullptr);
                if (hMap) fileView = MapViewOfFile(hMap, FILE_MAP_READ, 0, 0, 0);
            }
            logf(L"original executable %s: %s", a.c_str(), fileView ? L"read (MEM_MAPPED)" : L"NOT read");
            if (fileView) {
                hdr = static_cast<const uint8_t*>(fileView);
                fileSize = static_cast<size_t>(sz.QuadPart);
                asFile = true;
            }
        }
    }
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS64*>(hdr + reinterpret_cast<const IMAGE_DOS_HEADER*>(hdr)->e_lfanew);
    g_entryRva = nt->OptionalHeader.AddressOfEntryPoint;
    g_slotW = importSlot(hdr, fileSize, asFile, "CreateFileW");
    g_slot2 = importSlot(hdr, fileSize, asFile, "CreateFile2");
    logf(L"entry RVA 0x%X, CreateFileW slot 0x%X, CreateFile2 slot 0x%X", g_entryRva, g_slotW, g_slot2);
    g_sigRva = findCode(mapped, kSigCheck, sizeof kSigCheck);
    if (!g_sigRva && asFile) {
        auto sec = IMAGE_FIRST_SECTION(nt);
        DWORD found = 0, hits = 0;
        for (WORD i = 0; i < nt->FileHeader.NumberOfSections; i++) {
            if (!(sec[i].Characteristics & IMAGE_SCN_MEM_EXECUTE)) continue;
            DWORD len = sec[i].SizeOfRawData;
            if (static_cast<size_t>(sec[i].PointerToRawData) + len > fileSize) continue;
            const uint8_t* p = hdr + sec[i].PointerToRawData;
            for (DWORD j = 0; j + sizeof kSigCheck <= len; j++)
                if (p[j] == kSigCheck[0] && memcmp(p + j, kSigCheck, sizeof kSigCheck) == 0) { found = sec[i].VirtualAddress + j; hits++; }
        }
        if (hits == 1) g_sigRva = found;
    }
    logf(L"archive signature switch RVA 0x%X", g_sigRva);
    if (fileView) UnmapViewOfFile(fileView);
    if (hMap) CloseHandle(hMap);
    if (hFile != INVALID_HANDLE_VALUE) CloseHandle(hFile);
}

// The archive signature check. Mounting an archive runs `check = !(device->flags & 1)` and, when set,
// fails the open unless chunk 6 verifies; a rebuilt archive keeps the old signature, so it never does.
// The bytes: mov al,[rdx+8]; test al,1; sete dl; jmp <open>. Patching sete dl to xor dl,dl skips the check.
void patchSignatureCheck(uint8_t* base) {
    if (!g_sigRva) {
        logf(L"archive signature switch not found: rebuilt archives will be refused");
        return;
    }
    uint8_t* at = base + g_sigRva;
    if (memcmp(at, kSigCheck, sizeof kSigCheck) != 0) {
        logf(L"archive signature switch: unexpected bytes, not patched");
        return;
    }
    DWORD old = 0;
    if (!VirtualProtect(at + 5, 3, PAGE_EXECUTE_READWRITE, &old)) {
        logf(L"archive signature switch: VirtualProtect failed (%lu)", GetLastError());
        return;
    }
    static const uint8_t xorDl[3] = {0x30, 0xD2, 0x90};  // xor dl,dl; nop
    memcpy(at + 5, xorDl, 3);
    VirtualProtect(at + 5, 3, old, &old);
    FlushInstructionCache(GetCurrentProcess(), at + 5, 3);
    logf(L"archive signature check off at %p", at);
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

// The function an import slot of the mapped image holds (filled by now), or null.
void* slotted(DWORD rva) {
    return rva ? *reinterpret_cast<void**>(g_base + rva) : nullptr;
}

void hookFiles() {
    if (g_filesHooked.exchange(true)) return;
    hook(slotted(g_slotW), reinterpret_cast<void*>(&hkCreateW), &g_createW, L"CreateFileW");
    hook(slotted(g_slot2), reinterpret_cast<void*>(&hkCreate2), &g_create2, L"CreateFile2");
    // VIctory reads archives (DirectStorage included) with ReadFile at explicit offsets
    if (!g_mods.empty()) {
        HMODULE kb = GetModuleHandleW(L"kernelbase.dll");
        hook(reinterpret_cast<void*>(GetProcAddress(kb, "ReadFile")), reinterpret_cast<void*>(&hkRead), &g_read, L"ReadFile");
        hook(reinterpret_cast<void*>(GetProcAddress(kb, "CloseHandle")), reinterpret_cast<void*>(&hkClose), &g_close, L"CloseHandle");
    }
}

// The title's entry point: its imports are bound by now.
void* hkEntry(void* a, void* b, void* c, void* d) {
    hookFiles();
    return g_entry(a, b, c, d);
}

// bound: the title's imports are bound already (a PC build), so the files are hooked now, not at its entry point.
void install(uint8_t* base, bool bound = false) {
    g_base = base;
    logf(L"game image at %p", base);
    readLayout(base);
    if (!g_entryRva) {
        logf(L"no entry point found: nothing hooked");
        return;
    }
    patchSignatureCheck(base);
    if (MH_Initialize() != MH_OK) {
        logf(L"MinHook did not start");
        return;
    }
    if (bound) return hookFiles();
    void* entry = base + g_entryRva;
    MH_STATUS st = MH_CreateHook(entry, reinterpret_cast<void*>(&hkEntry), reinterpret_cast<void**>(&g_entry));
    if (st == MH_OK) st = MH_EnableHook(entry);
    logf(L"entry point at %p: %S", entry, MH_StatusToString(st));
}

struct UNICODE_STR { USHORT Length, MaximumLength; PWSTR Buffer; };
struct NotifyData { ULONG Flags; const UNICODE_STR* FullDllName; const UNICODE_STR* BaseDllName; PVOID DllBase; ULONG SizeOfImage; };
using Callback = VOID(CALLBACK*)(ULONG reason, const NotifyData* data, PVOID ctx);
using Register = LONG(NTAPI*)(ULONG flags, Callback cb, PVOID ctx, PVOID* cookie);
std::atomic<bool> g_done{false};

// The layers map a patched copy of the title through the Windows loader as <layer>-image-<hash>.dll
// (VIctory and its forks such as foxhound; darner; larp and its forks such as VODKA, GIMZZY's and Nerr), with
// its entry point and imports cleared, and call it themselves once they have bound its imports. Layers rename
// the copy, so the title is also known by its CodeView record: game_<platform>_master.pdb.
const wchar_t* const kImagePrefixes[] = {L"victory-image-", L"darner-image-", L"larp-image-"};

bool namesGamePdbBody(const uint8_t* base, size_t size) {
    auto dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(base);
    if (size < sizeof(IMAGE_DOS_HEADER) || dos->e_magic != IMAGE_DOS_SIGNATURE || dos->e_lfanew <= 0 || size_t(dos->e_lfanew) + sizeof(IMAGE_NT_HEADERS64) > size) return false;
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS64*>(base + dos->e_lfanew);
    auto& dir = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_DEBUG];
    if (!dir.VirtualAddress || uint64_t(dir.VirtualAddress) + dir.Size > size) return false;
    auto e = reinterpret_cast<const IMAGE_DEBUG_DIRECTORY*>(base + dir.VirtualAddress);
    for (DWORD i = 0; i < dir.Size / sizeof(IMAGE_DEBUG_DIRECTORY); i++, e++) {
        DWORD rva = e->AddressOfRawData, n = e->SizeOfData;
        if (e->Type != IMAGE_DEBUG_TYPE_CODEVIEW || !rva || n <= 24 || uint64_t(rva) + n > size || memcmp(base + rva, "RSDS", 4) != 0) continue;
        auto path = reinterpret_cast<const char*>(base + rva + 24);
        size_t len = strnlen(path, n - 24), at = len;
        while (at && path[at - 1] != '\\' && path[at - 1] != '/') at--;
        size_t fl = len - at;
        if (fl > 16 && _strnicmp(path + at, "game_", 5) == 0 && _stricmp(path + len - 11, "_master.pdb") == 0) return true;
    }
    return false;
}

bool namesGamePdb(const uint8_t* base, size_t size) {
#ifdef _MSC_VER
    __try {
        return namesGamePdbBody(base, size);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
#else
    return namesGamePdbBody(base, size);
#endif
}

VOID CALLBACK onDll(ULONG reason, const NotifyData* d, PVOID) {
    if (reason != 1 || g_done || !d->BaseDllName || !d->BaseDllName->Buffer || d->SizeOfImage < (64u << 20)) return;  // 1: loaded
    size_t len = d->BaseDllName->Length / sizeof(wchar_t);
    bool title = namesGamePdb(static_cast<const uint8_t*>(d->DllBase), d->SizeOfImage);
    for (const wchar_t* p : kImagePrefixes)
        title = title || (len >= wcslen(p) && _wcsnicmp(d->BaseDllName->Buffer, p, wcslen(p)) == 0);
    if (!title || g_done.exchange(true)) return;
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
    logf(L"vicerpf_mods: %zu rebuilt files under %s", g_mods.size(), (g_dir + kSep + L"rpf").c_str());
    for (auto& m : g_mods) logf(L"  %s", m.first.c_str());
    // A PC build: the title is this process's own exe, mapped and bound before any mod loads (an ASI loader's
    // proxy DLL loads this one before the entry point runs). shortcut: untested until a PC build exists.
    auto exe = reinterpret_cast<uint8_t*>(GetModuleHandleW(nullptr));
    auto exeNt = reinterpret_cast<const IMAGE_NT_HEADERS64*>(exe + reinterpret_cast<const IMAGE_DOS_HEADER*>(exe)->e_lfanew);
    if (namesGamePdb(exe, exeNt->OptionalHeader.SizeOfImage) && !g_done.exchange(true)) {
        logf(L"the game is this process's own executable (a PC build)");
        install(exe, true);
        return TRUE;
    }
    // The layers load mods before they map the title image
    auto reg = reinterpret_cast<Register>(GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "LdrRegisterDllNotification"));
    PVOID cookie = nullptr;
    LONG s = reg ? reg(0, onDll, nullptr, &cookie) : -1;
    logf(L"loader notification: %s", s == 0 ? L"registered" : L"FAILED");
    return TRUE;
}
