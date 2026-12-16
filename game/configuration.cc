#include "configuration.hh"

#include "audio.hh"

#if 0 // Translation keys selected by the Rust settings formatter.
_("Enabled") _("Disabled") _("{:d} items")
#endif

settings::Labels const& configLabels() {
	struct Host final : settings::Labels {
		devices::Discovery const& audio_apis() const override { return portaudio::apis(); }
	};
	static Host const host;
	return host;
}
