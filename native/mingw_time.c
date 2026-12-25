// Probe the time_t width used by the target CRT.
#include <time.h>
#ifdef _USE_32BIT_TIME_T
typedef time_t performous_time32;
#endif
