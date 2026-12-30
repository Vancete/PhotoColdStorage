#include "Launch.h"
#include <shobjidl.h>
#include <wrl.h>
#include <memory>

using namespace Microsoft::WRL;

static constexpr GUID CommandId = {0x1b57cab6, 0xcb17, 0x4c2e, {0x85,0x88,0x85,0x0b,0x7f,0x4d,0xa3,0x17}};
enum class Action { Hide, Open, Compress };

// El menú clásico tiene su propio identificador para no interferir con el
// servidor empaquetado. Las dos clases comparten el mismo tratamiento.
static constexpr GUID ClassicId = {0xa6ec0b33,0xd006,0x48b6,{0xb2,0x03,0xd6,0xd0,0xdc,0x32,0x4d,0xed}};

static Action Selection(IShellItemArray* items, std::wstring* paths = nullptr, bool* multiple = nullptr) {
    DWORD count = 0;
    if (!items || FAILED(items->GetCount(&count)) || !count) return Action::Hide;
    if (multiple) *multiple = count > 1;
    for (DWORD i=0; i<count; ++i) {
        ComPtr<IShellItem> item;
        SFGAOF attrs = 0;
        if (FAILED(items->GetItemAt(i,&item)) ||
            FAILED(item->GetAttributes(SFGAO_FILESYSTEM | SFGAO_FOLDER,&attrs)) ||
            !(attrs & SFGAO_FILESYSTEM)) return Action::Hide;
        PWSTR name = nullptr;
        if (FAILED(item->GetDisplayName(SIGDN_FILESYSPATH,&name))) return Action::Hide;
        std::unique_ptr<wchar_t, decltype(&CoTaskMemFree)> guard(name, CoTaskMemFree);
        auto ext = PathFindExtensionW(name);
        const bool folder = (attrs & SFGAO_FOLDER) != 0;
        const bool archive = !folder && !_wcsicmp(ext,L".pcs");
        if (folder || archive) {
            if (count != 1) return Action::Hide;
        } else if (_wcsicmp(ext,L".jpg") && _wcsicmp(ext,L".jpeg")) return Action::Hide;
        if (paths) {
            paths->append(name);
            if (count > 1) paths->push_back(L'\0');
            if (paths->size() > 32u*1024*1024) return Action::Hide;
        }
        if (archive) return Action::Open;
    }
    return Action::Compress;
}

// La aplicación guarda los textos del menú en el idioma que se haya elegido en ella.
static std::wstring Title(bool open) {
    auto key = open ? L"Software\\Classes\\SystemFileAssociations\\.pcs\\shell\\PhotoColdStorage.Desktop"
        : L"Software\\Classes\\Directory\\shell\\PhotoColdStorage.Desktop";
    wchar_t text[256];
    DWORD size = sizeof(text);
    if (RegGetValueW(HKEY_CURRENT_USER, key, L"MUIVerb", RRF_RT_REG_SZ, nullptr, text, &size) == ERROR_SUCCESS && *text && *text != L'@')
        return text;
    return open ? L"Open with Photo Cold Storage" : L"Compress with Photo Cold Storage…";
}

class Command final : public RuntimeClass<RuntimeClassFlags<ClassicCom>, IExplorerCommand> {
public:
    IFACEMETHODIMP GetTitle(IShellItemArray* items, PWSTR* title) override try {
        DWORD count = 0;
        const bool open = items && SUCCEEDED(items->GetCount(&count)) && count == 1 && Selection(items) == Action::Open;
        return SHStrDupW(Title(open).c_str(), title);
    } catch (...) { return E_OUTOFMEMORY; }
    IFACEMETHODIMP GetIcon(IShellItemArray*, PWSTR* icon) override try {
        *icon = nullptr;
        auto exe = AppPath();
        if (exe.empty()) return E_NOTIMPL;
        return SHStrDupW((L"\"" + exe + L"\",0").c_str(), icon);
    } catch (...) { return E_OUTOFMEMORY; }
    IFACEMETHODIMP GetToolTip(IShellItemArray*, PWSTR* text) override {
        *text = nullptr;
        return E_NOTIMPL;
    }
    IFACEMETHODIMP GetCanonicalName(GUID* id) override { *id = CommandId; return S_OK; }
    IFACEMETHODIMP GetState(IShellItemArray* items, BOOL slow, EXPCMDSTATE* state) override try {
        *state = ECS_HIDDEN;
        if (AppPath().empty()) return S_OK;
        DWORD count = 0;
        if (!slow && items && SUCCEEDED(items->GetCount(&count)) && count > 32) return E_PENDING;
        if (Selection(items) != Action::Hide) *state = ECS_ENABLED;
        return S_OK;
    } catch (...) { return E_OUTOFMEMORY; }
    IFACEMETHODIMP Invoke(IShellItemArray* items, IBindCtx*) override try {
        std::wstring path;
        bool multiple = false;
        if (Selection(items, &path, &multiple) == Action::Hide) return E_INVALIDARG;
        return Launch(path, multiple);
    } catch (...) { return E_OUTOFMEMORY; }
    IFACEMETHODIMP GetFlags(EXPCMDFLAGS* flags) override { *flags = ECF_DEFAULT; return S_OK; }
    IFACEMETHODIMP EnumSubCommands(IEnumExplorerCommand** result) override {
        *result = nullptr;
        return E_NOTIMPL;
    }
};

STDAPI DllGetClassObject(REFCLSID id, REFIID iid, void** object) {
    *object = nullptr;
    if (id != CommandId && id != ClassicId) return CLASS_E_CLASSNOTAVAILABLE;
    auto factory = Make<SimpleClassFactory<Command>>();
    return factory ? factory.CopyTo(iid, object) : E_OUTOFMEMORY;
}
STDAPI DllCanUnloadNow() {
    return Module<InProc>::GetModule().GetObjectCount() == 0 ? S_OK : S_FALSE;
}
BOOL WINAPI DllMain(HINSTANCE, DWORD reason, LPVOID) {
    if (reason == DLL_PROCESS_ATTACH) Module<InProc>::GetModule();
    return TRUE;
}