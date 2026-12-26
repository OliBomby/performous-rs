// Preprocess the target headers to follow ICU symbol renaming, including
// distributions that build the C library without a version suffix.
#define U_SHOW_CPLUSPLUS_API 0
#include <unicode/uloc.h>
#define PERFORMOUS_STRING_(token) #token
#define PERFORMOUS_STRING(token) PERFORMOUS_STRING_(token)
performous_icu_symbol PERFORMOUS_STRING(u_errorName)
performous_icu_capacity PERFORMOUS_STRING(ULOC_FULLNAME_CAPACITY)
