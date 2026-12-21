#include "svg.hh"
#include "performous-core/src/textures.rs.h"

#include <librsvg/rsvg.h>
#if LIBRSVG_MAJOR_VERSION * 10000 + LIBRSVG_MINOR_VERSION * 100 + LIBRSVG_MICRO_VERSION < 23602
#include <librsvg/rsvg-cairo.h>
#endif

namespace textures {
	namespace {
		struct Document final : Svg {
			std::unique_ptr<RsvgHandle, decltype(&g_object_unref)> handle;

			explicit Document(RsvgHandle* svg): handle(svg, g_object_unref) {}

			void rasterize(float factor, Raster& frame) const override {
				auto image = cairo_image_surface_create_for_data(frame.pixels.data(), CAIRO_FORMAT_ARGB32,
					static_cast<int>(frame.width), static_cast<int>(frame.height), static_cast<int>(frame.width * 4));
				std::unique_ptr<cairo_surface_t, decltype(&cairo_surface_destroy)> surface(image, cairo_surface_destroy);
				std::unique_ptr<cairo_t, decltype(&cairo_destroy)> dc(cairo_create(image), cairo_destroy);
				cairo_scale(dc.get(), factor, factor);
				rsvg_handle_render_cairo(handle.get(), dc.get());
				cairo_surface_flush(image);
			}
		};
	}

	std::unique_ptr<Svg> open_svg(Bytes path, std::int32_t& width, std::int32_t& height) {
#if !GLIB_CHECK_VERSION(2, 36, 0)
		g_type_init();
#endif
		if (path.empty() || path[path.size() - 1] != 0) return {};
		auto filename = reinterpret_cast<char const*>(path.data());
		GError* error = nullptr;
		auto doc = std::make_unique<Document>(rsvg_handle_new_from_file(filename, &error));
		if (error || !doc->handle) {
			if (error) g_error_free(error);
			return {};
		}
		RsvgDimensionData size;
		rsvg_handle_get_dimensions(doc->handle.get(), &size);
		width = size.width;
		height = size.height;
		return doc;
	}
}
