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
	struct Decoder final : textures::Jpeg {
		struct Error {
			jpeg_error_mgr base;
			jmp_buf jump;
		} error{};
		jpeg_decompress_struct info{};
		~Decoder() override { jpeg_destroy_decompress(&info); }

		static void fail(j_common_ptr cinfo) {
			auto& handler = *reinterpret_cast<Error*>(cinfo->err);
			handler.base.output_message(cinfo);
			longjmp(handler.jump, 1);
		}
		bool open(textures::Bytes data, textures::JpegHeader& header);
		bool start_rgb(bool expand_gray) noexcept override;
		std::size_t read_rows(std::size_t stride, rust::Slice<std::uint8_t> pixels) noexcept override;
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

bool Decoder::open(textures::Bytes data, textures::JpegHeader& header) {
	info.err = jpeg_std_error(&error.base);
	error.base.error_exit = fail;
	if (setjmp(error.jump)) return false;
	jpeg_create_decompress(&info);
	if (data.size() > ULONG_MAX) return false;
	jpeg_mem_src(&info, data.data(), static_cast<unsigned long>(data.size()));
	if (jpeg_read_header(&info, TRUE) != JPEG_HEADER_OK) {
		header.header_error = true;
		return false;
	}
	header = {info.image_width, info.image_height, info.num_components, false};
	return true;
}

std::unique_ptr<textures::Jpeg> textures::open_jpeg(Bytes data, JpegHeader& header) {
	auto decoder = std::make_unique<Decoder>();
	if (!decoder->open(data, header)) return {};
	return decoder;
}

bool Decoder::start_rgb(bool expand_gray) noexcept {
	if (setjmp(error.jump)) return false;
	if (expand_gray) info.out_color_space = JCS_RGB;
	return jpeg_start_decompress(&info) && info.output_width == info.image_width &&
	       info.output_height == info.image_height && info.output_height &&
	       info.output_components >= 1 && info.output_components <= 4;
}

std::size_t Decoder::read_rows(std::size_t stride, rust::Slice<std::uint8_t> pixels) noexcept {
	// One native jump target and row-pointer array per block. The pointer
	// array is valid only for this call, including partial libjpeg reads.
	if (setjmp(error.jump)) return 0;
	if (info.output_scanline >= info.output_height) return 0;
	std::array<JSAMPROW, 16> rows{};
	auto count = std::min<JDIMENSION>(rows.size(), info.output_height - info.output_scanline);
	auto row = std::uint64_t(info.output_width) * static_cast<unsigned>(info.output_components);
	if (row > pixels.size() || (count > 1 && stride > (pixels.size() - row) / (count - 1)))
		return 0;
	for (JDIMENSION i = 0; i < count; ++i) rows[i] = pixels.data() + i * stride;
	for (JDIMENSION done = 0; done < count; ) {
		auto read = jpeg_read_scanlines(&info, rows.data() + done, count - done);
		if (!read) return 0;
		done += read;
	}
	return count;
}

bool textures::webp_info(Bytes data, int& width, int& height) {
	return WebPGetInfo(data.data(), data.size(), &width, &height);
}

bool textures::webp_rgba(Bytes data, rust::Slice<std::uint8_t> pixels, int stride) {
	return WebPDecodeRGBAInto(data.data(), data.size(), pixels.data(), pixels.size(), stride) != nullptr;
}
