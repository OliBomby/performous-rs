#if defined(__clang__)
# if (defined(__apple_build_version__) && __clang_major__ < 15) || (!defined(__apple_build_version__) && __clang_major__ < 17)
performous_libcxx_legacy
# endif
#elif defined(__GNUC__) && __GNUC__ < 11
performous_gnu_legacy
#endif
