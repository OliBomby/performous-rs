#pragma once

#include "game/assets.hh"
#include "performous-core/src/textures.rs.h"

#include <cstdint>
#include <exception>
#include <functional>
#include <vector>
#include <memory>
#include <utility>

class TextureJobQueue {
public:
	using Ticket = std::uint64_t;
	using ApplyFunc = std::function<void(textures::Raster const&)>;

	Ticket push(fs::path const& name, ApplyFunc apply) {
		auto target = std::make_shared<Target>(std::move(apply), m_failure);
		m_images.push_back(target);
		return m_loader->push(assets::bytes(name.u8string()), target);
	}

	void remove(Ticket ticket) { m_loader->remove(ticket); }
	void apply() {
		m_loader->apply();
		if (m_failure) std::rethrow_exception(std::exchange(m_failure, {}));
	}

private:
	// Exercise the real weak target queue while keeping the legacy fixture's
	// arbitrary C++ exceptions local to the test process.
	struct Target final: textures::ImageTarget {
		ApplyFunc callback;
		std::exception_ptr& failure;
		Target(ApplyFunc f, std::exception_ptr& error): callback(std::move(f)), failure(error) {}
		textures::Storage snapshot() const noexcept override { return {}; }
		void upload(textures::Raster const& frame, textures::Storage const&, textures::Transfer const&) const override {
			try { callback(frame); }
			catch (...) { if (!failure) failure = std::current_exception(); }
		}
	};
	std::exception_ptr m_failure;
	std::vector<std::shared_ptr<Target>> m_images;
	rust::Box<textures::Loader> m_loader = textures::loader();
};
