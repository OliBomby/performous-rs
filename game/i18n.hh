#pragma once

#include <unicode/locid.h>
#include <memory>

namespace settings { struct LocaleHost; }
namespace i18n {
	std::unique_ptr<settings::LocaleHost> catalog();
	std::shared_ptr<icu::Locale const> locale();
}
