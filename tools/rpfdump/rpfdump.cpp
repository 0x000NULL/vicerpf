// rpfdump: a one-run diagnostic for VIctory's mods folder. It dumps the RPF9 header + table of
// contents of each archive as the game holds it in memory, so the TOC layout can be decoded
// offline. On disk, section A (0x40..0x60) is the same in every archive and holds none of the
// chunk ids the parser looks for, so the game must see other bytes than the file has.
//
// Hooks (Xbox Series 1.0.2.1, game_scarlett_master.exe), installed the moment VIctory maps the
// title image (LdrRegisterDllNotification), before any title code runs:
//   +0x1FB2600  header+TOC reader: after it returns, its output buffer
//   +0x87AF70   TOC layout parser: on entry, the buffer it parses
// Fallback: scans of the process for RPF9 headers 1, 2 and 4 minutes after the image loads.
// Output: <dll folder>\rpfdump\*.bin and rpfdump.log. Nothing is ever written to the game.
#include <windows.h>
#include <intrin.h>
#include <MinHook.h>
#include <atomic>
#include <cstdio>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <set>
#include <string>

namespace {

std::wstring g_dir;
FILE* g_log = nullptr;
std::mutex g_lock;
std::atomic<int> g_seq{0};
uint8_t* g_base = nullptr;
std::set<std::string> g_seen;  // (where, header id, first TOC bytes) already dumped

const uint8_t kDiskA[8] = {0x5f, 0x08, 0xda, 0xab, 0xec, 0xbd, 0xd4, 0x02};  // section A as on disk

void logf(const char* fmt, ...) {
    if (!g_log) return;
    va_list ap;
    va_start(ap, fmt);
    vfprintf(g_log, fmt, ap);
    va_end(ap);
    fputc('\n', g_log);
    fflush(g_log);
}

bool readable(const void* p, size_t n) {
    MEMORY_BASIC_INFORMATION mbi;
    auto a = static_cast<const uint8_t*>(p);
    while (n) {
        if (!VirtualQuery(a, &mbi, sizeof mbi) || mbi.State != MEM_COMMIT ||
            (mbi.Protect & (PAGE_NOACCESS | PAGE_GUARD)))
            return false;
        size_t left = static_cast<const uint8_t*>(mbi.BaseAddress) + mbi.RegionSize - a;
        if (left >= n) return true;
        a += left, n -= left;
    }
    return true;
}

// Dumps the buffer of one archive: header (0x40) and TOC up to the header's +4 size, capped.
void dump(const char* where, const uint8_t* buf, uintptr_t caller) {
    if (!buf || !readable(buf, 0x40) || memcmp(buf, "9FPR", 4) != 0) {
        logf("%s: buffer %p is no RPF9 header (caller game+0x%llX)", where, buf, (unsigned long long)caller);
        return;
    }
    uint32_t size = *reinterpret_cast<const uint32_t*>(buf + 4);
    if (size < 0x40 || size > (64u << 20)) size = 0x40;
    if (!readable(buf, size)) size = 0x40;
    uint64_t id = *reinterpret_cast<const uint64_t*>(buf + 0x10);
    bool sameAsDisk = size >= 0x48 && memcmp(buf + 0x40, kDiskA, 8) == 0;
    char key[96];
    snprintf(key, sizeof key, "%s-%016llx-%02x%02x%02x%02x", where, (unsigned long long)id,
             buf[0x40], buf[0x41], buf[0x42], buf[0x43]);
    std::lock_guard<std::mutex> lock(g_lock);
    if (!g_seen.insert(key).second) return;
    int n = g_seq++;
    wchar_t path[MAX_PATH];
    swprintf(path, MAX_PATH, L"%s\\rpfdump\\%03d_%S_%016llx.bin", g_dir.c_str(), n, where, (unsigned long long)id);
    if (FILE* f = _wfopen(path, L"wb")) {
        fwrite(buf, 1, size, f);
        fclose(f);
    }
    logf("#%03d %s: id %016llx size 0x%X caller game+0x%llX section A %s", n, where, (unsigned long long)id, size,
         (unsigned long long)caller, sameAsDisk ? "AS ON DISK" : "DIFFERS FROM DISK (decoded?)");
}

uintptr_t rva(void* ret) { return reinterpret_cast<uint8_t*>(ret) - g_base; }

// bool reader(void** out, void** trailer, int mode, void* given, device, handle, offset, header16)
using Reader = uint64_t (*)(void**, void**, uint64_t, void*, uint64_t, uint64_t, uint64_t, uint64_t);
Reader g_reader = nullptr;
uint64_t hkReader(void** out, void** trailer, uint64_t mode, void* given, uint64_t a5, uint64_t a6, uint64_t a7,
                  uint64_t a8) {
    uint64_t r = g_reader(out, trailer, mode, given, a5, a6, a7, a8);
    __try {
        if (static_cast<uint8_t>(r) && out) dump("reader", static_cast<uint8_t*>(*out), rva(_ReturnAddress()));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        logf("reader: fault while dumping");
    }
    return r;
}

// void layout(struct* toc, uint8_t* buffer)
using Layout = void (*)(void*, uint8_t*);
Layout g_layout = nullptr;
void hkLayout(void* toc, uint8_t* buf) {
    __try {
        dump("layout", buf, rva(_ReturnAddress()));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        logf("layout: fault while dumping");
    }
    g_layout(toc, buf);
}

// Fallback: every committed private RW page, 16-byte aligned "9FPR" with this build's constants.
void scan(int pass) {
    logf("scan %d: start", pass);
    size_t found = 0, bytes = 0;
    MEMORY_BASIC_INFORMATION mbi;
    for (uint8_t* a = nullptr; VirtualQuery(a, &mbi, sizeof mbi); a = static_cast<uint8_t*>(mbi.BaseAddress) + mbi.RegionSize) {
        if (mbi.State != MEM_COMMIT || mbi.Type != MEM_PRIVATE || mbi.Protect != PAGE_READWRITE) continue;
        auto p = static_cast<const uint8_t*>(mbi.BaseAddress);
        bytes += mbi.RegionSize;
        __try {
            for (size_t i = 0; i + 0x40 <= mbi.RegionSize; i += 16) {
                if (*reinterpret_cast<const uint32_t*>(p + i) != 0x52504639) continue;  // "9FPR"
                if (*reinterpret_cast<const uint32_t*>(p + i + 0x18) != 0x00047A00 ||
                    *reinterpret_cast<const uint32_t*>(p + i + 0x1C) != 0x150)
                    continue;
                found++;
                dump("scan", p + i, 0);
            }
        } __except (EXCEPTION_EXECUTE_HANDLER) {
        }
    }
    logf("scan %d: %zu headers in %zu MB", pass, found, bytes >> 20);
}

DWORD WINAPI scanner(void*) {
    const DWORD at[] = {60000, 60000, 120000};
    for (int i = 0; i < 3; i++) {
        Sleep(at[i]);
        scan(i + 1);
    }
    logf("done: send the rpfdump folder back");
    return 0;
}

bool hookAt(uint32_t off, const uint8_t* expect, size_t n, void* detour, void** orig, const char* name) {
    uint8_t* target = g_base + off;
    if (memcmp(target, expect, n) != 0) {
        logf("%s: unexpected bytes at game+0x%X, not hooked (other build?)", name, off);
        return false;
    }
    MH_STATUS st = MH_CreateHook(target, detour, orig);
    if (st == MH_OK) st = MH_EnableHook(target);
    logf("%s at game+0x%X: %s", name, off, MH_StatusToString(st));
    return st == MH_OK;
}

void install(uint8_t* base) {
    g_base = base;
    logf("game image at %p", base);
    MH_STATUS st = MH_Initialize();
    if (st != MH_OK) {
        logf("MinHook did not start: %s", MH_StatusToString(st));
        return;
    }
    static const uint8_t reader[] = {0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57};
    static const uint8_t layout[] = {0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x80, 0x00};
    hookAt(0x1FB2600, reader, sizeof reader, reinterpret_cast<void*>(&hkReader), reinterpret_cast<void**>(&g_reader), "reader");
    hookAt(0x87AF70, layout, sizeof layout, reinterpret_cast<void*>(&hkLayout), reinterpret_cast<void**>(&g_layout), "layout");
    if (HANDLE t = CreateThread(nullptr, 0, scanner, nullptr, 0, nullptr)) CloseHandle(t);
}

// --- loader notification -------------------------------------------------------------------
struct UNICODE_STR { USHORT Length, MaximumLength; PWSTR Buffer; };
struct NotifyData { ULONG Flags; const UNICODE_STR* FullDllName; const UNICODE_STR* BaseDllName; PVOID DllBase; ULONG SizeOfImage; };
using Callback = VOID(CALLBACK*)(ULONG reason, const NotifyData* data, PVOID ctx);
using Register = LONG(NTAPI*)(ULONG flags, Callback cb, PVOID ctx, PVOID* cookie);
std::atomic<bool> g_done{false};

VOID CALLBACK onDll(ULONG reason, const NotifyData* d, PVOID) {
    if (reason != 1 || g_done || !d->BaseDllName || !d->BaseDllName->Buffer) return;  // 1: loaded
    std::wstring name(d->BaseDllName->Buffer, d->BaseDllName->Length / sizeof(wchar_t));
    if (_wcsnicmp(name.c_str(), L"victory-image-", 14) != 0 || d->SizeOfImage < (64u << 20)) return;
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
    g_dir.resize(g_dir.find_last_of(L"\\/"));
    CreateDirectoryW((g_dir + L"\\rpfdump").c_str(), nullptr);
    g_log = _wfsopen((g_dir + L"\\rpfdump\\rpfdump.log").c_str(), L"w", _SH_DENYNO);
    logf("rpfdump loaded");
    auto reg = reinterpret_cast<Register>(GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "LdrRegisterDllNotification"));
    PVOID cookie = nullptr;
    LONG s = reg ? reg(0, onDll, nullptr, &cookie) : -1;
    logf("loader notification: %s", s == 0 ? "registered" : "FAILED");
    return TRUE;
}
