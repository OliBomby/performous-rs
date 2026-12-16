#pragma once

#include "performous-core/src/platform.rs.h"

#include <array>
#include <cstdint>
#include <fstream>
#include <iostream>
#include <memory>

#include <boost/predef/os.h>
#include <SDL_events.h>

#if defined(_MSC_VER)
#define NOMINMAX
#if defined(__amd64__) || defined(__amd64) || defined(__x86_64__) || defined(__x86_64) || defined(_M_X64) || defined(_M_AMD64)
#define _AMD64_
#elif defined(i386) || defined(__i386) || defined(__i386__) || defined(__i386__) || defined(_M_IX86)
#define _X86_
#elif defined(__arm__) || defined(_M_ARM) || defined(_M_ARMT)
#define _ARM_
#endif
#endif

#if (BOOST_OS_WINDOWS)
#include <handleapi.h>

#include <cstdio>
#else
#include <unistd.h>
#endif

struct Platform {
	Platform();
	~Platform();
	static rust::String roaming_folder();

	static platform::Defaults const& defaults() {
		static auto const host = platform::defaults();
		return host;
	}

#if (BOOST_OS_WINDOWS)
	static int stderr_fd;
#else
	static constexpr int stderr_fd = STDERR_FILENO;
#endif

  private:
#if (BOOST_OS_WINDOWS)
	void initWindowsConsole();
#endif
};
