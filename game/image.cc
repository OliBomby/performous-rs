#include "performous-core/src/textures.rs.h"
#include "texturedecode.hh"

#include <algorithm>
#include <array>
#include <climits>
#include <cstdio>
#include <jpeglib.h>
#include <webp/decode.h>

#include <csetjmp>

namespace {
	// All setjmp/longjmp calls stay on the native side. The decoder and
	// its error buffer outlive the stack frame containing the jump target.
	struct Jpeg {
		struct Error {
			jpeg_error_mgr base;
			jmp_buf jump;
		} error{};
		jpeg_decompress_struct info{};
		~Jpeg() { jpeg_destroy_decompress(&info); }

		static void fail(j_common_ptr cinfo) {
			auto& handler = *reinterpret_cast<Error*>(cinfo->err);
			handler.base.output_message(cinfo);
			longjmp(handler.jump, 1);
		}
		textures::JpegStatus decode(textures::Bytes data, textures::Raster& frame);
	};

	#if JPEG_LIB_VERSION < 80 && !defined(MEM_SRCDST_SUPPORTED)
	// Implementation of jpeg_mem_src from
	// http://stackoverflow.com/questions/5280756/libjpeg-ver-6b-jpeg-stdio-src-vs-jpeg-mem-src

	/* Read JPEG image from a memory segment */
	static void init_source(j_decompress_ptr /*cinfo*/) {}
	static boolean fill_input_buffer(j_decompress_ptr /*cinfo*/) {
		return FALSE;
	}
	static void skip_input_data(j_decompress_ptr cinfo, long num_bytes) {
		auto src = static_cast<jpeg_source_mgr*>(cinfo->src);
		if (num_bytes > 0) {
			auto count = std::min(static_cast<std::size_t>(num_bytes), src->bytes_in_buffer);
			src->next_input_byte += count;
			src->bytes_in_buffer -= count;
		}
	}
	static void term_source(j_decompress_ptr /*cinfo*/) {}
	static void jpeg_mem_src(j_decompress_ptr cinfo, void const* buffer, unsigned long nbytes) {
		if (!cinfo->src) {   /* first time for this JPEG object? */
			cinfo->src = static_cast<jpeg_source_mgr*>(
			  (*cinfo->mem->alloc_small) ((j_common_ptr)cinfo, JPOOL_PERMANENT, sizeof(jpeg_source_mgr))
			);
		}
		auto src = static_cast<jpeg_source_mgr*>(cinfo->src);
		src->init_source = init_source;
		src->fill_input_buffer = fill_input_buffer;
		src->skip_input_data = skip_input_data;
		src->resync_to_restart = jpeg_resync_to_restart; /* use default method */
		src->term_source = term_source;
		src->bytes_in_buffer = nbytes;
		src->next_input_byte = static_cast<JOCTET const*>(buffer);
	}
	#endif
}

textures::JpegStatus Jpeg::decode(textures::Bytes data, textures::Raster& frame) {
	using textures::JpegStatus;
	info.err = jpeg_std_error(&error.base);
	error.base.error_exit = fail;
	if (setjmp(error.jump)) return JpegStatus::DecodeError;
	jpeg_create_decompress(&info);
	if (data.size() > ULONG_MAX) return JpegStatus::DecodeError;
	jpeg_mem_src(&info, data.data(), static_cast<unsigned long>(data.size()));
	if (jpeg_read_header(&info, TRUE) != JPEG_HEADER_OK) return JpegStatus::HeaderError;
	auto layout = frame.jpeg_layout(info.image_width, info.image_height, info.num_components);
	if (layout.expand_gray) info.out_color_space = JCS_RGB;
	if (!jpeg_start_decompress(&info) || info.output_width != frame.width || info.output_height != frame.height ||
	    info.output_components < 1 || info.output_components > 4)
		return JpegStatus::DecodeError;

	// Reuse the row pointers if libjpeg returns a partial block.
	std::array<JSAMPROW, 16> rows{};
	while (info.output_scanline < info.output_height) {
		auto count = std::min<JDIMENSION>(rows.size(), info.output_height - info.output_scanline);
		for (JDIMENSION i = 0; i < count; ++i)
			rows[i] = frame.pixels.data() + (info.output_scanline + i) * layout.stride;
		for (JDIMENSION done = 0; done < count; ) {
			auto read = jpeg_read_scanlines(&info, rows.data() + done, count - done);
			if (!read) return JpegStatus::DecodeError;
			done += read;
		}
	}
	return JpegStatus::Decoded;
}

textures::JpegStatus textures::decode_jpeg(Bytes data, Raster& frame) {
	return Jpeg{}.decode(data, frame);
}

bool textures::webp_info(Bytes data, int& width, int& height) {
	return WebPGetInfo(data.data(), data.size(), &width, &height);
}

bool textures::webp_rgba(Bytes data, rust::Slice<std::uint8_t> pixels, int stride) {
	return WebPDecodeRGBAInto(data.data(), data.size(), pixels.data(), pixels.size(), stride) != nullptr;
}
