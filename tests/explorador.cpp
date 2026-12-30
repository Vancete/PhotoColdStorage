// Carga la DLL sin instalarla. Construye selecciones reales del Shell sobre datos de prueba.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <shobjidl.h>
#include <shlobj.h>
#include <shlwapi.h>
#include <wrl/client.h>
#include <appxpackaging.h>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <string>
#include <vector>

using Microsoft::WRL::ComPtr;
namespace fs = std::filesystem;
#define CHECK(test) do { if (!(test)) { std::cerr << "Fallo en linea " << __LINE__ << ": " #test "\n"; return 1; } } while(0)

int wmain(int argc, wchar_t** argv) {
    CHECK(argc==2);
    CHECK(SUCCEEDED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)));
    ComPtr<IAppxFactory> packages;
    CHECK(SUCCEEDED(CoCreateInstance(CLSID_AppxFactory,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&packages))));
    ComPtr<IStream> stream;
    CHECK(SUCCEEDED(SHCreateStreamOnFileW(L"PhotoColdStorage.Explorer.msix",STGM_READ|STGM_SHARE_DENY_WRITE,&stream)));
    ComPtr<IAppxPackageReader> reader;
    CHECK(SUCCEEDED(packages->CreatePackageReader(stream.Get(),&reader)));
    ComPtr<IAppxManifestReader> manifest;
    CHECK(SUCCEEDED(reader->GetManifest(&manifest)));
    ComPtr<IAppxManifestPackageId> identity;
    CHECK(SUCCEEDED(manifest->GetPackageId(&identity)));
    PWSTR family=nullptr;
    CHECK(SUCCEEDED(identity->GetPackageFamilyName(&family)));
    std::wcout << L"Familia: " << family << L"\n";
    CoTaskMemFree(family);
    auto mod = LoadLibraryW(argv[1]);
    CHECK(mod);
    auto get=reinterpret_cast<decltype(&DllGetClassObject)>(GetProcAddress(mod,"DllGetClassObject"));
    auto unload=reinterpret_cast<decltype(&DllCanUnloadNow)>(GetProcAddress(mod,"DllCanUnloadNow"));
    CHECK(get && unload);
    CLSID cls{};
    CHECK(SUCCEEDED(CLSIDFromString(L"{1b57cab6-cb17-4c2e-8588-850b7f4da317}",&cls)));
    ComPtr<IClassFactory> factory;
    CHECK(SUCCEEDED(get(cls,IID_PPV_ARGS(&factory))));
    ComPtr<IExplorerCommand> cmd;
    CHECK(SUCCEEDED(factory->CreateInstance(nullptr,IID_PPV_ARGS(&cmd))));
    GUID id{};
    CHECK(SUCCEEDED(cmd->GetCanonicalName(&id)) && cls==id);
    EXPCMDSTATE state{};
    CHECK(SUCCEEDED(cmd->GetState(nullptr,FALSE,&state)) && state==ECS_HIDDEN);
    auto dir=fs::current_path()/L"Viaje de otoño & fotos";
    fs::create_directories(dir);
    DWORD bytes=0;
    bool enabled=RegGetValueW(HKEY_CURRENT_USER,L"Software\\Classes\\Directory\\shell\\PhotoColdStorage.Desktop",
        L"PhotoColdStoragePath",RRF_RT_REG_SZ,nullptr,nullptr,&bytes)==ERROR_SUCCESS;
    for (auto file:{L"",L"01 foto.JPG",L"Foto áé.jpeg",L"03.jpg",L"04.JPEG",L"05.JpG",L"Álbum.pcs",L"texto.txt"}) {
        auto path=dir;
        if (*file) { path/=file; if(!fs::exists(path)) std::ofstream{path}; }
        ComPtr<IShellItem> item;
        CHECK(SUCCEEDED(SHCreateItemFromParsingName(path.c_str(),nullptr,IID_PPV_ARGS(&item))));
        ComPtr<IShellItemArray> selection;
        CHECK(SUCCEEDED(SHCreateShellItemArrayFromShellItem(item.Get(),IID_PPV_ARGS(&selection))));
        CHECK(SUCCEEDED(cmd->GetState(selection.Get(),FALSE,&state)));
        CHECK(state==static_cast<EXPCMDSTATE>((!enabled || path.extension()==L".txt") ? ECS_HIDDEN : ECS_ENABLED));
        if (path.extension()==L".txt") {
            CHECK(cmd->Invoke(selection.Get(),nullptr)==E_INVALIDARG);
            continue;
        }
        PWSTR title=nullptr;
        CHECK(SUCCEEDED(cmd->GetTitle(selection.Get(),&title)));
        // El texto que guardó la aplicación en su idioma, o en inglés si el menú no está activo.
        const bool open=path.extension()==L".pcs";
        std::wstring expected=open ? L"Open with Photo Cold Storage" : L"Compress with Photo Cold Storage…";
        wchar_t saved[256]; DWORD length=sizeof(saved);
        if(RegGetValueW(HKEY_CURRENT_USER,open ? L"Software\\Classes\\SystemFileAssociations\\.pcs\\shell\\PhotoColdStorage.Desktop"
            : L"Software\\Classes\\Directory\\shell\\PhotoColdStorage.Desktop",L"MUIVerb",RRF_RT_REG_SZ,nullptr,saved,&length)==ERROR_SUCCESS) expected=saved;
        CHECK(title==expected);
        CoTaskMemFree(title);
        if(enabled) {
            PWSTR icon=nullptr;
            CHECK(SUCCEEDED(cmd->GetIcon(selection.Get(),&icon)) && wcsstr(icon,L"PhotoColdStorage.exe"));
            CoTaskMemFree(icon);
        }
    }
    // IShellItemArray con extensiones mezcladas, lotes grandes y selecciones que se deben ocultar.
    auto checkGroup = [&](const std::vector<std::wstring>& files, bool photos) {
        std::vector<PCIDLIST_ABSOLUTE> pidls;
        for(auto& file:files) {
            PIDLIST_ABSOLUTE p=nullptr;
            CHECK(SUCCEEDED(SHParseDisplayName((dir/file).c_str(),nullptr,&p,0,nullptr)));
            pidls.push_back(p);
        }
        ComPtr<IShellItemArray> selection;
        CHECK(SUCCEEDED(SHCreateShellItemArrayFromIDLists(static_cast<UINT>(pidls.size()),pidls.data(),&selection)));
        for(auto p:pidls) CoTaskMemFree(const_cast<PIDLIST_ABSOLUTE>(p));
        auto hr=cmd->GetState(selection.Get(),FALSE,&state);
        if(hr==E_PENDING) hr=cmd->GetState(selection.Get(),TRUE,&state);
        CHECK(hr==S_OK);
        CHECK(state==static_cast<EXPCMDSTATE>((enabled && photos) ? ECS_ENABLED : ECS_HIDDEN));
        if(!photos) CHECK(cmd->Invoke(selection.Get(),nullptr)==E_INVALIDARG);
        return 0;
    };
    CHECK(!checkGroup({L"01 foto.JPG",L"03.jpg",L"Foto áé.jpeg",L"04.JPEG",L"05.JpG"},true));
    CHECK(!checkGroup(std::vector<std::wstring>(512,L"01 foto.JPG"),true));
    CHECK(!checkGroup({L"01 foto.JPG",L"Álbum.pcs"},false));
    CHECK(!checkGroup({L"03.jpg",L"texto.txt"},false));
    CHECK(!checkGroup({L"Álbum.pcs",L"Álbum.pcs"},false));
    cmd.Reset(); factory.Reset();
    CHECK(unload()==S_OK);
    FreeLibrary(mod);
    std::cout << "OK: carpeta, .jpg, .jpeg, .pcs, 5 y 512 fotos, exclusiones. Menu activo: " << enabled << "\n";
    return 0;
}