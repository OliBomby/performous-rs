#pragma once

namespace logging {
#ifdef PERFORMOUS_CORE_ONLY
	inline void attach_test_console(int) noexcept {}
	inline void detach_test_console() noexcept {}
#else
	void attach_test_console(int saved) noexcept;
	void detach_test_console() noexcept;
#endif
}
