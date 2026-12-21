// Older MinGW MSVCRT import libraries lack the UCRT-style getters.
// Read the macros from the same CRT that supplied the calendar fields.
#include <time.h>
#if __MINGW64_VERSION_MAJOR < 14 && !defined(_UCRT)
int performous_get_timezone(long *west) {
    *west = _timezone;
    return 0;
}
int performous_get_dstbias(long *bias) {
    *bias = _dstbias;
    return 0;
}
#endif
