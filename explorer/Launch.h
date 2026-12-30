#pragma once
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <shlwapi.h>
#include <string>
#include <cwchar>
#include <vector>
#include <memory>

// La misma preferencia del usuario controla el menú clásico y el moderno.
// No se busca el ejecutable en PATH ni se interpreta el nombre como una orden.
inline std::wstring AppPath() {
    constexpr wchar_t key[] = L"Software\\Classes\\Directory\\shell\\PhotoColdStorage.Desktop";
    wchar_t path[32768];
    DWORD size = sizeof(path);
    if (RegGetValueW(HKEY_CURRENT_USER, key, L"PhotoColdStoragePath", RRF_RT_REG_SZ,
                     nullptr, path, &size) != ERROR_SUCCESS ||
        !*path || PathIsRelativeW(path) || wcschr(path, L'"') ||
        _wcsicmp(PathFindFileNameW(path), L"PhotoColdStorage.exe") != 0) return {};
    return path;
}

// Una selección múltiple viaja en un mapa anónimo heredado por la aplicación.
// No hay lista de rutas en disco ni límite de 32 767 caracteres para el conjunto.
struct SelectionMap {
    HANDLE handle = nullptr;
    LPPROC_THREAD_ATTRIBUTE_LIST attrs = nullptr;
    std::vector<unsigned char> storage;
    ~SelectionMap() {
        if (attrs) DeleteProcThreadAttributeList(attrs);
        if (handle) CloseHandle(handle);
    }
    HRESULT Create(const std::wstring& paths) {
        auto bytes = static_cast<DWORD>(paths.size() * sizeof(wchar_t));
        SECURITY_ATTRIBUTES sa{sizeof(sa),nullptr,TRUE};
        handle = CreateFileMappingW(INVALID_HANDLE_VALUE,&sa,PAGE_READWRITE,0,bytes,nullptr);
        if (!handle) return HRESULT_FROM_WIN32(GetLastError());
        auto data = MapViewOfFile(handle,FILE_MAP_WRITE,0,0,bytes);
        if (!data) return HRESULT_FROM_WIN32(GetLastError());
        memcpy(data, paths.data(), bytes);
        UnmapViewOfFile(data);
        SIZE_T size = 0;
        InitializeProcThreadAttributeList(nullptr,1,0,&size);
        storage.resize(size);
        auto list = reinterpret_cast<LPPROC_THREAD_ATTRIBUTE_LIST>(storage.data());
        if (!InitializeProcThreadAttributeList(list,1,0,&size)) return HRESULT_FROM_WIN32(GetLastError());
        attrs = list;
        if (!UpdateProcThreadAttribute(attrs,0,PROC_THREAD_ATTRIBUTE_HANDLE_LIST,&handle,sizeof(handle),nullptr,nullptr))
            return HRESULT_FROM_WIN32(GetLastError());
        return S_OK;
    }
};

inline HRESULT Launch(const std::wstring& path, bool multiple = false) {
    auto exe = AppPath();
    if (exe.empty()) return HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND);
    auto command = L"\"" + exe + L"\"";
    SelectionMap map;
    if (multiple) {
        if (path.empty() || path.size() > 32u*1024*1024) return E_INVALIDARG;
        HRESULT hr = map.Create(path);
        if (FAILED(hr)) return hr;
        command += L" --pcs-selection " + std::to_wstring(reinterpret_cast<uintptr_t>(map.handle))
                 + L" " + std::to_wstring(path.size());
    } else if (!path.empty()) {
        if (path.find(L'"') != std::wstring::npos) return E_INVALIDARG;
        command += L" \"" + path;
        if (path.back() == L'\\') command += L'\\';
        command += L'"';
    }
    if (command.size() >= 32767) return HRESULT_FROM_WIN32(ERROR_FILENAME_EXCED_RANGE);
    STARTUPINFOEXW si{};
    si.StartupInfo.cb = multiple ? sizeof(si) : sizeof(si.StartupInfo);
    si.lpAttributeList = map.attrs;
    PROCESS_INFORMATION process{};
    auto dir = exe.substr(0, exe.find_last_of(L"\\/") + 1);
    if (!CreateProcessW(exe.c_str(), command.data(), nullptr, nullptr, multiple,
                        multiple ? EXTENDED_STARTUPINFO_PRESENT : 0, nullptr, dir.c_str(), &si.StartupInfo, &process)) return HRESULT_FROM_WIN32(GetLastError());
    CloseHandle(process.hThread);
    CloseHandle(process.hProcess);
    return S_OK;
}