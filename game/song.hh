#pragma once

#include "fs.hh"
#include "i18n.hh"
#ifdef PERFORMOUS_SCRIPTED_FRAMES
#include "performous-core/src/library.rs.h"
using Song = library::Chart;
#endif

#if 0 // Translation keys used by Rust track selection
_("Together") _("Guitar") _("Coop guitar") _("Rhythm guitar") _("Bass") _("Drums") _("Vocals") _("Harmonic 1") _("Harmonic 2") _("Harmonic 3")
#endif
