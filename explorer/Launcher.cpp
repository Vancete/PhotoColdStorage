#include "Launch.h"

// Punto de entrada del paquete auxiliar si se inicia directamente desde Windows.
int WINAPI wWinMain(HINSTANCE, HINSTANCE, PWSTR, int) {
    try { return SUCCEEDED(Launch(L"")) ? 0 : 1; }
    catch (...) { return 1; }
}