// Preprocessed for the target by build.rs. No target binary is run.
// The compiler's chosen C++ library can differ from Rust's target triple.
#include <cstddef>
#if defined(_MSVC_STL_VERSION)
performous_msvc
performous_sort
# if _MSC_VER >= 1944
performous_shuffle
# endif
# include "msvc.c"
#elif defined(_LIBCPP_VERSION)
performous_libcxx
# if defined(_LIBCPP_ABI_FIX_CITYHASH_IMPLEMENTATION)
performous_wide_hash
# endif
# if _LIBCPP_VERSION >= 15000 && !defined(_LIBCPP_DEBUG_RANDOMIZE_UNSPECIFIED_STABILITY)
performous_sort
#  if _LIBCPP_VERSION < 170000
performous_libcxx_legacy
#  endif
# endif
performous_shuffle
#elif defined(__GLIBCXX__) && !defined(_GLIBCXX_PARALLEL)
performous_gnu
performous_sort
# if _GLIBCXX_RELEASE >= 7
performous_shuffle
#  if _GLIBCXX_RELEASE < 11
performous_gnu_legacy
#  endif
# endif
#endif
