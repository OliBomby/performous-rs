#include "song.hh"
#include "unicode.hh"

#include <memory>
#include <limits>

namespace {
	struct FolderVisitor final : library::Visitor {
		std::unique_ptr<icu::Collator> collator;

		library::ChartText const& chart_text() const noexcept override { return chartLocale(); }

		void copy_collator() override {
			collator.reset(UnicodeUtil::m_sortCollator->clone());
			if (!collator) throw std::runtime_error("unicode/error: Cannot copy song list collator");
		}

		std::int32_t artist_key(rust::Str text, rust::Slice<std::uint8_t> bytes) const override {
			if (!collator || text.size() > std::numeric_limits<std::int32_t>::max() ||
			    bytes.size() > std::numeric_limits<std::int32_t>::max())
				throw std::runtime_error("unicode/error: Sorting comparison error in CmpByField<std::string> ");
			auto artist = icu::UnicodeString::fromUTF8({text.data(), static_cast<std::int32_t>(text.size())});
			return collator->getSortKey(artist, bytes.data(), static_cast<std::int32_t>(bytes.size()));
		}
	};
}

std::unique_ptr<library::Visitor> library::make_visitor() {
	return std::make_unique<FolderVisitor>();
}
