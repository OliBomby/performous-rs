#include "platform.hh"
#if defined(_WIN32) || defined(PERFORMOUS_SCRIPTED_FRAMES)
#include "performous-core/src/logging.rs.h"
#endif
#include "performous-core/src/cli/exception.rs.h"
#include "performous-core/src/encoding.rs.h"
#include <exception>

#if defined(_WIN32) || defined(PERFORMOUS_SCRIPTED_FRAMES)
#include <cerrno>
#include <cstdint>
#include <iostream>
#include <optional>

#if defined(__unix__) || defined(__APPLE__)
#include <unistd.h>
#elif defined(_WIN32)
#include <windows.h>
#include <fcntl.h>
#include <io.h>
#include <cstdio>

#if defined(_MSC_VER)
#pragma warning(disable : 4996)
#endif

#endif

namespace {
#if defined(_WIN32)
	bool connectStderr(std::uintptr_t endpoint) {
		// Rust lends its writer. The CRT takes ownership of a different
		// handle and closes it after duplicating it into the stderr slot.
		auto process = GetCurrentProcess();
		HANDLE copy = nullptr;
		if (!DuplicateHandle(process, reinterpret_cast<HANDLE>(endpoint), process, &copy, 0, FALSE, DUPLICATE_SAME_ACCESS))
			return false;
		int fd = _open_osfhandle(reinterpret_cast<std::intptr_t>(copy), _O_BINARY | _O_WRONLY);
		if (fd < 0) {
			CloseHandle(copy);
			return false;
		}
		bool installed = _dup2(fd, Platform::stderr_fd) == 0;
		_close(fd);
		return installed;
	}
#endif

	// Keep C++ diagnostics on the original console while native libraries
	// write into the pipe. Only the CRT may replace its stderr descriptor.
	class Console final: private std::streambuf {
		int saved = -1;
		std::streambuf* previous = nullptr;

		std::streamsize xsputn(char const* data, std::streamsize size) override {
			std::streamsize done = 0;
			while (done < size) {
#if defined(_WIN32)
				DWORD count = 0;
				auto handle = reinterpret_cast<HANDLE>(_get_osfhandle(saved));
				if (!WriteFile(handle, data + done, static_cast<DWORD>(size - done), &count, nullptr) || !count) break;
#else
				auto count = write(saved, data + done, static_cast<std::size_t>(size - done));
				if (count < 0 && errno == EINTR) continue;
				if (count <= 0) break;
#endif
				done += count;
			}
			return done;
		}

		int_type overflow(int_type value) override {
			if (traits_type::eq_int_type(value, traits_type::eof())) return traits_type::not_eof(value);
			char byte = traits_type::to_char_type(value);
			return xsputn(&byte, 1) == 1 ? value : traits_type::eof();
		}

	public:
#ifdef _WIN32
		bool install(logging::StderrPipe const& pipe) noexcept {
			saved = dup(Platform::stderr_fd);
			if (saved < 0 || !connectStderr(pipe.endpoint())) return false;
			previous = std::cerr.rdbuf(this);
			return true;
		}
		~Console() override {
			if (previous) {
				std::cerr.rdbuf(previous);
				dup2(saved, Platform::stderr_fd);
			}
			if (saved >= 0) close(saved);
		}
#else
		explicit Console(int fd): saved(fd), previous(std::cerr.rdbuf(this)) {}
		~Console() override { std::cerr.rdbuf(previous); }
#endif
	};

	// Only the process-wide CRT stream buffer stays here. Rust serializes
	// installation and restoration through the desktop capture lock.
	std::optional<Console> console;
}

#ifdef _WIN32
bool logging::has_stderr() noexcept { return Platform::stderr_fd >= 0; }

bool logging::install_stderr(StderrPipe const& pipe) noexcept {
	if (console.emplace().install(pipe)) return true;
	console.reset();
	return false;
}

void logging::restore_stderr() noexcept { console.reset(); }
#else
void logging::attach_test_console(int saved) noexcept { console.emplace(saved); }
void logging::detach_test_console() noexcept { console.reset(); }
#endif
#endif

void cli::install_terminate() noexcept { std::set_terminate(terminate_native); }

// Rethrow only the local copy. The original throw site and its frames
// stay intact while Rust reports the failure on this thread.
cli::NativeException cli::active_exception() noexcept {
	auto current = std::current_exception();
	if (!current) return {ExceptionKind::Missing, {}};
	try {
		std::rethrow_exception(current);
	} catch (std::exception const& error) {
		return {ExceptionKind::Standard, encoding::owned_bytes(error.what())};
	} catch (...) {
		return {ExceptionKind::Foreign, {}};
	}
}
