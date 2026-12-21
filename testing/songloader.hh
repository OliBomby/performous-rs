#pragma once

#include "rust/cxx.h"
#include <memory>
#include <stdexcept>
#include <cstdint>

namespace library { struct ChartText; }

#ifdef PERFORMOUS_CORE_ONLY
inline library::ChartText const& chartLocale() { throw std::runtime_error("Missing song loader adapter"); }
#else
library::ChartText const& chartLocale() noexcept;
#endif

namespace encoding { struct Search; }
namespace settings { struct Registry; }

namespace catalog {
	struct Text {
		virtual ~Text() = default;
		virtual settings::Registry const& settings() const noexcept = 0;
		virtual std::unique_ptr<encoding::Search> matcher() const = 0;
	};
}

namespace library {
	struct ChartText: catalog::Text {
		catalog::Text const& locale() const noexcept { return *this; }
		virtual void set_strength(bool caseSensitive) const = 0;
	};
}
